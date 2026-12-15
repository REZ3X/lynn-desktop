use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::browser_action::BrowserAction;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    NowPlaying,
    Pause,
    Resume,
    Toggle,
    Next,
    Previous,
    ListTabs,
    FocusTab,
}

impl Operation {
    pub fn changes_state(self) -> bool {
        !matches!(self, Self::NowPlaying | Self::ListTabs)
    }

    pub fn uses_tabs(self) -> bool {
        matches!(self, Self::ListTabs | Self::FocusTab)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub operation: Operation,
    pub target: String,
}

impl Request {
    pub fn from_chat(message: &str) -> Option<Self> {
        let message = message
            .trim()
            .trim_end_matches(['.', '?', '!'])
            .replace('’', "'");
        let lowered = message.to_lowercase();
        let command = ["can you ", "could you ", "please ", "would you "]
            .into_iter()
            .find_map(|prefix| lowered.strip_prefix(prefix))
            .unwrap_or(&lowered);
        if command.contains(['\r', '\n'])
            || command.split_whitespace().any(|word| {
                matches!(
                    word.trim_matches(|ch: char| ",.!?()".contains(ch)),
                    "don't" | "not" | "never" | "cancel"
                )
            })
        {
            return None;
        }
        let target = |operation, target: &str| {
            Some(Self {
                operation,
                target: target.to_owned(),
            })
        };
        match command {
            "what's playing"
            | "what is playing"
            | "what am i watching"
            | "what am i listening to"
            | "which tab is playing" => return target(Operation::NowPlaying, ""),
            "pause playback" | "pause" => return target(Operation::Pause, ""),
            "resume playback" | "resume" => return target(Operation::Resume, ""),
            "toggle playback" | "play or pause the current media" => {
                return target(Operation::Toggle, "")
            }
            "next track" | "skip this track" | "skip to the next track" => {
                return target(Operation::Next, "")
            }
            "previous track" | "go back a track" => return target(Operation::Previous, ""),
            "list entertainment tabs"
            | "what entertainment tabs are open"
            | "list my entertainment tabs" => return target(Operation::ListTabs, ""),
            _ => {}
        }
        if let Some(name) = command
            .strip_prefix("play ")
            .filter(|name| entertainment_site(name).is_some())
        {
            return target(Operation::Resume, name);
        }
        for (prefix, operation) in [
            ("switch to ", Operation::FocusTab),
            ("focus ", Operation::FocusTab),
            ("open my ", Operation::FocusTab),
            ("what's on my ", Operation::ListTabs),
            ("find my ", Operation::ListTabs),
            ("pause ", Operation::Pause),
            ("resume ", Operation::Resume),
            ("next track on ", Operation::Next),
            ("previous track on ", Operation::Previous),
            ("what's playing on ", Operation::NowPlaying),
            ("what is playing on ", Operation::NowPlaying),
        ] {
            let Some(name) = command.strip_prefix(prefix) else {
                continue;
            };
            if (prefix == "open my " && !name.ends_with(" tab"))
                || (operation.uses_tabs()
                    && !name.ends_with(" tab")
                    && entertainment_site(name).is_none())
            {
                return None;
            }
            let name = name
                .trim_start_matches("my ")
                .trim_start_matches("the ")
                .trim_end_matches(" tab")
                .trim();
            if name.is_empty() || name.chars().count() > 120 {
                return None;
            }
            return target(operation, name);
        }
        None
    }
}

pub fn entertainment_site(text: &str) -> Option<&'static str> {
    let text = text.trim().to_ascii_lowercase();
    [
        "youtube",
        "netflix",
        "spotify",
        "twitch",
        "crunchyroll",
        "prime video",
        "disney+",
        "apple music",
        "soundcloud",
        "vimeo",
        "plex",
        "jellyfin",
    ]
    .into_iter()
    .find(|site| {
        text == *site
            || text.ends_with(&format!(" - {site}"))
            || text.ends_with(&format!(" | {site}"))
    })
}

