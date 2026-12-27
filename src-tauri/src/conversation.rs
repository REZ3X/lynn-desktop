use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::Path;

use crate::{browser_action::BrowserAction, media::Attachment};

const RECENT_TURNS: i64 = 40;
const CONTEXT_TURNS: i64 = 40;
const CONTEXT_BYTES: usize = 64_000;
pub const MAX_MESSAGE_BYTES: usize = 4000;
pub const MAX_MEMORY_BYTES: usize = 1200;

#[derive(Serialize)]
pub struct TurnChoice {
    pub cancelable: bool,
    pub question: String,
    pub options: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowUp {
    Share,
    AnswerWithView,
    PickVideo,
}

impl FollowUp {
    fn key(self) -> &'static str {
        match self {
            Self::Share => "share",
            Self::AnswerWithView => "answer_with_view",
            Self::PickVideo => "pick_video",
        }
    }

    fn parse(key: Option<String>) -> Option<Self> {
        [Self::Share, Self::AnswerWithView, Self::PickVideo]
            .into_iter()
            .find(|action| key.as_deref() == Some(action.key()))
    }
}

#[derive(Serialize)]
pub struct Turn {
    pub id: i64,
    pub prompt: String,
    pub proactive: bool,
    #[serde(rename = "sharedView")]
    pub shared_view: bool,
    pub reply: Option<String>,
    #[serde(rename = "attachmentKind")]
    pub attachment_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choice: Option<TurnChoice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub follow_up: Option<FollowUp>,
}

pub struct Conversation<'a> {
    db: Connection,
    account: &'a str,
}

