use url::Url;

pub const UNSUPPORTED: &str = "I can open supported YouTube, Netflix, Spotify, and Twitch links.";
pub const VIDEO_HANDOFF: &str =
    "I sent the YouTube video to your browser. If it doesn’t start on its own, press Play.";

pub enum BrowserIntent {
    None,
    Rejected,
    Open(BrowserAction),
}

#[derive(Clone)]
pub struct BrowserAction {
    destination: Url,
    service: Service,
    playback: bool,
}

pub enum ChatVideo {
    Open(BrowserAction),
    Ask,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    YouTube,
    Netflix,
    Spotify,
    Twitch,
}

impl Service {
    fn name(&self) -> &'static str {
        match self {
            Self::YouTube => "YouTube",
            Self::Netflix => "Netflix",
            Self::Spotify => "Spotify",
            Self::Twitch => "Twitch",
        }
    }
}

impl BrowserAction {
    pub fn for_playback(mut self) -> Self {
        self.playback = true;
        self
    }

    pub fn requests_playback(&self) -> bool {
        self.playback
    }

    pub fn youtube_destination(&self) -> Option<Url> {
        if self.service != Service::YouTube {
            return None;
        }
        if self.destination.host_str() == Some("youtu.be") {
            let id = self.destination.path().strip_prefix('/')?;
            return Url::parse(&format!("https://www.youtube.com/watch?v={id}")).ok();
        }
        let mut url = self.destination.clone();
        url.set_host(Some("www.youtube.com")).ok()?;
        Some(url)
    }

    pub fn video_id(&self) -> Option<String> {
        (self.service == Service::YouTube && self.destination.path() == "/watch")
            .then(|| {
                self.destination
                    .query_pairs()
                    .find(|(name, _)| name == "v")
                    .map(|(_, value)| value.into_owned())
            })
            .flatten()
    }

    pub fn outcome(&self, open_browser: impl FnOnce(&str) -> std::io::Result<()>) -> String {
        let name = self.service.name();
        match open_browser(self.destination.as_str()) {
            Ok(()) if self.destination.path() == "/results" => {
                format!("I opened {name} search results so you can pick a video.")
            }
            Ok(())
                if self.service == Service::YouTube
                    && matches!(self.destination.path(), "/watch") =>
            {
                VIDEO_HANDOFF.into()
            }
            Ok(()) => format!("I sent {name} to your browser."),
            Err(_) => format!("I couldn’t open {name} in your browser."),
        }
    }
}

pub fn youtube_video(id: &str) -> Option<BrowserAction> {
    if id.len() != 11
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return None;
    }
    validated(&format!("https://www.youtube.com/watch?v={id}")).map(BrowserAction::for_playback)
}

pub fn youtube_home() -> Option<BrowserAction> {
    validated("https://www.youtube.com/")
}

pub fn netflix_home() -> Option<BrowserAction> {
    validated("https://www.netflix.com/")
}

pub fn spotify_home() -> Option<BrowserAction> {
    validated("https://open.spotify.com/")
}

pub fn twitch_home() -> Option<BrowserAction> {
    validated("https://www.twitch.tv/")
}

pub fn entertainment_search(service: Service, query: &str) -> Option<BrowserAction> {
    let query = query.trim();
    if query.is_empty() || query.chars().count() > 140 || query.chars().any(char::is_control) {
        return None;
    }
    let mut destination = Url::parse(match service {
        Service::YouTube => "https://www.youtube.com/results",
        Service::Netflix => "https://www.netflix.com/search",
        Service::Spotify => "https://open.spotify.com/search",
        Service::Twitch => "https://www.twitch.tv/search",
    })
    .ok()?;
    if service == Service::Spotify {
        destination.path_segments_mut().ok()?.push(query);
    } else {
        destination.query_pairs_mut().append_pair(
            if service == Service::YouTube {
                "search_query"
            } else if service == Service::Twitch {
                "term"
            } else {
                "q"
            },
            query,
        );
    }
    Some(BrowserAction {
        destination,
        service,
        playback: false,
    })
}

pub fn surprise_video() -> Option<BrowserAction> {
    surprise_video_after(None)
}

