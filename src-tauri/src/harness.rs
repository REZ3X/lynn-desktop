use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    browser_action::{self, BrowserAction, BrowserIntent, Service},
    expression::{Expression, ReplyPrefix},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    YouTube,
    Netflix,
    Spotify,
    Twitch,
    Surprise,
    Search(Service),
    Link,
    Perch,
    Reaction,
    TogglePlayback,
    NextTrack,
    AskForView,
}

impl Scope {
    pub fn from_prompt(prompt: &str) -> Option<Self> {
        let lower = prompt.trim().to_ascii_lowercase().replace('’', "'");
        let command = ["please ", "can you ", "could you ", "would you "]
            .into_iter()
            .find_map(|prefix| lower.strip_prefix(prefix))
            .unwrap_or(&lower)
            .trim_end_matches(['.', '!', '?']);
        if command.contains(['\r', '\n'])
            || command.split_whitespace().any(|word| {
                matches!(
                    word.trim_matches(|c: char| ",.;:!?()".contains(c)),
                    "don't" | "never" | "not" | "without" | "cancel"
                )
            })
        {
            return None;
        }
        if matches!(browser_action::from_message(prompt), BrowserIntent::Open(_))
            && command.contains("https://")
        {
            return Some(Self::Link);
        }
        match command {
            "open youtube" | "open youtube in my browser" | "open my browser to youtube" => {
                Some(Self::YouTube)
            }
            "open netflix" | "open netflix in my browser" | "open my browser to netflix" => {
                Some(Self::Netflix)
            }
            "open spotify" | "open spotify in my browser" | "open my browser to spotify" => {
                Some(Self::Spotify)
            }
            "open twitch" | "open twitch in my browser" | "open my browser to twitch" => {
                Some(Self::Twitch)
            }
            "switch seats" | "find another spot" | "find another perch" | "sit somewhere else" => {
                Some(Self::Perch)
            }
            "toggle playback" | "play or pause the current media" => Some(Self::TogglePlayback),
            "skip this track" | "next track" | "skip to the next track" => Some(Self::NextTrack),
            "show me a reaction" | "react shyly" | "look delighted" | "look annoyed" => {
                Some(Self::Reaction)
            }
            _ if ["play ", "open ", "put on ", "pick "]
                .iter()
                .any(|prefix| command.starts_with(prefix))
                && [
                    "any video",
                    "a random video",
                    "random youtube video",
                    "surprise video",
                    "a random youtube video",
                    "random video",
                    "something on youtube",
                ]
                .iter()
                .any(|phrase| command.contains(phrase)) =>
            {
                Some(Self::Surprise)
            }
            _ if ["find ", "play ", "search ", "look for "]
                .iter()
                .any(|prefix| command.starts_with(prefix)) =>
            {
                [
                    ("youtube", Service::YouTube),
                    ("netflix", Service::Netflix),
                    ("spotify", Service::Spotify),
                    ("twitch", Service::Twitch),
                ]
                .into_iter()
                .find(|(site, _)| {
                    command
                        .split(|character: char| !character.is_alphanumeric())
                        .any(|word| word == *site)
                })
                .map(|(_, service)| Self::Search(service))
            }
            _ => None,
        }
    }

    fn specification(self) -> (&'static str, &'static str, Value) {
        let (name, purpose) = match self {
            Self::YouTube => ("open_youtube", "Open YouTube in the default browser."),
            Self::Netflix => ("open_netflix", "Open Netflix in the default browser."),
            Self::Spotify => ("open_spotify", "Open Spotify in the default browser."),
            Self::Twitch => ("open_twitch", "Open Twitch in the default browser."),
            Self::Surprise => ("pick_video", "Open a video selected from Lynn’s built-in picks. The browser controls playback."),
            Self::Search(Service::YouTube) => ("search_youtube", "Open YouTube search results for the topic requested in the latest user message."),
            Self::Search(Service::Netflix) => ("search_netflix", "Open Netflix search results for the title requested in the latest user message."),
            Self::Search(Service::Spotify) => ("search_spotify", "Open Spotify search results for the music or podcast requested in the latest user message."),
            Self::Search(Service::Twitch) => ("search_twitch", "Open Twitch search results for the channel or category requested in the latest user message."),
            Self::Link => ("open_shared_video", "Open the exact supported link in the latest user message."),
            Self::Perch => ("change_perch", "Ask Lynn to find another spot on the desktop."),
            Self::Reaction => ("show_reaction", "Play a visible reaction on Lynn. Respect the mood the user specifically requested."),
            Self::TogglePlayback => ("toggle_playback", "Send the Windows play/pause command to the current media app."),
            Self::NextTrack => ("next_track", "Send the Windows next-track command to the current media app."),
            Self::AskForView => ("request_shared_view", "Offer the user a screen sharing button if their question needs a view of their screen. This does not start sharing or capture an image."),
        };
        let properties = match self {
            Self::Search(_) => {
                json!({"query":{"type":"string","description":"Copy the video topic as a contiguous phrase from the latest message. Do not add words or include the service name unless it is part of the topic."}})
            }
            Self::Reaction => {
                json!({"mood":{"type":"string","enum":["shy","delighted","annoyed"]}})
            }
            _ => json!({}),
        };
        (name, purpose, properties)
    }