impl<'a> Conversation<'a> {
    pub fn open(path: &Path, account: &'a str) -> rusqlite::Result<Self> {
        let mut db = Connection::open(path)?;
        db.pragma_update(None, "foreign_keys", true)?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS conversation_turns (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            account TEXT NOT NULL,
            prompt TEXT NOT NULL,
            reply TEXT
        );
        CREATE INDEX IF NOT EXISTS conversation_turns_account_idx ON conversation_turns (account, id);
        CREATE TABLE IF NOT EXISTS conversation_browser_actions (
            turn_id INTEGER PRIMARY KEY REFERENCES conversation_turns(id) ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS conversation_youtube_videos (
            turn_id INTEGER PRIMARY KEY REFERENCES conversation_turns(id) ON DELETE CASCADE,
            video_id TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS conversation_shared_views (
            turn_id INTEGER PRIMARY KEY REFERENCES conversation_turns(id) ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS conversation_followups (
            turn_id INTEGER PRIMARY KEY REFERENCES conversation_turns(id) ON DELETE CASCADE,
            action TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS companion_memory (
            account TEXT PRIMARY KEY,
            note TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS conversation_images (
            turn_id INTEGER PRIMARY KEY REFERENCES conversation_turns(id) ON DELETE CASCADE,
            image TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS agent_runs (
            turn_id INTEGER PRIMARY KEY REFERENCES conversation_turns(id) ON DELETE CASCADE,
            run_id TEXT NOT NULL UNIQUE,
            snapshot TEXT NOT NULL
        );")?;
        tx.commit()?;
        db.pragma_update(None, "secure_delete", true)?;
        Ok(Self { db, account })
    }

    pub fn save_agent_run(&self, run: &crate::agent_runtime::Run) -> Result<(), String> {
        let mut stored = run.clone();
        if let Some(approval) = &mut stored.approval {
            approval.detail = None;
        }
        // Keep the durable journal compact. Raw observed content stays in the active run.
        for record in &mut stored.records {
            if let Some(observation) = &mut record.observation {
                observation.data = Value::Null;
            }
        }
        let snapshot = serde_json::to_string(&stored).map_err(|_| "Could not save the task.")?;
        let changed = self.db.execute(
            "INSERT INTO agent_runs (turn_id, run_id, snapshot) SELECT id, ?2, ?3 FROM conversation_turns
             WHERE id = ?1 AND account = ?4 ON CONFLICT(turn_id) DO UPDATE SET snapshot = excluded.snapshot
             WHERE agent_runs.run_id = excluded.run_id",
            params![run.turn, run.id, snapshot, self.account],
        ).map_err(|_| "Could not save the task journal.")?;
        if changed == 1 {
            Ok(())
        } else {
            Err("This task no longer belongs to this conversation.".into())
        }
    }

    pub fn agent_run(&self, id: Option<&str>) -> Result<Option<crate::agent_runtime::Run>, String> {
        let snapshot: Option<String> = self
            .db
            .query_row(
                "SELECT agent_runs.snapshot FROM agent_runs JOIN conversation_turns ON id = turn_id
             WHERE account = ?1 AND (?2 IS NULL OR run_id = ?2) ORDER BY turn_id DESC LIMIT 1",
                params![self.account, id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| "Could not read the task journal.")?;
        snapshot
            .map(|snapshot| {
                serde_json::from_str(&snapshot)
                    .map_err(|_| "The saved task journal is invalid.".into())
            })
            .transpose()
    }

    pub fn recent(&self) -> rusqlite::Result<Vec<Turn>> {
        let mut stmt = self.db.prepare(
            "SELECT id, prompt, reply, (
                SELECT CASE WHEN json_valid(image) THEN json_extract(image, '$.kind') ELSE 'image' END
                FROM conversation_images WHERE turn_id = conversation_turns.id
            ), EXISTS(
                SELECT 1 FROM conversation_shared_views WHERE turn_id = conversation_turns.id
            ), (SELECT action FROM conversation_followups WHERE turn_id = conversation_turns.id)
            FROM conversation_turns
            WHERE account = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let mut turns = stmt
            .query_map(params![self.account, RECENT_TURNS], |row| {
                Ok(Turn {
                    id: row.get(0)?,
                    prompt: row.get(1)?,
                    proactive: row.get::<_, String>(1)?.is_empty(),
                    reply: row.get(2)?,
                    attachment_kind: row.get(3)?,
                    shared_view: row.get(4)?,
                    choice: None,
                    follow_up: FollowUp::parse(row.get(5)?),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        turns.reverse();
        Ok(turns)
    }

    pub fn start(&self, prompt: &str) -> rusqlite::Result<i64> {
        self.db.execute(
            "INSERT INTO conversation_turns (account, prompt) VALUES (?1, ?2)",
            params![self.account, prompt],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn start_selected_action(&self, prompt: &str) -> rusqlite::Result<i64> {
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO conversation_turns (account, prompt) VALUES (?1, ?2)",
            params![self.account, prompt],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO conversation_browser_actions (turn_id) VALUES (?1)",
            [id],
        )?;
        tx.commit()?;
        Ok(id)
    }

    pub fn start_with_shared_view(&self, prompt: &str) -> rusqlite::Result<i64> {
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO conversation_turns (account, prompt) VALUES (?1, ?2)",
            params![self.account, prompt],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO conversation_shared_views (turn_id) VALUES (?1)",
            [id],
        )?;
        tx.commit()?;
        Ok(id)
    }

    pub fn used_shared_view(&self, id: i64) -> rusqlite::Result<bool> {
        self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM conversation_shared_views AS view
            JOIN conversation_turns AS turn ON turn.id = view.turn_id
            WHERE turn.account = ?1 AND turn.id = ?2)",
            params![self.account, id],
            |row| row.get(0),
        )
    }

    pub fn last_question_used_shared_view(&self) -> rusqlite::Result<bool> {
        self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM conversation_shared_views WHERE turn_id = (
                SELECT id FROM conversation_turns WHERE account = ?1 AND prompt != ''
                AND NOT EXISTS (SELECT 1 FROM conversation_browser_actions WHERE turn_id = conversation_turns.id)
                ORDER BY id DESC LIMIT 1
            ))",
            [self.account],
            |row| row.get(0),
        )
    }

    pub fn latest_follow_up(&self) -> rusqlite::Result<Option<(i64, FollowUp)>> {
        let row = self.db.query_row(
            "SELECT id, (SELECT action FROM conversation_followups WHERE turn_id = conversation_turns.id)
            FROM conversation_turns WHERE account = ?1 AND prompt <> '' ORDER BY id DESC LIMIT 1",
            [self.account], |row| Ok((row.get(0)?, FollowUp::parse(row.get(1)?))),
        ).optional()?;
        Ok(row.and_then(|(id, action)| action.map(|action| (id, action))))
    }

    pub fn resume_shared_question(&self, id: i64) -> rusqlite::Result<bool> {
        let tx = self.db.unchecked_transaction()?;
        let updated = tx.execute(
            "UPDATE conversation_turns SET reply = NULL WHERE id = ?1 AND account = ?2
            AND id = (SELECT MAX(id) FROM conversation_turns WHERE account = ?2 AND prompt <> '')
            AND EXISTS (SELECT 1 FROM conversation_followups WHERE turn_id = ?1 AND action = 'answer_with_view')",
            params![id, self.account],
        )?;
        if updated != 1 {
            return Ok(false);
        }
        tx.execute(
            "DELETE FROM conversation_followups WHERE turn_id = ?1",
            [id],
        )?;
        tx.execute(
            "INSERT INTO conversation_shared_views (turn_id) VALUES (?1)",
            [id],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn add_proactive_reply(&self, reply: &str) -> rusqlite::Result<()> {
        self.db.execute(
            "INSERT INTO conversation_turns (account, prompt, reply) VALUES (?1, '', ?2)",
            params![self.account, reply],
        )?;
        Ok(())
    }

    pub fn start_with_attachment(
        &self,
        prompt: &str,
        attachment: &Attachment,
    ) -> rusqlite::Result<i64> {
        let image = serde_json::to_string(attachment)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO conversation_turns (account, prompt) VALUES (?1, ?2)",
            params![self.account, prompt],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO conversation_images (turn_id, image) VALUES (?1, ?2)",
            params![id, image],
        )?;
        tx.commit()?;
        Ok(id)
    }

    pub fn attachment(&self, id: i64) -> rusqlite::Result<Option<Attachment>> {
        self.db
            .query_row(
                "SELECT image FROM conversation_images AS images
            JOIN conversation_turns AS turns ON turns.id = images.turn_id
            WHERE turns.account = ?1 AND turns.id = ?2",
                params![self.account, id],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map(|data| data.and_then(Attachment::from_stored))
    }

    pub fn is_latest_unanswered(&self, id: i64) -> rusqlite::Result<bool> {
        self.db.query_row("SELECT EXISTS (SELECT 1 FROM conversation_turns WHERE account = ?1
            AND id = ?2 AND reply IS NULL AND id = (SELECT MAX(id) FROM conversation_turns WHERE account = ?1 AND prompt <> ''))", params![self.account, id], |row| row.get(0))
    }

    pub fn is_latest_user_turn(&self, id: i64) -> rusqlite::Result<bool> {
        self.db.query_row(
            "SELECT COALESCE(MAX(id) = ?2, 0) FROM conversation_turns WHERE account = ?1 AND prompt <> ''",
            params![self.account, id],
            |row| row.get(0),
        )
    }

    pub fn prompt(&self, id: i64) -> rusqlite::Result<String> {
        self.db.query_row(
            "SELECT prompt FROM conversation_turns WHERE account = ?1 AND id = ?2",
            params![self.account, id],
            |row| row.get(0),
        )
    }

    pub fn open_browser(
        &self,
        id: i64,
        action: BrowserAction,
        opener: impl FnOnce(&str) -> std::io::Result<()>,
    ) -> rusqlite::Result<String> {
        // Claim the turn before invoking the OS. A retry after a closed app cannot open another tab.
        if self.claim_browser_action(id)? {
            self.open_claimed_browser(id, action, opener)
        } else {
            Ok("This browser request was already attempted. Send it again if you want me to reopen it.".into())
        }
    }

    pub fn open_claimed_browser(
        &self,
        id: i64,
        action: BrowserAction,
        opener: impl FnOnce(&str) -> std::io::Result<()>,
    ) -> rusqlite::Result<String> {
        let mut handed_off = false;
        let reply = action.outcome(|url| {
            let result = opener(url);
            handed_off = result.is_ok();
            result
        });
        if let Some(video) = action.video_id().filter(|_| handed_off) {
            self.remember_browser_video(id, &video)?;
        }
        Ok(reply)
    }

    pub fn remember_browser_video(&self, id: i64, video: &str) -> rusqlite::Result<()> {
        self.db.execute(
            "INSERT INTO conversation_youtube_videos (turn_id, video_id) VALUES (?1, ?2)",
            params![id, video],
        )?;
        Ok(())
    }

    pub fn last_youtube_video(&self) -> rusqlite::Result<Option<String>> {
        self.db
            .query_row(
                "SELECT video_id FROM conversation_youtube_videos JOIN conversation_turns
            ON id = turn_id WHERE account = ?1 ORDER BY turn_id DESC LIMIT 1",
                [self.account],
                |row| row.get(0),
            )
            .optional()
    }

    pub fn claim_browser_action(&self, id: i64) -> rusqlite::Result<bool> {
        let claimed = self.db.execute(
            "INSERT OR IGNORE INTO conversation_browser_actions (turn_id)
            SELECT id FROM conversation_turns WHERE account = ?1 AND id = ?2 AND reply IS NULL",
            params![self.account, id],
        )?;
        Ok(claimed == 1)
    }

    pub fn action_was_claimed(&self, id: i64) -> rusqlite::Result<bool> {
        self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM conversation_browser_actions AS action
            JOIN conversation_turns AS turn ON turn.id = action.turn_id
            WHERE turn.account = ?1 AND turn.id = ?2)",
            params![self.account, id],
            |row| row.get(0),
        )
    }

    pub fn input(&self, id: i64) -> rusqlite::Result<Vec<Value>> {
        let mut stmt = self.db.prepare(
            "SELECT id, prompt, reply FROM conversation_turns
            WHERE account = ?1 AND id <= ?2 AND (reply IS NOT NULL OR id = ?2)
            AND NOT EXISTS (SELECT 1 FROM conversation_browser_actions AS action WHERE action.turn_id = conversation_turns.id)
            AND (id = ?2 OR NOT EXISTS (SELECT 1 FROM agent_runs WHERE agent_runs.turn_id = conversation_turns.id))
            ORDER BY id DESC LIMIT ?3",
        )?;
        let mut turns = stmt
            .query_map(params![self.account, id, CONTEXT_TURNS], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut bytes = 0;
        let retained = turns
            .iter()
            .take_while(|(_, prompt, reply)| {
                bytes += prompt.len() + reply.as_ref().map_or(0, String::len);
                bytes <= CONTEXT_BYTES
            })
            .count()
            .max(1);
        turns.truncate(retained);
        let mut input = Vec::with_capacity(turns.len() * 2 + 1);
        if let Some(note) = self.memory()? {
            let context = json!({ "saved_note": note });
            input.push(json!({ "role": "user", "content": format!("Here is the note I saved for Lynn to use as context: {context}") }));
        }
        let attachment = self.attachment(id)?;
        for (turn_id, prompt, reply) in turns.into_iter().rev() {
            if prompt.is_empty() {
                if let Some(reply) = reply {
                    input.push(json!({ "role": "assistant", "content": reply }));
                }
                continue;
            }
            let message = match attachment.as_ref().filter(|_| turn_id == id) {
                Some(attachment) => attachment.input(&prompt),
                None => json!({ "role": "user", "content": prompt }),
            };
            input.push(message);
            if let Some(reply) = reply {
                input.push(json!({ "role": "assistant", "content": reply }));
            }
        }
        Ok(input)
    }

    pub fn memory(&self) -> rusqlite::Result<Option<String>> {
        self.db
            .query_row(
                "SELECT note FROM companion_memory WHERE account = ?1",
                [self.account],
                |row| row.get(0),
            )
            .optional()
    }

    pub fn save_memory(&self, note: &str) -> rusqlite::Result<()> {
        if note.is_empty() {
            self.db.execute(
                "DELETE FROM companion_memory WHERE account = ?1",
                [self.account],
            )?;
        } else {
            self.db.execute(
                "INSERT INTO companion_memory (account, note) VALUES (?1, ?2)
                ON CONFLICT (account) DO UPDATE SET note = excluded.note",
                params![self.account, note],
            )?;
        }
        Ok(())
    }

    pub fn finish(&self, id: i64, reply: &str) -> rusqlite::Result<()> {
        self.finish_with_follow_up(id, reply, None)
    }

    pub fn finish_with_follow_up(
        &self,
        id: i64,
        reply: &str,
        follow_up: Option<FollowUp>,
    ) -> rusqlite::Result<()> {
        let tx = self.db.unchecked_transaction()?;
        if tx.execute(
            "UPDATE conversation_turns SET reply = ?3 WHERE account = ?1
            AND id = ?2 AND reply IS NULL",
            params![self.account, id, reply],
        )? != 1
        {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
        if let Some(action) = follow_up {
            tx.execute(
                "INSERT INTO conversation_followups (turn_id, action) VALUES (?1, ?2)",
                params![id, action.key()],
            )?;
        }
        tx.commit()
    }

    pub fn clear(&self) -> rusqlite::Result<()> {
        self.db.execute(
            "DELETE FROM conversation_turns WHERE account = ?1",
            [self.account],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_journal_is_account_scoped_and_cleared_with_chat() {
        use crate::agent_runtime::{Observation, Record, Run};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("task.sqlite3");
        let chat = Conversation::open(&path, "owner").unwrap();
        let turn = chat.start("Find an application").unwrap();
        let mut run = Run::new(turn, "Find an application".into());
        run.records.push(Record {
            id: 1,
            tool: "find_windows".into(),
            label: "Find window".into(),
            fingerprint: "one".into(),
            dispatched: true,
            observation: Some(Observation {
                effect: crate::agent_runtime::Effect::Verified,
                summary: "Found window".into(),
                data: json!({"transient":"private fixture"}),
            }),
        });
        chat.save_agent_run(&run).unwrap();
        let stored = chat.agent_run(Some(&run.id)).unwrap().unwrap();
        assert!(stored.records[0]
            .observation
            .as_ref()
            .unwrap()
            .data
            .is_null());
        assert!(stored.records[0].dispatched);
        let other = Conversation::open(&path, "another").unwrap();
        assert!(other.agent_run(Some(&run.id)).unwrap().is_none());
        assert!(other.save_agent_run(&run).is_err());
        chat.finish(turn, "Found window").unwrap();
        let next = chat.start("Hello").unwrap();
        assert!(!chat
            .input(next)
            .unwrap()
            .iter()
            .any(|item| item.to_string().contains("Found window")));
        chat.clear().unwrap();
        assert!(chat.agent_run(None).unwrap().is_none());
    }

    #[test]
    fn sharing_offer_resumes_only_the_latest_owned_question_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("conversation.sqlite3");
        let chat = Conversation::open(&path, "owner").unwrap();
        let first = chat.start("What is on my screen?").unwrap();
        chat.finish_with_follow_up(
            first,
            "Please share a view.",
            Some(FollowUp::AnswerWithView),
        )
        .unwrap();
        let second = chat.start("Who is in this window?").unwrap();
        chat.finish_with_follow_up(
            second,
            "Please share a view.",
            Some(FollowUp::AnswerWithView),
        )
        .unwrap();
        assert_eq!(
            chat.latest_follow_up().unwrap(),
            Some((second, FollowUp::AnswerWithView))
        );
        assert!(!chat.resume_shared_question(first).unwrap());
        assert!(!Conversation::open(&path, "other")
            .unwrap()
            .resume_shared_question(second)
            .unwrap());
        assert!(!chat.used_shared_view(second).unwrap());
        assert!(chat.resume_shared_question(second).unwrap());
        assert!(!chat.resume_shared_question(second).unwrap());
        let turn = chat.recent().unwrap().pop().unwrap();
        assert!(turn.shared_view);
        assert!(turn.reply.is_none() && turn.follow_up.is_none());
        assert_eq!(
            chat.input(second).unwrap().last().unwrap()["content"],
            "Who is in this window?"
        );
    }

    #[test]
    fn context_retains_older_turns_and_visual_followups_ignore_local_actions() {
        let dir = tempfile::tempdir().unwrap();
        let chat =
            Conversation::open(&dir.path().join("conversation.sqlite3"), "one-user").unwrap();
        for number in 0..25 {
            let id = chat.start(&format!("question {number}")).unwrap();
            chat.finish(id, "Answer.").unwrap();
        }
        let id = chat.start_with_shared_view("What can you see?").unwrap();
        chat.finish(id, "A browser.").unwrap();
        let action = chat.start_selected_action("Switch tabs").unwrap();
        chat.finish(action, "Opened the tab.").unwrap();
        assert!(chat.last_question_used_shared_view().unwrap());
        let id = chat.start_with_shared_view("What about now?").unwrap();
        let input = chat.input(id).unwrap();
        assert_eq!(input.first().unwrap()["content"], "question 0");
        assert_eq!(input.last().unwrap()["content"], "What about now?");
        assert!(input
            .iter()
            .all(|message| message["content"] != "Switch tabs"));
        chat.start("Tell me a joke").unwrap();
        assert!(!chat.last_question_used_shared_view().unwrap());
    }

    #[test]
    fn shared_view_turn_is_identifiable_without_saving_or_resending_the_frame() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("chat.sqlite");
        let chat = Conversation::open(&path, "first").unwrap();
        let prompt = "What is this video?";
        let turn = chat.start_with_shared_view(prompt).unwrap();
        let mut outgoing = chat.input(turn).unwrap();
        let current = [137, 80, 78, 71];
        crate::media::add_shared_view(&mut outgoing, prompt, &current, "selected display").unwrap();
        assert_eq!(
            outgoing[0]["content"][1]["image_url"],
            crate::media::png_url(&current)
        );
        assert!(outgoing[0]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("current snapshot"));

        let reopened = Conversation::open(&path, "first").unwrap();
        assert!(reopened.used_shared_view(turn).unwrap());
        assert!(reopened.recent().unwrap()[0].shared_view);
        assert!(reopened.attachment(turn).unwrap().is_none());
        assert_eq!(
            reopened.input(turn).unwrap(),
            vec![json!({"role":"user","content":prompt})]
        );
        assert!(!Conversation::open(&path, "second")
            .unwrap()
            .used_shared_view(turn)
            .unwrap());
    }

    #[test]
    fn proactive_remarks_are_assistant_context_and_do_not_block_retry() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("chat.sqlite");
        let chat = Conversation::open(&path, "first").unwrap();
        chat.add_proactive_reply("It’s quiet up here.").unwrap();
        let turn = chat.start("How are you?").unwrap();
        chat.add_proactive_reply("I found another perch.").unwrap();
        let recent = chat.recent().unwrap();
        assert!(recent[0].proactive && recent[0].prompt.is_empty());
        assert_eq!(recent[0].reply.as_deref(), Some("It’s quiet up here."));
        assert!(chat.is_latest_unanswered(turn).unwrap());
        let context = chat.input(turn).unwrap();
        assert_eq!(
            context[0],
            json!({"role":"assistant","content":"It’s quiet up here."})
        );
        assert_eq!(context[1]["role"], "user");
        assert!(Conversation::open(&path, "second")
            .unwrap()
            .recent()
            .unwrap()
            .is_empty());
        chat.clear().unwrap();
        assert!(chat.recent().unwrap().is_empty());
    }

    #[test]
    fn attachments_survive_retry_but_stay_out_of_other_turns_and_accounts() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("conversation.sqlite3");
        let chat = Conversation::open(&file, "first").unwrap();
        let image = crate::media::png_url(b"\x89PNG\r\n\x1a\n");
        let turn = chat
            .start_with_attachment(
                "What's this?",
                &Attachment::Image {
                    data: image.clone(),
                },
            )
            .unwrap();
        drop(chat);
        let other = Conversation::open(&file, "other").unwrap();
        assert!(other.attachment(turn).unwrap().is_none());
        let chat = Conversation::open(&file, "first").unwrap();
        assert!(chat.is_latest_unanswered(turn).unwrap());
        assert_eq!(
            chat.recent().unwrap()[0].attachment_kind.as_deref(),
            Some("image")
        );
        assert_eq!(
            chat.input(turn).unwrap()[0]["content"][1]["image_url"],
            image
        );
        chat.finish(turn, "An image.").unwrap();
        let next = chat.start("Thanks").unwrap();
        assert_eq!(chat.input(next).unwrap()[0]["content"], "What's this?");
        chat.clear().unwrap();
        assert!(chat.attachment(turn).unwrap().is_none());
    }

    #[test]
    fn retry_and_reopen_keep_one_turn_with_account_boundaries() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("conversation.sqlite3");
        let first = Conversation::open(&file, "first").unwrap();
        let old = first.start("prior message").unwrap();
        first.finish(old, "prior reply").unwrap();
        first.start("abandoned message").unwrap();
        let interrupted = first.start("retry me").unwrap();
        drop(first);

        let second = Conversation::open(&file, "second").unwrap();
        assert!(second.recent().unwrap().is_empty());
        assert!(!second.is_latest_unanswered(interrupted).unwrap());
        second.start("other account").unwrap();

        let first = Conversation::open(&file, "first").unwrap();
        assert!(first.is_latest_unanswered(interrupted).unwrap());
        let input = first.input(interrupted).unwrap();
        assert_eq!(
            input
                .iter()
                .map(|message| message["content"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["prior message", "prior reply", "retry me"]
        );
        first.finish(interrupted, "saved reply").unwrap();
        assert!(!first.is_latest_unanswered(interrupted).unwrap());
        let turns = first.recent().unwrap();
        assert_eq!(turns.len(), 3);
        assert_eq!(turns[2].reply.as_deref(), Some("saved reply"));
        first.clear().unwrap();
        assert!(first.recent().unwrap().is_empty());
        assert_eq!(second.recent().unwrap().len(), 1);
    }

    #[test]
    fn browser_claim_survives_reopen_and_rejects_duplicate_or_foreign_turns() {
        use crate::browser_action::{from_message, BrowserIntent};
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("conversation.sqlite3");
        let first = Conversation::open(&file, "first").unwrap();
        let second = Conversation::open(&file, "second").unwrap();
        let id = first.start("Open Netflix").unwrap();
        let action = || match from_message("Open Netflix") {
            BrowserIntent::Open(action) => action,
            _ => panic!("expected browser request"),
        };
        second
            .open_browser(id, action(), |_| panic!("foreign turn opened a browser"))
            .unwrap();
        assert_eq!(
            first
                .open_browser(id, action(), |_| Err(std::io::ErrorKind::NotFound.into()))
                .unwrap(),
            "I couldn’t open Netflix in your browser."
        );
        drop(first);
        let first = Conversation::open(&file, "first").unwrap();
        assert!(first
            .open_browser(id, action(), |_| panic!("duplicate turn opened a browser"))
            .unwrap()
            .contains("already attempted"));
        first.finish(id, "browser result").unwrap();
        let following = first.start("a normal message").unwrap();
        let input = first.input(following).unwrap();
        assert_eq!(
            input,
            [json!({"role": "user", "content": "a normal message"})]
        );
        first.clear().unwrap();
        let next = first.start("Open Netflix").unwrap();
        assert_eq!(
            first.open_browser(next, action(), |_| Ok(())).unwrap(),
            "I sent Netflix to your browser."
        );
    }

    #[test]
    fn memory_is_opt_in_account_scoped_and_removed_from_context_when_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("conversation.sqlite3");
        let first = Conversation::open(&file, "first").unwrap();
        let current = first.start("a chat message").unwrap();
        assert!(first.memory().unwrap().is_none());
        assert_eq!(first.input(current).unwrap().len(), 1);
        first.save_memory("initial note").unwrap();
        first.save_memory("updated note").unwrap();
        drop(first);
        let first = Conversation::open(&file, "first").unwrap();
        let second = Conversation::open(&file, "second").unwrap();
        assert!(second.memory().unwrap().is_none());
        let input = first.input(current).unwrap();
        assert_eq!(input[0]["role"], "user");
        assert!(input[0]["content"]
            .as_str()
            .unwrap()
            .contains("updated note"));
        assert_eq!(input[1]["content"], "a chat message");
        first.save_memory("").unwrap();
        assert!(first.memory().unwrap().is_none());
        assert_eq!(first.input(current).unwrap().len(), 1);
    }
}
