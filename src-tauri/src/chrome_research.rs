use std::io::Read;
use std::time::Duration;

use reqwest::{blocking::Client, redirect::Policy};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use url::Url;

use crate::entertainment::{self, Operation, Outcome, Request, Target};

pub struct ChromeResearch {
    client: Client,
    port: u16,
}

#[derive(Deserialize)]
struct DevToolsPage {
    id: String,
    title: String,
    url: String,
    #[serde(rename = "type")]
    kind: String,
}

fn site(raw: &str) -> Option<&'static str> {
    let url = Url::parse(raw).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    match url.host_str()? {
        "youtube.com" | "www.youtube.com" | "music.youtube.com" | "m.youtube.com" => {
            Some("YouTube")
        }
        "netflix.com" | "www.netflix.com" => Some("Netflix"),
        "open.spotify.com" => Some("Spotify"),
        "twitch.tv" | "www.twitch.tv" => Some("Twitch"),
        "crunchyroll.com" | "www.crunchyroll.com" => Some("Crunchyroll"),
        "www.primevideo.com" | "primevideo.com" => Some("Prime Video"),
        "www.disneyplus.com" | "disneyplus.com" => Some("Disney+"),
        "music.apple.com" => Some("Apple Music"),
        "soundcloud.com" | "www.soundcloud.com" => Some("SoundCloud"),
        "vimeo.com" | "www.vimeo.com" => Some("Vimeo"),
        _ => None,
    }
}

impl ChromeResearch {
    pub fn new(port: u16) -> Result<Self, String> {
        if port == 0 {
            return Err("Choose the port of your local Chrome research session.".into());
        }
        let client = Client::builder()
            .timeout(Duration::from_secs(3))
            .no_proxy()
            .redirect(Policy::none())
            .build()
            .map_err(|_| "Couldn’t initialize the optional Chrome research connection.")?;
        Ok(Self { client, port })
    }

    fn targets(&self) -> Result<Vec<Target>, String> {
        let response = self
            .client
            .get(format!("http://127.0.0.1:{}/json/list", self.port))
            .send()
            .and_then(|response| response.error_for_status())
            .map_err(|_| "Couldn’t reach your opted-in Chrome research session.")?;
        let mut bytes = Vec::new();
        const MAX: usize = 1024 * 1024;
        response
            .take((MAX + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| "Couldn’t read Chrome’s tab list.")?;
        if bytes.len() > MAX {
            return Err("Chrome’s tab list is too large.".into());
        }
        let pages: Vec<DevToolsPage> =
            serde_json::from_slice(&bytes).map_err(|_| "Chrome returned an invalid tab list.")?;
        Ok(pages
            .into_iter()
            .filter_map(|page| {
                if page.kind != "page"
                    || page.id.is_empty()
                    || page.id.len() > 80
                    || !page
                        .id
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                {
                    return None;
                }
                let service = site(&page.url)?;
                let title = entertainment::clean_label(&page.title);
                let title = if title.is_empty() {
                    service.to_owned()
                } else {
                    title
                };
                Some(Target {
                    key: format!("{}:{:x}", page.id, Sha256::digest(page.url.as_bytes())),
                    title,
                    origin: format!("{service} · Chrome research"),
                    playing: false,
                })
            })
            .collect())
    }

    pub fn run(&self, request: Request) -> Outcome {
        let candidates = match self.targets() {
            Ok(candidates) => candidates,
            Err(error) => return Outcome::Reply(error),
        };
        entertainment::choose_target(request, candidates, |request, candidate| {
            self.perform(request, candidate)
        })
    }

    pub fn perform(&self, request: &Request, original: &Target) -> Outcome {
        let result = (|| {
            if request.operation != Operation::FocusTab {
                return Err("That action isn’t available through Chrome research mode.".to_owned());
            }
            let current = self
                .targets()?
                .into_iter()
                .find(|target| target == original)
                .ok_or("That Chrome tab changed. Ask me to find it again.".to_owned())?;
            let id = current
                .key
                .split_once(':')
                .map(|(id, _)| id)
                .ok_or("The selected Chrome tab is no longer available.")?;
            let result = self
                .client
                .get(format!(
                    "http://127.0.0.1:{}/json/activate/{}",
                    self.port, id
                ))
                .send()
                .map_err(|_| "Chrome didn’t answer the select request.")?;
            if result.status().is_success() {
                Ok(format!("Chrome selected {}.", current.label()))
            } else {
                Err("Chrome didn’t confirm the tab switch.".to_owned())
            }
        })();
        Outcome::Reply(result.unwrap_or_else(|error| error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_remote_debugging_targets_to_exact_entertainment_domains() {
        assert_eq!(site("https://open.spotify.com/track/123"), Some("Spotify"));
        assert_eq!(site("https://www.netflix.com/watch/123"), Some("Netflix"));
        assert_eq!(site("https://www.youtube.com/watch?v=123"), Some("YouTube"));
        assert_eq!(site("https://www.youtube.com.example.org"), None);
        assert_eq!(site("http://www.youtube.com"), None);
        assert_eq!(site("chrome://settings"), None);
    }
    #[test]
    fn activates_only_the_confirmed_entertainment_tab_over_loopback() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        use std::thread;

        let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = socket.local_addr().unwrap().port();
        let worker = thread::spawn(move || {
            let tabs = r#"[
                {"type":"page","id":"video-a","title":"A show","url":"https://www.netflix.com/watch/123"},
                {"type":"page","id":"video-b","title":"B show","url":"https://www.netflix.com/watch/456"},
                {"type":"page","id":"mail","title":"Private mail","url":"https://mail.example.test/"}
            ]"#;
            for (path, body) in [
                ("/json/list", tabs),
                ("/json/list", tabs),
                ("/json/activate/video-b", "Target activated"),
            ] {
                let (mut stream, _) = socket.accept().unwrap();
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                assert_eq!(line.split_whitespace().nth(1), Some(path));
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            }
        });
        let chrome = ChromeResearch::new(port).unwrap();
        let request = Request {
            operation: Operation::FocusTab,
            target: "netflix".into(),
        };
        let Outcome::Clarify(choice) = chrome.run(request) else {
            panic!("Expected two Netflix tabs");
        };
        assert_eq!(choice.candidates.len(), 2);
        assert!(!Outcome::Clarify(choice.clone())
            .text()
            .contains("Private mail"));
        assert!(chrome
            .perform(&choice.request, &choice.candidates[1])
            .text()
            .contains("B show"));
        worker.join().unwrap();
    }
}