    pub fn tools(self) -> Value {
        let (name, description, properties) = self.specification();
        let required = properties.as_object().unwrap().keys().collect::<Vec<_>>();
        json!([{"type":"namespace","name":"lynn","description":"One local entertainment action the user requested.",
            "tools":[{"type":"function","name":name,"description":description,"strict":true,
                "parameters":{"type":"object","properties":properties,"required":required,"additionalProperties":false}}]}])
    }

    pub fn resolve(self, call: &Value, prompt: &str) -> Option<Action> {
        if call["namespace"].as_str()? != "lynn" || call["name"].as_str()? != self.specification().0
        {
            return None;
        }
        let raw = call["arguments"].as_str()?.trim();
        if raw.len() > 1024 {
            return None;
        }
        if let Self::Search(service) = self {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                query: String,
            }
            let Input { query } = serde_json::from_str(raw).ok()?;
            if !prompt.to_lowercase().contains(&query.trim().to_lowercase()) {
                return None;
            }
            return browser_action::entertainment_search(service, &query).map(Action::Browse);
        }
        if self == Self::Reaction {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                mood: String,
            }
            let Input { mood } = serde_json::from_str(raw).ok()?;
            let prompt = prompt.to_ascii_lowercase();
            let expression = if prompt.contains("shyly") {
                Expression::Shy
            } else if prompt.contains("annoyed") {
                Expression::Annoyed
            } else if prompt.contains("delighted") {
                Expression::Delighted
            } else {
                match mood.as_str() {
                    "shy" => Expression::Shy,
                    "annoyed" => Expression::Annoyed,
                    "delighted" => Expression::Delighted,
                    _ => return None,
                }
            };
            return Some(Action::React(expression));
        }
        if serde_json::from_str::<Value>(raw).ok()? != json!({}) {
            return None;
        }
        Some(match self {
            Self::YouTube => Action::Browse(browser_action::youtube_home()?),
            Self::Netflix => Action::Browse(browser_action::netflix_home()?),
            Self::Spotify => Action::Browse(browser_action::spotify_home()?),
            Self::Twitch => Action::Browse(browser_action::twitch_home()?),
            Self::Surprise => Action::Browse(browser_action::surprise_video()?),
            Self::Link => match browser_action::from_message(prompt) {
                BrowserIntent::Open(action) => Action::Browse(action),
                _ => return None,
            },
            Self::Perch => Action::Perch,
            Self::TogglePlayback => Action::Media(MediaKey::Toggle),
            Self::NextTrack => Action::Media(MediaKey::Next),
            Self::AskForView => Action::AskForView,
            Self::Search(_) | Self::Reaction => unreachable!(),
        })
    }
}

pub fn finish_tool_turn(
    scope: Scope,
    prompt: &str,
    mut input: Vec<Value>,
    output: Vec<Value>,
    execute: impl FnOnce(Action) -> Result<(String, Option<Expression>), String>,
    follow_up: impl FnOnce(&[Value]) -> Result<String, String>,
) -> Result<Option<(String, Expression)>, String> {
    let mut calls = output.iter().filter(|item| item["type"] == "function_call");
    let Some(call) = calls.next() else {
        return Ok(None);
    };
    if calls.next().is_some() {
        return Err("Lynn can take one entertainment action per message.".into());
    }
    let id = call["call_id"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 200)
        .ok_or("ChatGPT sent an incomplete action request.")?
        .to_owned();
    let (result, performed_expression) = match scope.resolve(call, prompt) {
        Some(action) => execute(action)?,
        None => (
            "That action wasn’t available for this message.".into(),
            None,
        ),
    };
    if scope == Scope::AskForView {
        return Ok(Some((result, Expression::Neutral)));
    }

    // Replay the same response context and the verified local outcome.
    input.extend(output);
    input.push(json!({"type":"function_call_output", "call_id":id, "output":result}));
    let mut prefix = ReplyPrefix::default();
    let answer = match follow_up(&input) {
        Ok(answer) => {
            let text = prefix.read(&answer);
            if text.trim().is_empty() {
                result
            } else {
                text
            }
        }
        // The effect already ran. A dropped follow-up should still save the local result.
        Err(error) => match crate::response_stream::usage_notice(&error) {
            Some(notice) => format!("{result}\n\n{notice}"),
            None => result,
        },
    };
    Ok(Some((
        answer,
        performed_expression.unwrap_or(prefix.expression),
    )))
}

pub enum Action {
    Browse(BrowserAction),
    Perch,
    React(Expression),
    Media(MediaKey),
    AskForView,
}

#[derive(Clone, Copy)]
pub enum MediaKey {
    Toggle,
    Next,
}

#[cfg(windows)]
pub fn send_media_key(action: MediaKey) -> bool {
    use std::mem::size_of;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE,
    };
    let key = match action {
        MediaKey::Toggle => VK_MEDIA_PLAY_PAUSE,
        MediaKey::Next => VK_MEDIA_NEXT_TRACK,
    };
    let stroke = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let input = [stroke(0), stroke(KEYEVENTF_KEYUP)];
    unsafe {
        SendInput(
            input.len() as u32,
            input.as_ptr(),
            size_of::<INPUT>() as i32,
        ) == input.len() as u32
    }
}

