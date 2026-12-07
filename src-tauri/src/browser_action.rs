use url::Url;

pub const UNSUPPORTED: &str =
    "I can open YouTube and Netflix home pages or video links from those services.";

pub enum BrowserIntent {
    None,
    Rejected,
    Open(BrowserAction),
}

pub struct BrowserAction {
    destination: Url,
    service: Service,
}

#[derive(PartialEq)]
enum Service {
    YouTube,
    Netflix,
}

impl Service {
    fn name(&self) -> &'static str {
        match self {
            Self::YouTube => "YouTube",
            Self::Netflix => "Netflix",
        }
    }
}

impl BrowserAction {
    pub fn outcome(&self, open_browser: impl FnOnce(&str) -> std::io::Result<()>) -> String {
        let name = self.service.name();
        match open_browser(self.destination.as_str()) {
            Ok(()) => format!("I sent {name} to your browser."),
            Err(_) => format!("I couldn’t open {name} in your browser."),
        }
    }
}

pub fn from_message(message: &str) -> BrowserIntent {
    let message = message.trim();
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
        _ => return None,
    };
    Some(BrowserAction {
        destination,
        service,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