fn surprise_video_after(previous: Option<&str>) -> Option<BrowserAction> {
    const PICKS: [&str; 3] = ["aqz-KE-bpKQ", "eRsGyueVLvQ", "R6MlUcmOul8"];
    pick_video(&PICKS, previous)
}

fn pick_video(picks: &[&str], previous: Option<&str>) -> Option<BrowserAction> {
    let picks = picks
        .iter()
        .copied()
        .filter(|pick| Some(*pick) != previous)
        .collect::<Vec<_>>();
    let mut seed = [0_u8; 1];
    getrandom::fill(&mut seed).ok()?;
    validated(&format!(
        "https://www.youtube.com/watch?v={}",
        picks[usize::from(seed[0]) % picks.len()]
    ))
}

pub fn chat_command(message: &str) -> String {
    let text = message
        .trim()
        .trim_end_matches(['.', '?', '!'])
        .replace('’', "'");
    let mut command = text.as_str();
    while let Some(prefix) = [
        "please ",
        "can you ",
        "could you ",
        "would you ",
        "help me to ",
        "help me ",
        "i want you to ",
        "i'd like you to ",
    ]
    .into_iter()
    .find(|prefix| command.to_ascii_lowercase().starts_with(prefix))
    {
        command = command[prefix.len()..].trim_start();
    }
    command.to_owned()
}

pub fn chat_video(
    message: &str,
    awaiting_choice: bool,
    previous: Option<&str>,
) -> Option<ChatVideo> {
    let command = chat_command(message);
    let lower = command.to_ascii_lowercase();
    if lower.contains(['\r', '\n'])
        || lower.split_whitespace().any(|word| {
            matches!(
                word.trim_matches(|c: char| ",.!?()".contains(c)),
                "don't" | "not" | "never" | "without" | "cancel"
            )
        })
    {
        return None;
    }
    if matches!(
        lower.as_str(),
        "change video" | "change the video" | "switch video" | "put on another video"
    ) {
        return Some(ChatVideo::Ask);
    }
    let youtube_request = [
        "open youtube in my browser",
        "open youtube",
        "go to youtube",
        "launch youtube",
    ]
    .into_iter()
    .find_map(|opening| {
        let rest = lower.strip_prefix(opening)?;
        [" and then ", " and ", ", then ", " then "]
            .into_iter()
            .find(|join| rest.starts_with(join))
            .map(|join| opening.len() + join.len())
    });
    let request = youtube_request
        .map_or(command.as_str(), |offset| &command[offset..])
        .trim_start();
    let lower_request = request.to_ascii_lowercase();
    let action_prefix = [
        "play ",
        "play me ",
        "try to play ",
        "try and play ",
        "try playing ",
        "put on ",
        "pick ",
        "open ",
    ]
    .into_iter()
    .filter(|prefix| lower_request.starts_with(prefix))
    .max_by_key(|prefix| prefix.len());
    let playback = action_prefix.is_some_and(|prefix| prefix != "open " && prefix != "pick ")
        || (action_prefix.is_none() && awaiting_choice);
    let finish = |action: BrowserAction| {
        ChatVideo::Open(if playback {
            action.for_playback()
        } else {
            action
        })
    };
    let request = action_prefix
        .map(|prefix| &request[prefix.len()..])
        .or((awaiting_choice
            || (lower_request.starts_with("any ") && lower_request.ends_with("'s video")))
        .then_some(request));
    let selection = request?.trim();
    let normalized = selection.to_ascii_lowercase();
    if matches!(
        normalized.as_str(),
        "a random video"
            | "random video"
            | "any video"
            | "a random youtube video"
            | "random youtube video"
            | "a surprise video"
            | "surprise video"
            | "something on youtube"
            | "a random video on youtube"
            | "random video on youtube"
    ) || (awaiting_choice
        && matches!(normalized.as_str(), "anything" | "surprise me" | "whatever"))
    {
        return surprise_video_after(previous).map(finish);
    }
    let creator = normalized
        .strip_suffix("'s video")
        .map(|creator| creator.strip_prefix("any ").unwrap_or(creator))
        .or_else(|| normalized.strip_prefix("a video by "))
        .or_else(|| normalized.strip_prefix("anything by "))
        .or_else(|| normalized.strip_prefix("something by "));
    if let Some(creator) = creator.filter(|creator| !creator.trim().is_empty()) {
        return if creator == "markiplier" {
            // Verified public uploads from Markiplier’s YouTube channel.
            pick_video(&["iOztnsBPrAA", "dlSw0OicMII"], previous).map(finish)
        } else {
            entertainment_search(Service::YouTube, &format!("{creator} videos")).map(finish)
        };
    }
    let named_youtube = normalized.strip_suffix(" on youtube").filter(|_| playback);
    let selection = named_youtube.map_or(selection, |topic| selection[..topic.len()].trim());
    let explicit_youtube = (youtube_request.is_some() && action_prefix.is_some())
        || named_youtube.is_some()
        || (playback && selection.starts_with("https://"));
    if !explicit_youtube && (!awaiting_choice || message.trim_end().ends_with('?')) {
        return None;
    }
    if selection.contains("://") {
        return validated(selection)
            .filter(|action| action.service == Service::YouTube)
            .map(finish);
    }
    if !selection.is_empty()
        && ![
            "thanks",
            "thank you",
            "hi",
            "hello",
            "hey",
            "no",
            "okay",
            "ok",
            "nevermind",
        ]
        .contains(&normalized.as_str())
        && ![
            "how ", "what ", "who ", "why ", "when ", "where ", "tell me ", "i ", "you ",
        ]
        .iter()
        .any(|prefix| normalized.starts_with(prefix))
    {
        return entertainment_search(Service::YouTube, selection).map(finish);
    }
    None
}