#[cfg(not(windows))]
pub fn send_media_key(_: MediaKey) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grants_only_the_entertainment_action_requested_by_the_current_message() {
        assert_eq!(Scope::from_prompt("play any video"), Some(Scope::Surprise));
        assert_eq!(
            Scope::from_prompt("Find cozy videos on YouTube"),
            Some(Scope::Search(Service::YouTube))
        );
        assert_eq!(
            Scope::from_prompt("Could you find another spot?"),
            Some(Scope::Perch)
        );
        assert!(Scope::from_prompt("Do not open YouTube").is_none());
        assert!(Scope::from_prompt("What happens when I say open YouTube?").is_none());
        assert!(Scope::from_prompt("open my password manager").is_none());
        let search = json!({"namespace":"lynn","name":"search_youtube","arguments":"{\"query\":\"cozy videos\"}"});
        assert!(Scope::Search(Service::YouTube)
            .resolve(&search, "Find cozy videos on YouTube")
            .is_some());
        assert!(Scope::Search(Service::YouTube)
            .resolve(&search, "Find jazz on YouTube")
            .is_none());
        let action = json!({"namespace":"lynn","name":"open_netflix","arguments":"{}"});
        assert!(Scope::Surprise.resolve(&action, "play any video").is_none());
        let action = json!({"namespace":"lynn","name":"open_youtube","arguments":"{\"url\":\"https://example.com\"}"});
        assert!(Scope::YouTube.resolve(&action, "open YouTube").is_none());
    }
    #[test]
    fn completed_tool_calls_replay_the_result_and_preserve_it_on_network_failure() {
        use crate::{conversation::Conversation, response_stream::read_response};

        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("conversation.sqlite");
        let chat = Conversation::open(&path, "local-account").unwrap();
        let prompt = "play any video";
        let turn = chat.start(prompt).unwrap();
        let scope = Scope::from_prompt(prompt).unwrap();
        let thought = json!({"type":"reasoning","id":"rs_test","summary":[]});
        let call = json!({"type":"function_call","namespace":"lynn","name":"pick_video","arguments":"{}","call_id":"call_test"});
        let completed = json!({"type":"response.completed","response":{"output":[thought,call]}});
        let stream = format!("data: {completed}\n\n");
        let output = read_response(stream.as_bytes(), &|| true, |_| Ok(())).unwrap();
        let mut opens = 0;
        let (reply, mood) = finish_tool_turn(
            scope, prompt, chat.input(turn).unwrap(), output,
            |action| {
                let Action::Browse(action) = action else { panic!("Expected a browser action"); };
                let report = chat.open_browser(turn, action, |url| {
                    assert!(url.starts_with("https://www.youtube.com/watch?v="));
                    opens += 1;
                    Ok(())
                }).unwrap();
                Ok((report, None))
            },
            |context| {
                assert_eq!(context[context.len()-3], thought);
                assert_eq!(context[context.len()-2], call);
                assert_eq!(context.last().unwrap(), &json!({
                    "type":"function_call_output","call_id":"call_test","output":browser_action::VIDEO_HANDOFF
                }));
                Err("The network failed after the browser opened.".into())
            },
        ).unwrap().unwrap();
        assert_eq!(opens, 1);
        assert_eq!(reply, browser_action::VIDEO_HANDOFF);
        assert_eq!(mood, Expression::Neutral);
        assert!(chat.action_was_claimed(turn).unwrap());
        chat.finish(turn, &reply).unwrap();
        assert_eq!(
            Conversation::open(&path, "local-account")
                .unwrap()
                .recent()
                .unwrap()[0]
                .reply
                .as_deref(),
            Some(reply.as_str())
        );
    }

    #[test]
    fn rejects_multiple_calls_before_any_app_effect() {
        let call = json!({"type":"function_call","namespace":"lynn","name":"toggle_playback","arguments":"{}","call_id":"call_test"});
        let reply = finish_tool_turn(
            Scope::TogglePlayback,
            "toggle playback",
            Vec::new(),
            vec![call.clone(), call],
            |_| panic!("A batch cannot execute any action"),
            |_| panic!("A rejected batch should not request another reply"),
        );
        assert!(reply.is_err());
    }
}
#[test]
fn provider_can_offer_sharing_without_an_os_action_or_another_model_turn() {
    let scope = Scope::AskForView;
    let call = json!({"type":"function_call","namespace":"lynn","name":"request_shared_view","arguments":"{}","call_id":"view_offer"});
    let reply = finish_tool_turn(
        scope,
        "Which button do I click here?",
        Vec::new(),
        vec![call],
        |action| {
            assert!(matches!(action, Action::AskForView));
            Ok(("Choose what to share.".into(), None))
        },
        |_| panic!("A consent prompt is a local response, not another inference call"),
    )
    .unwrap()
    .unwrap();
    assert_eq!(reply.0, "Choose what to share.");
}
