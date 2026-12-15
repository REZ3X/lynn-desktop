use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    browser_action::{self, BrowserAction, BrowserIntent, Service},
    entertainment::{Operation, ProposedAction, Request},
    expression::{Expression, ReplyPrefix},
};

pub const UNVERIFIED_ACTION: &str =
    "I couldn’t verify that action from your message. Try naming the site, tab, or player you mean.";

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
    Propose,
    ProposeOrView,
}

impl Scope {
    pub fn optional(self) -> bool {
        matches!(self, Self::AskForView | Self::Propose | Self::ProposeOrView)
    }

    pub fn for_reply(prompt: &str, has_media: bool, may_need_view: bool) -> Option<Self> {
        if has_media {
            return None;
        }
        Self::from_prompt(prompt).or(match (may_propose(prompt), may_need_view) {
            (true, true) => Some(Self::ProposeOrView),
            (true, false) => Some(Self::Propose),
            (false, true) => Some(Self::AskForView),
            (false, false) => None,
        })
    }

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
            Self::Propose => ("propose_entertainment_action", "Propose one local entertainment action requested in the user's latest message, even if phrased indirectly. For ordinary chat, hypothetical, quoted, or negated requests, reply normally. Copy any nonempty target from the user's message. For open and search, use the named service and copy the search topic. Never invent a URL or device."),
            Self::ProposeOrView => unreachable!(),
        };
        let properties = match self {
            Self::Search(_) => {
                json!({"query":{"type":"string","description":"Copy the video topic as a contiguous phrase from the latest message. Do not add words or include the service name unless it is part of the topic."}})
            }
            Self::Reaction => {
                json!({"mood":{"type":"string","enum":["shy","delighted","annoyed"]}})
            }
            Self::Propose => json!({
                "operation": {"type":"string","enum":["now_playing","list_tabs","focus_tab","pause","resume","toggle","next","previous","open","search","play_video","surprise_video"]},
                "target": {"type":"string","description":"Exact site, tab title, or player mentioned by the user. Use an empty string for current playback or a general list. For open and search, name YouTube, Netflix, Spotify, or Twitch."},
                "query": {"type":"string","description":"Exact words naming the topic for search or play_video, without the service name. Use play_video only when explicitly asked to play a video on YouTube. Empty for other operations."}
            }),
            _ => json!({}),
        };
        (name, purpose, properties)
    }

    pub fn tools(self) -> Value {
        let functions = if self == Self::ProposeOrView {
            vec![Self::Propose.function(), Self::AskForView.function()]
        } else {
            vec![self.function()]
        };
        json!([{"type":"namespace","name":"lynn","description":"Local entertainment and screen sharing helpers for Lynn.","tools":functions}])
    }

    fn function(self) -> Value {
        let (name, description, properties) = self.specification();
        let required = properties.as_object().unwrap().keys().collect::<Vec<_>>();
        json!({"type":"function","name":name,"description":description,"strict":true,
            "parameters":{"type":"object","properties":properties,"required":required,"additionalProperties":false}})
    }

    pub fn resolve(self, call: &Value, prompt: &str) -> Option<Action> {
        if self == Self::ProposeOrView {
            return Self::Propose
                .resolve(call, prompt)
                .or_else(|| Self::AskForView.resolve(call, prompt));
        }
        if call["namespace"].as_str()? != "lynn" || call["name"].as_str()? != self.specification().0
        {
            return None;
        }
        let raw = call["arguments"].as_str()?.trim();
        if raw.len() > 1024 {
            return None;
        }
        if self == Self::Propose {
            return proposal(raw, prompt);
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
            Self::Search(_) | Self::Reaction | Self::Propose | Self::ProposeOrView => {
                unreachable!()
            }
        })
    }
}