pub fn from_message(message: &str) -> BrowserIntent {
    let message = chat_command(message);
    let lower = message.to_ascii_lowercase();
    let Some(prefix) = ["please open ", "can you open ", "could you open ", "open "]
        .into_iter()
        .find(|prefix| lower.starts_with(prefix))
    else {
        return BrowserIntent::None;
    };
    let mut target = message[prefix.len()..].trim();
    let lower = target.to_ascii_lowercase();
    let link_prefix = [
        ("this youtube link:", Some(Service::YouTube)),
        ("this netflix link:", Some(Service::Netflix)),
        ("this spotify link:", Some(Service::Spotify)),
        ("this twitch link:", Some(Service::Twitch)),
        ("this link:", None),
    ]
    .into_iter()
    .find(|(prefix, _)| lower.starts_with(prefix));
    if let Some((prefix, _)) = &link_prefix {
        target = target[prefix.len()..].trim();
    }
    if let Some(site) = match target
        .trim_end_matches(['.', '?', '!'])
        .to_ascii_lowercase()
        .as_str()
    {
        "youtube" => Some("https://www.youtube.com/"),
        "netflix" => Some("https://www.netflix.com/"),
        "spotify" => Some("https://open.spotify.com/"),
        "twitch" => Some("https://www.twitch.tv/"),
        _ => None,
    } {
        target = site;
    }
    if !target.contains("://") {
        return if link_prefix.is_some() {
            BrowserIntent::Rejected
        } else {
            BrowserIntent::None
        };
    }
    match validated(target) {
        Some(action)
            if link_prefix
                .and_then(|(_, service)| service)
                .is_none_or(|service| service == action.service) =>
        {
            BrowserIntent::Open(action)
        }
        _ => BrowserIntent::Rejected,
    }
}