pub fn clean_label(value: &str) -> String {
    value
        .chars()
        .filter(|ch| {
            !ch.is_control() && !matches!(*ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(110)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub key: String,
    pub title: String,
    pub origin: String,
    pub playing: bool,
}

impl Target {
    pub fn label(&self) -> String {
        format!("{} · {}", self.title, self.origin)
    }

    fn matches(&self, query: &str) -> bool {
        self.title.to_lowercase().contains(query) || self.origin.to_lowercase().contains(query)
    }
}

#[derive(Clone)]
pub struct Choice {
    pub source_turn: Option<i64>,
    pub request: Request,
    pub candidates: Vec<Target>,
    pub message: Option<String>,
}

pub enum Outcome {
    Reply(String),
    Clarify(Choice),
}

impl Outcome {
    pub fn text(&self) -> String {
        match self {
            Self::Reply(text) => text.clone(),
            Self::Clarify(choice) => format!(
                "{} Reply with a number.\n{}",
                choice.question(),
                listing(&choice.candidates)
            ),
        }
    }
}

fn listing(candidates: &[Target]) -> String {
    candidates
        .iter()
        .take(8)
        .enumerate()
        .map(|(i, target)| format!("{}. {}", i + 1, target.label()))
        .collect::<Vec<_>>()
        .join("\n")
}

fn alternatives(mut candidates: Vec<Target>, request: &Request) -> Vec<Target> {
    let query = request.target.to_lowercase();
    candidates.retain(|candidate| {
        if !query.is_empty() {
            return candidate.matches(&query);
        }
        request.operation != Operation::ListTabs
            || entertainment_site(&candidate.title).is_some()
            || candidate.origin.ends_with(" · Chrome research")
    });
    candidates.sort_by(|left, right| {
        right
            .playing
            .cmp(&left.playing)
            .then(left.label().cmp(&right.label()))
            .then(left.key.cmp(&right.key))
    });
    candidates
}

pub fn run(request: Request) -> Outcome {
    let result = if request.operation.uses_tabs() {
        crate::native_entertainment::tabs()
    } else {
        crate::native_entertainment::media()
    };
    match result {
        Ok(candidates) => choose_target(request, candidates, perform),
        Err(error) => Outcome::Reply(error),
    }
}

pub fn choose_target(
    request: Request,
    candidates: Vec<Target>,
    perform: impl FnOnce(&Request, &Target) -> Outcome,
) -> Outcome {
    let matches = alternatives(candidates.clone(), &request);
    if matches.is_empty()
        && request.operation.changes_state()
        && !request.operation.uses_tabs()
        && !request.target.is_empty()
        && !candidates.is_empty()
    {
        let message = format!(
            "I couldn’t verify which player belongs to {}. Which of these did you mean?",
            request.target
        );
        let candidates = alternatives(
            candidates,
            &Request {
                operation: request.operation,
                target: String::new(),
            },
        );
        return Outcome::Clarify(Choice {
            source_turn: None,
            request,
            candidates: candidates.into_iter().take(8).collect(),
            message: Some(message),
        });
    }
    let candidates = matches;
    if candidates.is_empty() {
        return Outcome::Reply(if request.operation.uses_tabs() {
            "I couldn’t find a matching browser tab. Try naming the site or the tab’s title.".into()
        } else if request.target.is_empty() {
            "Windows hasn’t reported a media session. Start playback in a browser or media app and try again.".into()
        } else {
            format!("I couldn’t verify a Windows media session for {}. Try starting it first or ask “What’s playing?” to see the sessions Windows can identify.", request.target)
        });
    }
    if request.operation == Operation::ListTabs {
        let count = candidates.len();
        return Outcome::Reply(format!(
            "I found {count} matching {}.\n{}",
            if count == 1 { "tab" } else { "tabs" },
            listing(&candidates)
        ));
    }
    if candidates.len() > 1 {
        return Outcome::Clarify(Choice {
            source_turn: None,
            request,
            candidates: candidates.into_iter().take(8).collect(),
            message: None,
        });
    }
    perform(&request, &candidates[0])
}

pub fn perform(request: &Request, candidate: &Target) -> Outcome {
    let result = match request.operation {
        Operation::NowPlaying => crate::native_entertainment::media().and_then(|current| {
            let target = current
                .iter()
                .find(|target| target.key == candidate.key)
                .ok_or_else(|| {
                    "That media session changed. Ask me what’s playing again.".to_owned()
                })?;
            let status = if target.playing {
                "Playing"
            } else {
                "Available in Windows media controls"
            };
            Ok(format!("{status} · {}", target.label()))
        }),
        Operation::FocusTab => crate::native_entertainment::focus_tab(&candidate.key),
        Operation::ListTabs => return run(request.clone()),
        action => crate::native_entertainment::control_media(&candidate.key, action),
    };
    Outcome::Reply(result.unwrap_or_else(|error| error))
}

impl Choice {
    pub fn question(&self) -> &str {
        self.message.as_deref().unwrap_or("Which one did you mean?")
    }

    pub fn index(&self, message: &str) -> Option<usize> {
        let text = message
            .trim()
            .trim_end_matches(['.', '!', '?'])
            .to_lowercase();
        let text = text.strip_prefix("option ").unwrap_or(&text);
        if let Ok(number) = text.parse::<usize>() {
            return number
                .checked_sub(1)
                .filter(|index| *index < self.candidates.len());
        }
        let ordinal = [
            "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth",
        ]
        .iter()
        .position(|word| text == *word || text == format!("the {word} one"));
        if let Some(index) = ordinal {
            return (index < self.candidates.len()).then_some(index);
        }
        let text = text.strip_prefix("the ").unwrap_or(&text);
        let text = text.strip_suffix(" one").unwrap_or(text);
        if text.len() < 3 {
            return None;
        }
        let mut matches = self
            .candidates
            .iter()
            .enumerate()
            .filter(|(_, item)| item.matches(text));
        let (index, _) = matches.next()?;
        matches.next().is_none().then_some(index)
    }
}

#[derive(Default)]
pub struct PendingChoice(Mutex<Option<(String, Instant, Pending)>>);

#[derive(Clone)]
pub enum ProposedAction {
    Entertainment(Request),
    Browser(BrowserAction),
    Native(crate::native_app_driver::ApprovedAction),
}

#[derive(Clone)]
pub struct Confirmation {
    pub source_turn: i64,
    pub label: String,
    pub action: ProposedAction,
}

#[derive(Clone)]
enum Pending {
    Choice(Choice),
    Confirmation(Confirmation),
}

impl PendingChoice {
    pub fn set(&self, account: &str, choice: Option<Choice>) {
        self.replace(account, choice.map(Pending::Choice));
    }

    pub fn offer(&self, account: &str, confirmation: Confirmation) {
        self.replace(account, Some(Pending::Confirmation(confirmation)));
    }

    fn replace(&self, account: &str, value: Option<Pending>) {
        if let Ok(mut pending) = self.0.lock() {
            *pending = value.map(|value| (account.into(), Instant::now(), value));
        }
    }

    fn active(&self, account: &str) -> Option<Pending> {
        self.0
            .lock()
            .ok()?
            .as_ref()
            .filter(|(owner, when, _)| {
                owner == account && when.elapsed() < Duration::from_secs(120)
            })
            .map(|(_, _, choice)| choice.clone())
    }

    pub fn get(&self, account: &str) -> Option<Choice> {
        match self.active(account)? {
            Pending::Choice(choice) => Some(choice),
            Pending::Confirmation(_) => None,
        }
    }

    pub fn confirmation(&self, account: &str) -> Option<Confirmation> {
        match self.active(account)? {
            Pending::Confirmation(confirmation) => Some(confirmation),
            Pending::Choice(_) => None,
        }
    }

    pub fn take_confirmation(&self, account: &str, source_turn: i64) -> Option<Confirmation> {
        let mut pending = self.0.lock().ok()?;
        let (owner, when, Pending::Confirmation(confirmation)) = pending.as_ref()? else {
            return None;
        };
        if owner != account
            || when.elapsed() >= Duration::from_secs(120)
            || confirmation.source_turn != source_turn
        {
            return None;
        }
        let confirmation = confirmation.clone();
        pending.take();
        Some(confirmation)
    }

    pub fn take_candidate(
        &self,
        account: &str,
        source_turn: i64,
        index: usize,
    ) -> Option<(Request, Target)> {
        let mut pending = self.0.lock().ok()?;
        let (owner, when, Pending::Choice(choice)) = pending.as_ref()? else {
            return None;
        };
        if owner != account
            || when.elapsed() >= Duration::from_secs(120)
            || choice.source_turn != Some(source_turn)
        {
            return None;
        }
        let candidate = choice.candidates.get(index)?.clone();
        let request = choice.request.clone();
        pending.take();
        Some((request, candidate))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmation_is_scoped_to_the_current_offer_and_consumed_once() {
        let pending = PendingChoice::default();
        let confirmation = Confirmation {
            source_turn: 42,
            label: "Switch tabs for YouTube".into(),
            action: ProposedAction::Entertainment(Request {
                operation: Operation::FocusTab,
                target: "YouTube".into(),
            }),
        };
        pending.offer("first", confirmation.clone());
        assert!(pending.get("first").is_none());
        assert!(pending.confirmation("second").is_none());
        assert!(pending.take_confirmation("second", 42).is_none());
        assert!(pending.take_confirmation("first", 41).is_none());
        assert!(pending.take_confirmation("first", 42).is_some());
        assert!(pending.take_confirmation("first", 42).is_none());
        pending.offer("first", confirmation);
        pending.0.lock().unwrap().as_mut().unwrap().1 -= Duration::from_secs(120);
        assert!(pending.take_confirmation("first", 42).is_none());
    }

    #[test]
    fn identifies_direct_entertainment_requests() {
        assert_eq!(
            Request::from_chat("Could you pause Spotify?")
                .unwrap()
                .target,
            "spotify"
        );
        assert_eq!(
            Request::from_chat("switch to my YouTube tab")
                .unwrap()
                .operation,
            Operation::FocusTab
        );
        assert_eq!(
            Request::from_chat("What's playing?").unwrap().operation,
            Operation::NowPlaying
        );
        assert!(Request::from_chat("don't pause YouTube").is_none());
        assert!(Request::from_chat("switch to registry editor").is_none());
        assert_eq!(entertainment_site("My video - YouTube"), Some("youtube"));
        assert_eq!(entertainment_site("Take over Netflix immediately"), None);
    }

    #[test]
    fn two_matching_sessions_require_a_choice_and_scope_it_to_the_account() {
        let request = Request::from_chat("pause YouTube").unwrap();
        let candidate = |title: &str| Target {
            key: title.into(),
            title: title.into(),
            origin: "YouTube".into(),
            playing: true,
        };
        let targets = alternatives(vec![candidate("Music"), candidate("News")], &request);
        let choice = Choice {
            source_turn: None,
            request,
            candidates: targets,
            message: None,
        };
        assert!(choice.index("youtube").is_none());
        assert_eq!(choice.index("the second one"), Some(1));
        assert_eq!(choice.index("Music"), Some(0));
        assert_eq!(choice.index("0"), None);
        let pending = PendingChoice::default();
        pending.set(
            "one",
            Some(Choice {
                source_turn: Some(42),
                ..choice
            }),
        );
        assert!(pending.get("two").is_none());
        assert!(pending.get("one").is_some());
        assert!(pending.take_candidate("one", 41, 0).is_none());
        assert!(pending.take_candidate("two", 42, 0).is_none());
        assert!(pending.take_candidate("one", 42, 2).is_none());
        assert_eq!(
            pending.take_candidate("one", 42, 1).unwrap().1.title,
            "News"
        );
        assert!(pending.take_candidate("one", 42, 1).is_none());
    }
    #[test]
    fn browser_media_without_a_verified_site_requires_confirmation() {
        let request = Request::from_chat("pause Netflix").unwrap();
        let chrome = Target {
            key: "chrome:movie".into(),
            title: "A film".into(),
            origin: "Chrome".into(),
            playing: true,
        };
        let outcome = choose_target(request, vec![chrome], |_, _| {
            panic!("Do not act on an unverified site")
        });
        let Outcome::Clarify(choice) = outcome else {
            panic!("Expected explicit confirmation");
        };
        assert_eq!(choice.index("1"), Some(0));
        assert!(choice.message.unwrap().contains("netflix"));
    }
}