fn words(text: &str) -> String {
    text.to_lowercase()
        .split(|ch: char| !ch.is_alphanumeric() && ch != '+')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn contains_words(text: &str, phrase: &str) -> bool {
    !phrase.is_empty() && format!(" {text} ").contains(&format!(" {phrase} "))
}

fn unquoted_words(prompt: &str) -> String {
    let mut chars = prompt.chars().peekable();
    let mut quote = None;
    let mut previous = ' ';
    let mut text = String::new();
    while let Some(ch) = chars.next() {
        let apostrophe = matches!(ch, '\'' | '’')
            && previous.is_alphanumeric()
            && chars.peek().is_some_and(|next| next.is_alphanumeric());
        if !apostrophe && quote == Some(ch) {
            quote = None;
            text.push(' ');
        } else if quote.is_none() {
            quote = match ch {
                '"' => Some('"'),
                '“' => Some('”'),
                '‘' => Some('’'),
                '\'' if !apostrophe => Some('\''),
                _ => None,
            };
            if quote.is_none() {
                text.push(ch);
            }
        }
        previous = ch;
    }
    words(&text)
}

fn may_propose(prompt: &str) -> bool {
    let prompt = prompt.trim();
    if prompt.starts_with(['"', '\'', '“', '‘', '`']) || prompt.contains(['\r', '\n', '`']) {
        return false;
    }
    let text = unquoted_words(prompt);
    ![
        "don t",
        "dont",
        "do not",
        "can t",
        "cannot",
        "not",
        "never",
        "cancel",
        "no need",
        "without",
        "what happens if",
        "what would happen if",
        "what if",
        "if i asked",
        "if i ask",
        "if i wanted",
        "hypothetically",
        "pretend",
        "if i say",
        "if you say",
        "how do i",
        "how would i",
        "how to",
        "tell me how",
        "for example",
        "the command",
        "when i say",
        "when you say",
        "they said",
        "he said",
        "she said",
    ]
    .iter()
    .any(|phrase| contains_words(&text, phrase))
}

fn proposal(raw: &str, prompt: &str) -> Option<Action> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        operation: String,
        target: String,
        query: String,
    }
    let input: Input = serde_json::from_str(raw).ok()?;
    if !may_propose(prompt)
        || [&input.target, &input.query]
            .iter()
            .any(|value| value.chars().count() > 120 || value.chars().any(char::is_control))
    {
        return None;
    }
    let target = input.target.trim();
    let query = input.query.trim();
    let text = words(prompt);
    let normalized_target = words(target);
    let searches = matches!(input.operation.as_str(), "search" | "play_video");
    if (!target.is_empty() && !contains_words(&text, &normalized_target))
        || (!query.is_empty() && !contains_words(&text, &words(query)))
        || searches == query.is_empty()
    {
        return None;
    }
    let operation = match input.operation.as_str() {
        "now_playing" => Some((
            Operation::NowPlaying,
            "Check playback",
            &["playing", "listening", "watching"][..],
        )),
        "list_tabs" => Some((Operation::ListTabs, "List tabs", &["tabs", "tab"][..])),
        "focus_tab" if !target.is_empty() => Some((
            Operation::FocusTab,
            "Switch tabs",
            &["switch", "switching", "focus", "go back to", "bring up"][..],
        )),
        "pause" => Some((Operation::Pause, "Pause playback", &["pause"][..])),
        "resume" => Some((
            Operation::Resume,
            "Resume playback",
            &["resume", "unpause"][..],
        )),
        "toggle" => Some((Operation::Toggle, "Toggle playback", &["toggle"][..])),
        "next" => Some((
            Operation::Next,
            "Skip to the next track",
            &["next", "skip"][..],
        )),
        "previous" => Some((
            Operation::Previous,
            "Go to the previous track",
            &["previous", "last track"][..],
        )),
        _ => None,
    };
    let (action, label, cues) = if let Some((operation, label, cues)) = operation {
        let label = if target.is_empty() {
            label.into()
        } else {
            format!("{label} for {target}")
        };
        (
            ProposedAction::Entertainment(Request {
                operation,
                target: target.into(),
            }),
            label,
            cues,
        )
    } else {
        let (service, name, open): (Service, &str, fn() -> Option<BrowserAction>) =
            match normalized_target.as_str() {
                "youtube" => (Service::YouTube, "YouTube", browser_action::youtube_home),
                "netflix" => (Service::Netflix, "Netflix", browser_action::netflix_home),
                "spotify" => (Service::Spotify, "Spotify", browser_action::spotify_home),
                "twitch" => (Service::Twitch, "Twitch", browser_action::twitch_home),
                _ => return None,
            };
        let (browser, label, cues) = match input.operation.as_str() {
            "open" => (
                open()?,
                format!("Open {name}"),
                &["open", "launch", "bring up"][..],
            ),
            "search" => (
                browser_action::entertainment_search(service, query)?,
                format!("Search {name} for {query}"),
                &["search", "find", "look up", "look for"][..],
            ),
            "play_video" if service == Service::YouTube => (
                browser_action::entertainment_search(service, query)?.for_playback(),
                format!("Play a YouTube video for {query}"),
                &["play", "put on"][..],
            ),
            "surprise_video" if service == Service::YouTube => (
                browser_action::surprise_video()?,
                "Open a surprise YouTube video".into(),
                &["surprise", "random", "anything", "any video"][..],
            ),
            _ => return None,
        };
        (ProposedAction::Browser(browser), label, cues)
    };
    // A model may recognize indirect intent, but an uncertain effect needs a click.
    // Quoted phrases can supply a target or topic, never the evidence for acting now.
    let unquoted = unquoted_words(prompt);
    if ["can you", "could you", "would you", "will you", "please"].contains(&unquoted.as_str()) {
        return None;
    }
    let command = unquoted.trim_start_matches("lynn ");
    let command = [
        "could you please ",
        "would you mind ",
        "can you ",
        "could you ",
        "would you ",
        "will you ",
        "please ",
    ]
    .iter()
    .find_map(|prefix| command.strip_prefix(prefix))
    .unwrap_or(command);
    let direct = cues
        .iter()
        .any(|cue| command == *cue || command.starts_with(&format!("{cue} ")));
    let needs_target = matches!(&action, ProposedAction::Entertainment(request)
        if request.operation.changes_state() && request.target.is_empty());
    let compound = ["and", "or", "then"]
        .iter()
        .any(|word| contains_words(&unquoted, word));
    let confirmation = !direct || needs_target || compound;
    Some(Action::Proposed {
        action,
        label,
        confirmation,
    })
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
        None if matches!(scope, Scope::Propose | Scope::ProposeOrView) => {
            (UNVERIFIED_ACTION.into(), None)
        }
        None => (
            "That action wasn’t available for this message.".into(),
            None,
        ),
    };
    if scope.optional() {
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
    Proposed {
        action: ProposedAction,
        label: String,
        confirmation: bool,
    },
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

    fn proposed_call(operation: &str, target: &str, query: &str) -> Value {
        let arguments = json!({"operation":operation,"target":target,"query":query});
        json!({"type":"function_call","namespace":"lynn","name":"propose_entertainment_action",
            "call_id":"proposal", "arguments":arguments.to_string()})
    }

    #[test]
    fn a_parser_miss_can_propose_an_action_or_stay_in_chat() {
        let prompt = "Could you put the YouTube one back on?";
        assert!(Request::from_chat(prompt).is_none());
        assert!(Scope::from_prompt(prompt).is_none());
        let scope = Scope::for_reply(prompt, false, false).unwrap();
        assert_eq!(scope, Scope::Propose);
        assert!(Scope::for_reply(prompt, true, false).is_none());
        let call = proposed_call("focus_tab", "YouTube", "");
        let partial = format!(
            "data: {}\n\n",
            json!({"type":"response.output_item.added","item":call})
        );
        let chat = format!(
            "data: {}\n\n",
            json!({"type":"response.completed","response":{"output":[]}})
        );
        let complete = format!(
            "{partial}data: {}\n\n",
            json!({"type":"response.completed","response":{"output":[call]}})
        );
        let read = |stream: &str| {
            crate::response_stream::read_response(stream.as_bytes(), &|| true, |_| Ok(()))
        };
        assert!(read(&partial).is_err());
        assert!(finish_tool_turn(
            scope,
            prompt,
            vec![],
            read(&chat).unwrap(),
            |_| panic!("plain chat should have no effects"),
            |_| unreachable!()
        )
        .unwrap()
        .is_none());
        let output = read(&complete).unwrap();
        let result = finish_tool_turn(
            scope,
            prompt,
            vec![],
            output.clone(),
            |action| {
                let Action::Proposed {
                    action: ProposedAction::Entertainment(request),
                    confirmation: true,
                    ..
                } = action
                else {
                    panic!("expected confirmation for an indirect tab switch")
                };
                assert_eq!(request.operation, Operation::FocusTab);
                assert_eq!(request.target, "YouTube");
                Ok(("Choose the action to confirm it.".into(), None))
            },
            |_| panic!("the local outcome should be final"),
        )
        .unwrap();
        assert_eq!(result.unwrap().0, "Choose the action to confirm it.");
        assert!(finish_tool_turn(
            scope,
            prompt,
            vec![],
            vec![output[0].clone(), output[0].clone()],
            |_| panic!("multiple calls should have no effects"),
            |_| unreachable!()
        )
        .is_err());
    }

    #[test]
    fn flexible_authorization_rejects_unsupported_and_unrequested_effects() {
        let scope = Scope::Propose;
        let pause = proposed_call("pause", "Spotify", "");
        for prompt in [
            "Don’t pause Spotify.",
            "What happens if I say ‘pause Spotify’?",
            "Could you 'pause Spotify'?",
            "He said “pause Spotify”.",
            "Would you pause YouTube?",
            "Could you tell me how to pause Spotify?",
        ] {
            assert!(scope.resolve(&pause, prompt).is_none(), "{prompt}");
        }
        assert!(matches!(
            scope.resolve(&pause, "Lynn, would you pause Spotify for a minute?"),
            Some(Action::Proposed {
                confirmation: false,
                ..
            })
        ));
        assert!(matches!(
            scope.resolve(&pause, "It’d be nice if Spotify could go quiet."),
            Some(Action::Proposed {
                confirmation: true,
                ..
            })
        ));
        assert!(matches!(
            scope.resolve(&pause, "Could you pause Spotify and do something else?"),
            Some(Action::Proposed {
                confirmation: true,
                ..
            })
        ));
        let search = proposed_call("search", "YouTube", "Markiplier");
        assert!(matches!(
            scope.resolve(&search, "Lynn, look up 'Markiplier' on YouTube."),
            Some(Action::Proposed {
                action: ProposedAction::Browser(_),
                confirmation: false,
                ..
            })
        ));
        assert!(scope.resolve(&search, "Look up cats on YouTube.").is_none());
        let unsupported = proposed_call("open", "Bank", "");
        assert!(scope.resolve(&unsupported, "Open Bank.").is_none());
        let injection = proposed_call("open", "https://www.youtube.com/", "");
        assert!(scope
            .resolve(&injection, "Open https://www.youtube.com/")
            .is_none());
    }

    #[test]
    fn a_direct_model_proposal_uses_real_targets_and_keeps_ambiguity_local() {
        let prompt = "Could you switch us back to YouTube?";
        assert!(Request::from_chat(prompt).is_none());
        let call = proposed_call("focus_tab", "YouTube", "");
        let Some(Action::Proposed {
            action: ProposedAction::Entertainment(request),
            confirmation: false,
            ..
        }) = Scope::Propose.resolve(&call, prompt)
        else {
            panic!("expected a verified tab operation");
        };
        let tab = |key: &str| crate::entertainment::Target {
            key: key.into(),
            title: format!("{key} - YouTube"),
            origin: "Browser".into(),
            playing: false,
        };
        let targets = [tab("Music"), tab("News")];
        let outcome =
            crate::entertainment::choose_target(request.clone(), targets.to_vec(), |_, _| {
                panic!("two tabs must not trigger a switch")
            });
        let crate::entertainment::Outcome::Clarify(choice) = outcome else {
            panic!("expected numbered choices");
        };
        assert_eq!(choice.index("the second one"), Some(1));
        let result = crate::entertainment::choose_target(
            request.clone(),
            vec![tab("News")],
            |request, target| {
                assert_eq!(request.operation, Operation::FocusTab);
                assert_eq!(target.key, "News");
                crate::entertainment::Outcome::Reply("Browser confirmed the switch.".into())
            },
        );
        assert_eq!(result.text(), "Browser confirmed the switch.");
        let missing = crate::entertainment::choose_target(request, vec![], |_, _| {
            panic!("a vanished tab must not trigger a switch")
        });
        assert!(missing
            .text()
            .contains("couldn’t find a matching browser tab"));
    }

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