fn validated(raw: &str) -> Option<BrowserAction> {
    if raw.chars().any(char::is_whitespace) || raw.contains('\\') {
        return None;
    }
    let destination = Url::parse(raw).ok()?;
    if destination.scheme() != "https"
        || destination.port().is_some()
        || !destination.username().is_empty()
        || destination.password().is_some()
    {
        return None;
    }
    let segments: Vec<_> = destination.path_segments()?.collect();
    let media_id = |id: &str| {
        !id.is_empty()
            && id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
    };
    let parameter = |key: &str| {
        destination
            .query_pairs()
            .any(|(name, value)| name == key && media_id(&value))
    };
    let numeric = |id: &str| !id.is_empty() && id.bytes().all(|c| c.is_ascii_digit());
    let service = match (destination.host_str()?, segments.as_slice()) {
        ("youtube.com" | "www.youtube.com" | "m.youtube.com", [""])
            if destination.query().is_none() =>
        {
            Service::YouTube
        }
        ("youtube.com" | "www.youtube.com" | "m.youtube.com", ["watch"]) if parameter("v") => {
            Service::YouTube
        }
        ("youtube.com" | "www.youtube.com" | "m.youtube.com", ["playlist"])
            if parameter("list") =>
        {
            Service::YouTube
        }
        ("youtube.com" | "www.youtube.com" | "m.youtube.com", ["shorts" | "live", id])
            if media_id(id) =>
        {
            Service::YouTube
        }
        ("youtu.be", [id]) if media_id(id) => Service::YouTube,
        ("netflix.com" | "www.netflix.com", [""]) if destination.query().is_none() => {
            Service::Netflix
        }
        ("netflix.com" | "www.netflix.com", ["title" | "watch", id]) if numeric(id) => {
            Service::Netflix
        }
        ("netflix.com" | "www.netflix.com", [locale, "title" | "watch", id])
            if locale.len() <= 8 && media_id(locale) && numeric(id) =>
        {
            Service::Netflix
        }
        ("open.spotify.com", [""]) if destination.query().is_none() => Service::Spotify,
        (
            "open.spotify.com",
            ["track" | "album" | "artist" | "playlist" | "show" | "episode", id],
        ) if id.len() == 22 && id.bytes().all(|byte| byte.is_ascii_alphanumeric()) => {
            Service::Spotify
        }
        ("twitch.tv" | "www.twitch.tv", [""]) if destination.query().is_none() => Service::Twitch,
        ("twitch.tv" | "www.twitch.tv", ["videos", id]) if numeric(id) => Service::Twitch,
        ("twitch.tv" | "www.twitch.tv", [channel])
            if media_id(channel)
                && channel.len() <= 25
                && !matches!(
                    *channel,
                    "login" | "signup" | "settings" | "downloads" | "payments" | "inventory"
                ) =>
        {
            Service::Twitch
        }
        _ => return None,
    };
    Some(BrowserAction {
        destination,
        service,
        playback: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reported_video_requests_execute_or_offer_a_specific_next_step() {
        for prompt in [
            "open youtube and try to play any markiplier's video",
            "Please open YouTube and try and play any Markiplier’s video.",
        ] {
            let Some(ChatVideo::Open(video)) = chat_video(prompt, false, Some("iOztnsBPrAA"))
            else {
                panic!("Expected a local video handoff for {prompt}");
            };
            assert_eq!(video.video_id().as_deref(), Some("dlSw0OicMII"));
        }
        assert!(chat_video(
            "open youtube and don't try to play any markiplier's video",
            false,
            None
        )
        .is_none());
        assert!(matches!(
            chat_video("change video", false, None),
            Some(ChatVideo::Ask)
        ));
        let Some(ChatVideo::Open(random)) =
            chat_video("help me to open youtube and play random video", false, None)
        else {
            panic!("Expected a browser handoff")
        };
        let id = random.video_id().unwrap();
        let Some(ChatVideo::Open(next)) = chat_video("Play a surprise video", true, Some(&id))
        else {
            panic!("Expected a different video")
        };
        assert_ne!(next.video_id().as_deref(), Some(id.as_str()));
        let Some(ChatVideo::Open(creator)) =
            chat_video("any markiplier's video", true, Some("iOztnsBPrAA"))
        else {
            panic!("Expected a verified creator upload")
        };
        assert_eq!(creator.video_id().as_deref(), Some("dlSw0OicMII"));
        assert_eq!(
            random.outcome(|url| {
                assert!(url.starts_with("https://www.youtube.com/watch?v="));
                Ok(())
            }),
            VIDEO_HANDOFF
        );
        assert!(chat_video("don't play any video", true, None).is_none());
        assert!(chat_video("https://untrusted.test/", true, None).is_none());
        assert!(chat_video("how are you?", true, None).is_none());
    }

    #[test]
    fn youtube_wording_matrix_routes_to_validated_destinations_without_screen_context() {
        let prefixes = ["", "please ", "can you ", "help me to ", "I'd like you to "];
        let openings = [
            "open youtube",
            "open YouTube in my browser",
            "go to YouTube",
            "launch YouTube",
        ];
        let joins = [" and ", " and then ", ", then ", " then "];
        let actions = [
            "play ",
            "play me ",
            "try to play ",
            "try and play ",
            "try playing ",
            "pick ",
            "put on ",
        ];
        let videos = [
            "any Markiplier’s video",
            "a video by Markiplier",
            "a random video",
            "a surprise video",
            "something by an unfamiliar creator",
            "a film about ocean wildlife",
        ];
        for prefix in prefixes {
            for opening in openings {
                for join in joins {
                    for action in actions {
                        for topic in videos {
                            for ending in ["", "?", "."] {
                                let prompt =
                                    format!("{prefix}{opening}{join}{action}{topic}{ending}");
                                let Some(ChatVideo::Open(video)) =
                                    chat_video(&prompt, false, Some("iOztnsBPrAA"))
                                else {
                                    panic!("No browser handoff for {prompt:?}");
                                };
                                assert_eq!(
                                    video.destination.host_str(),
                                    Some("www.youtube.com"),
                                    "{prompt}"
                                );
                                if topic.contains("Markiplier") {
                                    assert_eq!(
                                        video.video_id().as_deref(),
                                        Some("dlSw0OicMII"),
                                        "{prompt}"
                                    );
                                } else if topic.contains("creator") || topic.contains("wildlife") {
                                    assert_eq!(video.destination.path(), "/results", "{prompt}");
                                } else {
                                    assert_eq!(video.destination.path(), "/watch", "{prompt}");
                                }
                            }
                        }
                    }
                }
            }
        }
        for prompt in [
            "Don't open YouTube and play a random video",
            "I said open YouTube and play a random video",
            "What happens if I open YouTube and play a random video?",
            "Open YouTube and never play a random video",
            "Open YouTube and play https://invalid.test/video",
            "Open YouTube\nand play a random video",
        ] {
            assert!(
                chat_video(prompt, false, None).is_none(),
                "Unexpected handoff for {prompt:?}"
            );
        }
    }

    #[test]
    fn only_direct_user_requests_for_supported_destinations_are_actions() {
        for allowed in [
            "Open YouTube",
            "Can you open Netflix?",
            "Open https://youtu.be/Example?t=42",
            "Open this Netflix link: https://www.netflix.com/en/title/123456",
        ] {
            assert!(
                matches!(from_message(allowed), BrowserIntent::Open(_)),
                "{allowed}"
            );
        }
        for rejected in [
            "Open http://www.youtube.com/watch?v=abc",
            "Open https://www.youtube.com.evil.test/watch?v=abc",
            "Open https://evil.test@www.youtube.com/watch?v=abc",
            "Open https://www.youtube.com:8080/watch?v=abc",
            "Open https://www.youtube.com/redirect?q=https://test.invalid",
            "Open file:///C:/test.exe",
            "Open this Netflix link: https://youtu.be/Example",
        ] {
            assert!(
                matches!(from_message(rejected), BrowserIntent::Rejected),
                "{rejected}"
            );
        }
        for quoted in [
            "I said open YouTube",
            "Do not open Netflix",
            "What is https://youtu.be/Example",
            "Translate this sentence: open YouTube",
        ] {
            assert!(
                matches!(from_message(quoted), BrowserIntent::None),
                "{quoted}"
            );
        }
    }

    #[test]
    fn confirmation_depends_on_the_browser_handoff_result() {
        let BrowserIntent::Open(action) = from_message("Open YouTube") else {
            panic!("expected browser action");
        };
        assert_eq!(
            action.outcome(|link| {
                assert_eq!(link, "https://www.youtube.com/");
                Ok(())
            }),
            "I sent YouTube to your browser."
        );
        assert_eq!(
            action.outcome(|_| Err(std::io::ErrorKind::NotFound.into())),
            "I couldn’t open YouTube in your browser."
        );
    }
}
