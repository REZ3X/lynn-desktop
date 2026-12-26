use crate::browser_action::BrowserAction;
use crate::mcp_client::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{atomic::AtomicBool, Arc, Mutex};
use std::time::{Duration, Instant};
use url::Url;

const YOUTUBE: &str = "https://www.youtube.com";
const PACKAGE_VERSION: &str = "0.0.87";

const PAGE: &str = r#"() => ({url: location.href, title: document.title})"#;
const SEARCH_RESULT: &str = r#"() => {
    if (location.origin !== "https://www.youtube.com" || location.pathname !== "/results") return null;
    for (const link of document.querySelectorAll('ytd-video-renderer a#video-title[href]')) {
        const url = new URL(link.href);
        if (url.origin === location.origin && url.pathname === "/watch" &&
            /^[\w-]{11}$/.test(url.searchParams.get("v") ?? "")) return url.href;
    }
    return null;
}"#;
const SEARCH_CANDIDATES: &str = r#"() => {
    if (location.origin !== "https://www.youtube.com" || location.pathname !== "/results") return [];
    return [...document.querySelectorAll('ytd-video-renderer a#video-title[href]')].slice(0, 10).flatMap(link => {
        const url = new URL(link.href);
        const id = url.searchParams.get("v");
        return url.origin === location.origin && url.pathname === "/watch" && /^[\w-]{11}$/.test(id ?? "")
            ? [{id, title: (link.textContent ?? "").trim().slice(0, 240)}] : [];
    });
}"#;
const MEDIA: &str = r##"() => {
    const player = document.querySelector("#movie_player");
    if (!player) return null;
    const signIn = player.getPlayerResponse?.()?.playabilityStatus?.status === "LOGIN_REQUIRED";
    const video = player.querySelector("video");
    if (!video && !signIn) return null;
    const visible = selector => {
        const button = player.querySelector(selector);
        return !!button && button.getClientRects().length > 0 &&
            getComputedStyle(button).visibility === "visible";
    };
    return { url: location.href, time: video?.currentTime ?? 0, paused: video?.paused ?? true, signIn,
        moving: !!video && !video.paused && !video.ended && !video.seeking &&
            video.readyState >= 2 && !player.classList.contains("ad-showing"),
        playControl: visible("button.ytp-large-play-button") ? "large" :
            visible("button.ytp-play-button") ? "bar" : null };
}"##;

#[derive(Default)]
pub struct Browser(Mutex<Option<Connector>>);

pub enum Mode {
    Dedicated,
    Existing {
        channel: &'static str,
        profile: Option<String>,
    },
}

impl Mode {
    pub fn existing(channel: &str, profile: Option<String>) -> Result<Self, String> {
        let channel = match channel {
            "chrome" => "chrome",
            "msedge" => "msedge",
            _ => return Err("Choose chrome or msedge for the existing browser.".into()),
        };
        if profile.as_ref().is_some_and(|name| {
            name.is_empty()
                || name.len() > 80
                || name == "."
                || name == ".."
                || name.contains(['/', '\\', ':'])
                || name.chars().any(char::is_control)
        }) {
            return Err(
                "Supply a browser profile folder name, such as Default or Profile 1.".into(),
            );
        }
        Ok(Self::Existing { channel, profile })
    }

    fn browser_name(&self) -> &'static str {
        match self {
            Self::Dedicated => "Lynn’s browser",
            Self::Existing { .. } => "your browser",
        }
    }
}

struct Connector {
    entry: PathBuf,
    mode: Mode,
    session: Option<Session>,
}

impl Browser {
    pub fn enabled(entry: PathBuf, mode: Mode) -> Result<Self, String> {
        let entry = entry
            .canonicalize()
            .map_err(|_| "Playwright MCP’s cli.js was not found.")?;
        let package = entry
            .parent()
            .ok_or("Playwright MCP’s package path is invalid.")?
            .join("package.json");
        let package = std::fs::read(&package)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
        if entry.file_name().is_none_or(|name| name != "cli.js")
            || !package.is_some_and(|package| {
                package["name"] == "@playwright/mcp" && package["version"] == PACKAGE_VERSION
            })
        {
            return Err(format!(
                "Choose cli.js from @playwright/mcp version {PACKAGE_VERSION}."
            ));
        }
        Ok(Self(Mutex::new(Some(Connector {
            entry,
            mode,
            session: None,
        }))))
    }

    pub fn available(&self) -> bool {
        self.0.lock().is_ok_and(|state| state.is_some())
    }

    pub fn search_candidates(
        &self,
        data: &Path,
        query: &str,
        cancellation: Arc<AtomicBool>,
    ) -> Result<Vec<Candidate>, String> {
        let action = crate::browser_action::entertainment_search(
            crate::browser_action::Service::YouTube,
            query,
        )
        .ok_or("Invalid YouTube search.")?;
        let url = action
            .youtube_destination()
            .ok_or("Invalid YouTube destination.")?;
        self.run_task(data, cancellation, |session| {
            session.search_candidates(&url)
        })
        .ok_or_else(|| "Connect Playwright MCP for YouTube search.".to_owned())?
    }

    pub fn task_open(
        &self,
        data: &Path,
        action: &BrowserAction,
        cancellation: Arc<AtomicBool>,
    ) -> Option<Result<Outcome, String>> {
        let url = action.youtube_destination()?;
        self.run_task(data, cancellation, |session| {
            session.open(&url, action.requests_playback())
        })
    }

    pub fn task_focus(
        &self,
        data: &Path,
        title: &str,
        cancellation: Arc<AtomicBool>,
    ) -> Option<Result<Outcome, String>> {
        self.run_task(data, cancellation, |session| session.focus(title))
    }

    fn run_task<T>(
        &self,
        data: &Path,
        cancellation: Arc<AtomicBool>,
        operation: impl FnOnce(&mut Session) -> Result<T, String>,
    ) -> Option<Result<T, String>> {
        self.run(data, |session| {
            session.client.set_cancellation(Some(cancellation));
            let result = operation(session);
            session.client.set_cancellation(None);
            result
        })
    }

    pub fn task_tabs(
        &self,
        data: &Path,
        task: &str,
        cancellation: Arc<AtomicBool>,
    ) -> Result<Vec<GeneralTab>, String> {
        self.run_task(data, cancellation, |session| session.discover(task))
            .ok_or("Connect Playwright MCP for browser tasks.")?
    }

    pub fn task_navigate(
        &self,
        data: &Path,
        task: &str,
        url: &str,
        cancellation: Arc<AtomicBool>,
    ) -> Result<WebResult, String> {
        let url = web_url(url).ok_or("Use an HTTP or HTTPS URL without embedded credentials.")?;
        self.run_task(data, cancellation, |session| session.navigate(task, &url))
            .ok_or("Connect Playwright MCP for browser tasks.")?
    }

    pub fn target_label(
        &self,
        task: &str,
        id: &str,
        control: Option<&str>,
    ) -> Result<String, String> {
        let state = self
            .0
            .lock()
            .map_err(|_| "Browser connection unavailable.")?;
        let session = state
            .as_ref()
            .and_then(|connector| connector.session.as_ref())
            .ok_or("Discover the browser tabs again.")?;
        session.target_label(task, id, control)
    }

    pub fn task_web_action(
        &self,
        data: &Path,
        task: &str,
        id: &str,
        action: WebAction<'_>,
        cancellation: Arc<AtomicBool>,
    ) -> Result<WebResult, String> {
        self.run_task(data, cancellation, |session| {
            session.web_action(task, id, action)
        })
        .ok_or("Connect Playwright MCP for browser tasks.")?
    }

    pub fn disconnect(&self) {
        if let Ok(mut browser) = self.0.lock() {
            *browser = None;
        }
    }

    pub fn open(&self, data: &Path, action: &BrowserAction) -> Option<Result<Outcome, String>> {
        let url = action.youtube_destination()?;
        self.run(data, |session| {
            session.open(&url, action.requests_playback())
        })
    }

    pub fn focus(&self, data: &Path, title: &str) -> Option<Result<Outcome, String>> {
        self.run(data, |session| session.focus(title))
    }

    fn run<T>(
        &self,
        data: &Path,
        operation: impl FnOnce(&mut Session) -> Result<T, String>,
    ) -> Option<Result<T, String>> {
        let Ok(mut browser) = self.0.lock() else {
            return Some(Err("Lynn’s browser is unavailable.".into()));
        };
        let connector = browser.as_mut()?;
        if connector.session.is_none() {
            let dir = data.join("playwright-browser");
            let command = Session::command(&connector.entry, &dir, &connector.mode)
                .and_then(|mut command| Session::start(&mut command, &connector.mode));
            match command {
                Ok(session) => connector.session = Some(session),
                Err(error) => return Some(Err(error)),
            }
        }
        let result = operation(connector.session.as_mut().expect("started browser MCP"));
        if result.is_err() {
            connector.session = None;
        }
        Some(result)
    }
}

pub struct Outcome {
    pub reply: String,
    pub video_id: Option<String>,
    pub verified: bool,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Candidate {
    pub id: String,
    pub title: String,
}

#[derive(Deserialize)]
struct Page {
    url: String,
    title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Media {
    url: String,
    time: f64,
    paused: bool,
    moving: bool,
    sign_in: bool,
    play_control: Option<PlayControl>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum PlayControl {
    Large,
    Bar,
}

enum Playback {
    Confirmed,
    SignInRequired,
    Unconfirmed,
}

impl PlayControl {
    fn selector(self) -> &'static str {
        match self {
            Self::Large => "#movie_player button.ytp-large-play-button",
            Self::Bar => "#movie_player button.ytp-play-button",
        }
    }
}

#[derive(Clone)]
struct Tab {
    index: u64,
    url: Url,
    title: String,
}

#[derive(Clone, Serialize)]
pub struct GeneralTab {
    pub id: String,
    pub title: String,
    pub url: String,
}

struct ObservedTab {
    task: String,
    tab: Tab,
    controls: HashMap<String, String>,
}

#[derive(Serialize)]
pub struct GeneralPage {
    pub tab: GeneralTab,
    pub text: String,
    pub controls: Vec<(String, String)>,
}

#[derive(Clone, Copy)]
pub enum WebAction<'a> {
    Read,
    Click(&'a str),
    Fill(&'a str, &'a str),
    Scroll(&'a str, u32),
    Focus,
}

pub struct WebResult {
    pub verified: bool,
    pub summary: String,
    pub data: Value,
}

struct Session {
    client: Client,
    browser_name: &'static str,
    observed: HashMap<String, ObservedTab>,
}

impl Session {
    fn command(entry: &Path, dir: &Path, mode: &Mode) -> Result<Command, String> {
        std::fs::create_dir_all(dir)
            .map_err(|_| "Lynn couldn’t create its browser data folder.")?;
        let mut command = Command::new("node");
        command
            .arg(entry)
            .current_dir(dir)
            .arg("--output-dir")
            .arg(dir.join("mcp-output"))
            .args([
                "--snapshot-mode",
                "none",
                "--codegen",
                "none",
                "--timeout-action",
                "2200",
                "--timeout-navigation",
                "12000",
                "--timeout-settle",
                "0",
                "--sandbox",
                "--no-webmcp",
            ]);
        match mode {
            Mode::Dedicated => {
                command
                    .args(["--browser", "chromium", "--user-data-dir"])
                    .arg(dir.join("profile"));
            }
            Mode::Existing { channel, profile } => {
                command.args([
                    "--browser",
                    channel,
                    "--extension",
                    "--session-name",
                    "Lynn",
                    "--no-tab-group",
                ]);
                if let Some(profile) = profile {
                    command.arg("--profile-dir-name").arg(profile);
                }
            }
        }
        for (name, _) in std::env::vars_os() {
            if name
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("PLAYWRIGHT_MCP_")
            {
                command.env_remove(name);
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000); // CREATE_NO_WINDOW for the Node process.
        }
        Ok(command)
    }

    fn start(command: &mut Command, mode: &Mode) -> Result<Self, String> {
        let mut client = Client::start(command, "Playwright MCP", "lynn-browser", None)?;
        let tools = client.request("tools/list", json!({}))?;
        let tools = tools["tools"]
            .as_array()
            .ok_or("Playwright MCP returned no browser tools.")?;
        if ![
            "browser_tabs",
            "browser_evaluate",
            "browser_click",
            "browser_snapshot",
            "browser_type",
        ]
        .iter()
        .all(|name| tools.iter().any(|tool| tool["name"] == *name))
        {
            return Err(
                "This Playwright MCP connection is missing a required browser tool.".into(),
            );
        }
        Ok(Self {
            client,
            browser_name: mode.browser_name(),
            observed: HashMap::new(),
        })
    }

    fn raw_tool(&mut self, name: &str, args: Value) -> Result<String, String> {
        let result = self
            .client
            .request("tools/call", json!({"name":name,"arguments":args}))?;
        if result["isError"] == true {
            return Err(format!("The request couldn’t complete. Check {0} and approve the Playwright connection if prompted.", self.browser_name));
        }
        let output = result["content"][0]["text"]
            .as_str()
            .ok_or("Playwright MCP returned an unreadable reply.")?;
        Ok(output.to_owned())
    }

    fn tool(&mut self, name: &str, args: Value) -> Result<String, String> {
        let output = self.raw_tool(name, args)?;
        Ok(output
            .strip_prefix("### Result\n")
            .unwrap_or(&output)
            .split("\n### ")
            .next()
            .unwrap_or_default()
            .trim()
            .into())
    }

    fn evaluate<T: serde::de::DeserializeOwned>(
        &mut self,
        script: &'static str,
    ) -> Result<T, String> {
        let output = self.tool(
            "browser_evaluate",
            json!({"function":script,"format":"json"}),
        )?;
        serde_json::from_str(&output)
            .map_err(|_| "Playwright MCP couldn’t read the selected page.".into())
    }

    fn general_tabs(&mut self) -> Result<Vec<Tab>, String> {
        self.tool("browser_tabs", json!({"action":"list"}))
            .map(|output| output.lines().filter_map(parse_web_tab).collect())
    }

    fn bind(&mut self, task: &str, tab: Tab) -> GeneralTab {
        let id = uuid::Uuid::new_v4().to_string();
        let public = GeneralTab {
            id: id.clone(),
            title: crate::entertainment::clean_label(&tab.title),
            url: display_url(&tab.url),
        };
        self.observed.insert(
            id,
            ObservedTab {
                task: task.into(),
                tab,
                controls: HashMap::new(),
            },
        );
        public
    }

    fn discover(&mut self, task: &str) -> Result<Vec<GeneralTab>, String> {
        let tabs = self.general_tabs()?;
        self.observed.clear();
        Ok(tabs
            .into_iter()
            .take(30)
            .map(|tab| self.bind(task, tab))
            .collect())
    }

    fn target(&self, task: &str, id: &str) -> Result<&ObservedTab, String> {
        self.observed
            .get(id)
            .filter(|target| target.task == task)
            .ok_or("The browser target is stale. Discover the tabs again.".into())
    }

    fn target_label(&self, task: &str, id: &str, control: Option<&str>) -> Result<String, String> {
        let target = self.target(task, id)?;
        let page = format!(
            "“{}” ({})",
            crate::entertainment::clean_label(&target.tab.title),
            display_url(&target.tab.url)
        );
        if let Some(reference) = control {
            let label = target
                .controls
                .get(reference)
                .ok_or("Inspect the selected page before interacting with that control.")?;
            Ok(format!("{label} on {page}"))
        } else {
            Ok(page)
        }
    }

    fn select_general(&mut self, tab: &Tab) -> Result<Page, String> {
        let tabs = self.general_tabs()?;
        if !tabs
            .iter()
            .any(|live| live.index == tab.index && live.url == tab.url && live.title == tab.title)
            || tabs
                .iter()
                .filter(|live| live.url == tab.url && live.title == tab.title)
                .count()
                != 1
        {
            return Err("The browser tab changed or is ambiguous. Discover the tabs again.".into());
        }
        self.tool("browser_tabs", json!({"action":"select","index":tab.index}))?;
        let page: Page = self.evaluate(PAGE)?;
        if web_url(&page.url).as_ref() != Some(&tab.url) || page.title != tab.title {
            return Err("The browser tab changed before the action. Inspect it again.".into());
        }
        Ok(page)
    }

    fn navigate(&mut self, task: &str, url: &Url) -> Result<WebResult, String> {
        self.tool("browser_tabs", json!({"action":"new","url":url.as_str()}))?;
        let page: Page = self.evaluate(PAGE)?;
        let actual = web_url(&page.url).ok_or("The browser opened an unsupported location.")?;
        if actual.origin() != url.origin() {
            return Ok(WebResult { verified:false, summary:"The requested page redirected to a different site. Discover and approve that tab before interacting.".into(), data:Value::Null });
        }
        if &actual != url {
            return Ok(WebResult { verified:false, summary:"The browser opened a different page on the requested site. Discover and approve the resulting tab.".into(), data:Value::Null });
        }
        let tabs = self.general_tabs()?;
        let mut matches = tabs
            .into_iter()
            .filter(|tab| tab.url == actual && tab.title == page.title);
        let tab = matches
            .next()
            .ok_or("The opened browser page was not in the tab list.")?;
        if matches.next().is_some() {
            return Err("Multiple browser tabs match. Discover their current state.".into());
        }
        if self.observed.values().any(|observed| observed.task != task) {
            self.observed.clear();
        }
        let bound = self.bind(task, tab);
        Ok(WebResult {
            verified: true,
            summary: format!("Opened {}.", bound.url),
            data: json!(bound),
        })
    }

    fn snapshot_lines(&mut self) -> Result<(String, HashMap<String, String>), String> {
        let snapshot = self.raw_tool("browser_snapshot", json!({"depth": 12}))?;
        let snapshot = snapshot
            .split_once("### Snapshot")
            .map_or(snapshot.as_str(), |(_, snapshot)| snapshot);
        let mut controls = HashMap::new();
        let mut lines = Vec::new();
        for line in snapshot.lines().map(str::trim) {
            if !line.starts_with("- ") || sensitive_control(line) {
                continue;
            }
            let line = line
                .chars()
                .filter(|ch| !ch.is_control())
                .take(180)
                .collect::<String>();
            if let Some(reference) = snapshot_ref(&line) {
                if controls.len() < 25 {
                    controls.insert(reference.into(), line.clone());
                }
            }
            if lines.iter().map(String::len).sum::<usize>() < 4000 {
                lines.push(line);
            }
        }
        Ok((lines.join("\n"), controls))
    }

    fn web_action(
        &mut self,
        task: &str,
        id: &str,
        action: WebAction<'_>,
    ) -> Result<WebResult, String> {
        let tab = self.target(task, id)?.tab.clone();
        let before = self.select_general(&tab)?;
        match action {
            WebAction::Read => {
                let (text, controls) = self.snapshot_lines()?;
                let page: Page = self.evaluate(PAGE)?;
                if page.url != before.url || page.title != before.title {
                    return Err(
                        "The page changed while reading. Inspect the current tab again.".into(),
                    );
                }
                let target = self.observed.get_mut(id).expect("selected tab");
                target.controls = controls;
                let data = GeneralPage {
                    tab: GeneralTab {
                        id: id.into(),
                        title: crate::entertainment::clean_label(&tab.title),
                        url: display_url(&tab.url),
                    },
                    text,
                    controls: target
                        .controls
                        .iter()
                        .map(|(reference, label)| (reference.clone(), label.clone()))
                        .collect(),
                };
                return Ok(WebResult {
                    verified: true,
                    summary: format!("Read the approved page {}.", display_url(&tab.url)),
                    data: json!(data),
                });
            }
            WebAction::Focus => {
                return Ok(WebResult {
                    verified: true,
                    summary: format!("Focused {}.", display_url(&tab.url)),
                    data: Value::Null,
                })
            }
            _ => {}
        }
        let result = match action {
            WebAction::Click(reference) | WebAction::Fill(reference, _) => {
                let expected = self
                    .target(task, id)?
                    .controls
                    .get(reference)
                    .cloned()
                    .ok_or("Inspect the tab before using an element reference.")?;
                let (before_snapshot, fresh) = self.snapshot_lines()?;
                if fresh.get(reference) != Some(&expected) {
                    return Err("That browser control changed. Inspect the page again.".into());
                }
                let page: Page = self.evaluate(PAGE)?;
                if page.url != before.url || page.title != before.title {
                    return Err("The selected page changed before the action.".into());
                }
                if let WebAction::Fill(_, text) = action {
                    let details = self.tool("browser_evaluate", json!({"target":reference,
                        "function":"el => ({tag:el.tagName,type:el.type || '',autocomplete:el.autocomplete || ''})","format":"json"}))?;
                    let details: Value = serde_json::from_str(&details)
                        .map_err(|_| "Could not inspect the text field.")?;
                    let tag = details["tag"].as_str().unwrap_or_default();
                    let kind = details["type"].as_str().unwrap_or_default();
                    let autocomplete = details["autocomplete"].as_str().unwrap_or_default();
                    if !matches!(tag, "INPUT" | "TEXTAREA")
                        || sensitive_control(autocomplete)
                        || matches!(
                            kind,
                            "password"
                                | "hidden"
                                | "file"
                                | "button"
                                | "submit"
                                | "reset"
                                | "checkbox"
                                | "radio"
                        )
                    {
                        return Err("Choose an ordinary editable text field. Enter credentials and payment details yourself.".into());
                    }
                    self.tool(
                        "browser_type",
                        json!({"target":reference,"element":expected,"text":text,"submit":false}),
                    )?;
                    let page: Page = self.evaluate(PAGE)?;
                    if page.url != before.url || page.title != before.title {
                        self.observed.remove(id);
                        return Ok(WebResult { verified:false, summary:"The page changed while filling the text field. Inspect the resulting tab again.".into(),data:Value::Null });
                    }
                    let actual = self.tool(
                        "browser_evaluate",
                        json!({"target":reference,
                        "function":"el => el.value","format":"json"}),
                    );
                    let verified = actual
                        .ok()
                        .and_then(|value| serde_json::from_str::<String>(&value).ok())
                        .as_deref()
                        == Some(text);
                    WebResult {
                        verified,
                        summary: if verified {
                            "The text field contains the approved value.".into()
                        } else {
                            "The text was sent, but its value could not be verified.".into()
                        },
                        data: Value::Null,
                    }
                } else {
                    self.tool(
                        "browser_click",
                        json!({"target":reference,"element":expected}),
                    )?;
                    let page: Page = self.evaluate(PAGE)?;
                    let same_origin = web_url(&page.url)
                        .is_some_and(|actual| actual.origin() == tab.url.origin());
                    if !same_origin {
                        self.observed.remove(id);
                        return Ok(WebResult { verified:false, summary:"The click opened a different site. Approve the resulting tab before interacting.".into(),data:Value::Null });
                    }
                    let verified = page.url != before.url
                        || page.title != before.title
                        || self
                            .snapshot_lines()
                            .is_ok_and(|(after, _)| after != before_snapshot);
                    if page.url != before.url || page.title != before.title {
                        self.observed.remove(id);
                    }
                    WebResult {
                        verified,
                        summary: if verified {
                            "The page changed after the approved click.".into()
                        } else {
                            "The click was sent, but its effect could not be verified.".into()
                        },
                        data: Value::Null,
                    }
                }
            }
            WebAction::Scroll(direction, amount) => {
                let sign = if direction == "up" { -1 } else { 1 };
                let expected = serde_json::to_string(&before.url).unwrap();
                let script = format!("() => {{ if (location.href !== {expected}) return null; const before = scrollY; window.scrollBy(0, {}); return {{before, after:scrollY}}; }}", sign * i64::from(amount) * 200);
                let response = self.tool(
                    "browser_evaluate",
                    json!({"function":script,"format":"json"}),
                )?;
                let value: Value =
                    serde_json::from_str(&response).map_err(|_| "Could not verify scrolling.")?;
                let verified = value.get("before").is_some()
                    && value.get("after").is_some()
                    && value["before"] != value["after"];
                WebResult {
                    verified,
                    summary: if verified {
                        "The selected page scrolled.".into()
                    } else {
                        "The selected page did not move.".into()
                    },
                    data: Value::Null,
                }
            }
            WebAction::Read | WebAction::Focus => unreachable!(),
        };
        if let Some(target) = self.observed.get_mut(id) {
            target.controls.clear();
        }
        Ok(result)
    }

    fn tabs(&mut self) -> Result<Vec<Tab>, String> {
        self.tool("browser_tabs", json!({"action":"list"}))
            .map(|output| output.lines().filter_map(parse_tab).collect())
    }

    fn select(&mut self, url: &Url) -> Result<Page, String> {
        let tabs = self.tabs()?;
        if let Some(tab) = tabs.iter().find(|tab| same_page(&tab.url, url)) {
            self.tool("browser_tabs", json!({"action":"select","index":tab.index}))?;
        } else {
            self.tool("browser_tabs", json!({"action":"new","url":url.as_str()}))?;
        }
        let page: Page = self.evaluate(PAGE)?;
        if parse_youtube(&page.url).is_none_or(|current| !same_page(&current, url)) {
            return Err(format!("A different page opened in {}. Check whether YouTube is asking for consent or sign-in.", self.browser_name));
        }
        Ok(page)
    }

    fn focus(&mut self, title: &str) -> Result<Outcome, String> {
        let title = title.to_lowercase();
        let tabs = self.tabs()?;
        let mut matches = tabs
            .iter()
            .filter(|tab| title.is_empty() || tab.title.to_lowercase().contains(&title));
        let Some(tab) = matches.next() else {
            return Ok(Outcome {
                reply: format!("I couldn’t find that YouTube tab in {}.", self.browser_name),
                video_id: None,
                verified: false,
            });
        };
        if matches.next().is_some() {
            return Ok(Outcome { reply: format!("There’s more than one matching YouTube tab in {}. Ask me to switch to YouTube and name the video.", self.browser_name), video_id: None, verified: false });
        }
        self.tool("browser_tabs", json!({"action":"select","index":tab.index}))?;
        let page: Page = self.evaluate(PAGE)?;
        if parse_youtube(&page.url).is_none_or(|current| !same_page(&current, &tab.url)) {
            return Err("That YouTube tab changed before I could verify the switch.".into());
        }
        Ok(Outcome {
            reply: format!(
                "I switched to {} in {}.",
                title_for_reply(&page.title),
                self.browser_name,
            ),
            video_id: None,
            verified: true,
        })
    }

    fn search_candidates(&mut self, url: &Url) -> Result<Vec<Candidate>, String> {
        self.select(url)?;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let page: Page = self.evaluate(PAGE)?;
            if parse_youtube(&page.url).is_none_or(|current| !same_page(&current, url)) {
                return Err("The YouTube search tab changed.".into());
            }
            let candidates: Vec<Candidate> = self.evaluate(SEARCH_CANDIDATES)?;
            let candidates = candidates
                .into_iter()
                .filter(|candidate| {
                    candidate.id.len() == 11
                        && candidate
                            .id
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
                        && !candidate.title.trim().is_empty()
                })
                .take(10)
                .map(|mut candidate| {
                    candidate.title = crate::entertainment::clean_label(&candidate.title);
                    candidate
                })
                .collect::<Vec<_>>();
            if !candidates.is_empty() || Instant::now() >= deadline {
                return Ok(candidates);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn open(&mut self, url: &Url, play: bool) -> Result<Outcome, String> {
        let mut page = self.select(url)?;
        let mut video = video_id(url).map(str::to_owned);
        if url.path() == "/results" && play {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let found: Option<String> = self.evaluate(SEARCH_RESULT)?;
                if let Some(id) = found
                    .as_deref()
                    .and_then(parse_youtube)
                    .as_ref()
                    .and_then(video_id)
                {
                    let id = id.to_owned();
                    let url = Url::parse(&format!("{YOUTUBE}/watch?v={id}"))
                        .expect("validated YouTube video ID");
                    page = self.select(&url)?;
                    video = Some(id);
                    break;
                }
                if Instant::now() >= deadline {
                    return Ok(Outcome {
                        reply:
                            "I opened YouTube search, but couldn’t find a playable video result."
                                .into(),
                        video_id: None,
                        verified: false,
                    });
                }
                std::thread::sleep(Duration::from_millis(300));
            }
        }

        let browser_name = self.browser_name;
        let mut verified = !play;
        let reply = if let Some(id) = video.as_deref().filter(|_| play) {
            let playback = self.verify_playback(id);
            verified = matches!(playback, Playback::Confirmed);
            let current = self.evaluate::<Page>(PAGE).ok().filter(|current| {
                parse_youtube(&current.url).as_ref().and_then(video_id) == Some(id)
            });
            let title = title_for_reply(current.as_ref().unwrap_or(&page).title.as_str());
            match playback {
                Playback::Confirmed => format!("I switched to {title} and verified it’s playing."),
                Playback::SignInRequired => format!(
                    "I opened {title}. YouTube asks you to sign in before it will play. Check {browser_name}.",
                ),
                Playback::Unconfirmed => format!(
                    "I opened {title}, but couldn’t verify playback. Check the player in {browser_name}.",
                ),
            }
        } else if url.path() == "/results" {
            format!("I opened YouTube search results in {browser_name}.")
        } else {
            format!("I opened YouTube in {browser_name}.")
        };
        Ok(Outcome {
            reply,
            video_id: video,
            verified,
        })
    }

    fn verify_playback(&mut self, id: &str) -> Playback {
        let deadline = Instant::now() + Duration::from_secs(7);
        let mut clicked = false;
        let mut previous = None;
        while Instant::now() < deadline {
            let Ok(media) = self.evaluate::<Option<Media>>(MEDIA) else {
                return Playback::Unconfirmed;
            };
            if let Some(media) = media {
                if parse_youtube(&media.url).as_ref().and_then(video_id) != Some(id) {
                    return Playback::Unconfirmed;
                }
                if media.sign_in {
                    return Playback::SignInRequired;
                }
                if media.moving {
                    if previous.is_some_and(|time| media.time - time >= 0.2) {
                        return Playback::Confirmed;
                    }
                    if previous.is_none_or(|time| media.time < time) {
                        previous = Some(media.time);
                    }
                } else {
                    previous = None;
                }
                if let Some(control) = media.play_control.filter(|_| media.paused && !clicked) {
                    clicked = true;
                    let _ = self.tool(
                        "browser_click",
                        json!({
                            "element":"YouTube Play button","target":control.selector()
                        }),
                    );
                }
            } else {
                previous = None;
            }
            std::thread::sleep(Duration::from_millis(400));
        }
        Playback::Unconfirmed
    }
}

pub(crate) fn web_url(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

fn display_url(url: &Url) -> String {
    let mut url = url.clone();
    url.set_query(None);
    url.set_fragment(None);
    url.to_string().chars().take(220).collect()
}

fn sensitive_control(line: &str) -> bool {
    let text = line.to_ascii_lowercase();
    [
        "password",
        "api key",
        "access token",
        "private key",
        "secret key",
        "one-time-code",
        "credit card",
        "cc-number",
        "cc-csc",
        "security code",
        "current-password",
        "new-password",
        "username",
    ]
    .iter()
    .any(|pattern| text.contains(pattern))
}

fn snapshot_ref(line: &str) -> Option<&str> {
    let (_, rest) = line.rsplit_once("[ref=")?;
    let (reference, _) = rest.split_once(']')?;
    (reference.len() <= 18
        && reference.starts_with('e')
        && reference[1..].bytes().all(|byte| byte.is_ascii_digit())
        && reference.len() > 1)
        .then_some(reference)
}

fn parse_web_tab(line: &str) -> Option<Tab> {
    let (index, description) = line.strip_prefix("- ")?.split_once(": ")?;
    let description = description
        .strip_prefix("(current) ")
        .unwrap_or(description);
    let (title, url) = description
        .strip_prefix('[')?
        .strip_suffix(')')?
        .rsplit_once("](")?;
    Some(Tab {
        index: index.parse().ok()?,
        url: web_url(url)?,
        title: title.into(),
    })
}

fn parse_youtube(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    (url.scheme() == "https"
        && url.host_str() == Some("www.youtube.com")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

fn video_id(url: &Url) -> Option<&str> {
    let query = url.query()?;
    let (_, id) = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == "v")?;
    (url.path() == "/watch"
        && id.len() == 11
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')))
    .then_some(id)
}

fn same_page(left: &Url, right: &Url) -> bool {
    if let Some(id) = video_id(right) {
        video_id(left) == Some(id)
    } else {
        left == right
    }
}

fn parse_tab(line: &str) -> Option<Tab> {
    let (index, description) = line.strip_prefix("- ")?.split_once(": ")?;
    let description = description
        .strip_prefix("(current) ")
        .unwrap_or(description);
    let (title, url) = description
        .strip_prefix('[')?
        .strip_suffix(')')?
        .rsplit_once("](")?;
    Some(Tab {
        index: index.parse().ok()?,
        url: parse_youtube(url)?,
        title: title.into(),
    })
}

fn title_for_reply(title: &str) -> String {
    let title = title.trim();
    let title = title.strip_suffix(" - YouTube").unwrap_or(title);
    let title = crate::entertainment::clean_label(title);
    if title.is_empty() || matches!(title.as_str(), "-" | "- YouTube" | "YouTube") {
        "the YouTube video".into()
    } else {
        title
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_action::{chat_video, ChatVideo};

    fn real_session(dir: &Path) -> Session {
        let entry =
            std::env::var_os("LYNN_TEST_MCP_CLI").expect("path to pinned Playwright MCP cli.js");
        let mut command = Session::command(Path::new(&entry), dir, &Mode::Dedicated).unwrap();
        command.args(["--headless", "--no-sandbox"]);
        if let Some(executable) = std::env::var_os("LYNN_TEST_CHROMIUM") {
            command.arg("--executable-path").arg(executable);
        }
        Session::start(&mut command, &Mode::Dedicated).unwrap()
    }

    #[test]
    fn existing_mode_connects_through_the_extension_in_the_selected_profile() {
        let dir = tempfile::tempdir().unwrap();
        let mode = Mode::existing("msedge", Some("Profile 1".into())).unwrap();
        let command = Session::command(Path::new("cli.js"), dir.path(), &mode).unwrap();
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_str().unwrap())
            .collect();

        assert!(args.windows(2).any(|pair| pair == ["--browser", "msedge"]));
        assert!(args
            .windows(2)
            .any(|pair| pair == ["--profile-dir-name", "Profile 1"]));
        assert!(args.contains(&"--extension"));
        assert!(!args.contains(&"--user-data-dir"));
        assert!(!args.contains(&"--cdp-endpoint"));
        assert!(!args.contains(&"--close-tabs-on-disconnect"));
        assert!(Mode::existing("firefox", None).is_err());
        assert!(Mode::existing("chrome", Some("../Default".into())).is_err());
    }

    #[test]
    fn tab_listing_accepts_only_youtube_and_matches_the_exact_video() {
        let tab = parse_tab(
            "- 2: (current) [A title (2026)](https://www.youtube.com/watch?v=aqz-KE-bpKQ)",
        )
        .unwrap();
        assert_eq!(tab.index, 2);
        assert_eq!(tab.title, "A title (2026)");
        assert_eq!(video_id(&tab.url), Some("aqz-KE-bpKQ"));
        assert!(
            parse_tab("- 2: [YouTube](https://www.youtube.com.example/watch?v=aqz-KE-bpKQ)")
                .is_none()
        );
        assert!(
            parse_tab("- 2: [YouTube](https://user@www.youtube.com/watch?v=aqz-KE-bpKQ)").is_none()
        );
        assert!(!same_page(
            &tab.url,
            &parse_youtube("https://www.youtube.com/watch?v=eRsGyueVLvQ").unwrap()
        ));
    }

    #[test]
    fn only_play_requests_use_playback_and_open_uses_the_same_search_route() {
        let Some(ChatVideo::Open(play)) = chat_video("Play Big Buck Bunny on YouTube", false, None)
        else {
            panic!("explicit play request must reach the browser");
        };
        let Some(ChatVideo::Open(open)) =
            chat_video("Open YouTube and open Big Buck Bunny", false, None)
        else {
            panic!("explicit open request must reach the browser");
        };
        assert_eq!(play.youtube_destination(), open.youtube_destination());
        assert!(play.requests_playback());
        assert!(!open.requests_playback());
    }

    fn install_controlled_pages(session: &mut Session) {
        // Serve controlled pages inside the real, dedicated Playwright profile.
        // The player uses a live media stream so the browser's clock must advance.
        let fixture = r#"async page => {
            const result = '<ytd-video-renderer><a id="video-title" href="/watch?v=abcdef12345">Lynn Pilot Clip</a></ytd-video-renderer>';
            const player = `<title>Lynn Pilot Clip - YouTube</title><div id="movie_player">
              <video muted playsinline></video><button class="ytp-play-button">Play</button></div>
              <script>
                const canvas = document.createElement('canvas');
                canvas.width = canvas.height = 32;
                const context = canvas.getContext('2d');
                const video = document.querySelector('video');
                setInterval(() => context.fillRect(Math.random() * 20, 0, 12, 12), 40);
                video.srcObject = canvas.captureStream(25);
                document.querySelector('button').onclick = () => video.play();
              </script>`;
            await page.context().route('https://www.youtube.com/**', route => {
                const url = new URL(route.request().url());
                let body = url.pathname === '/results' ? result : player;
                if (url.searchParams.get('v') === 'zzzzzzzzzzz') body = '<title>Decoy - YouTube</title>';
                if (url.searchParams.get('v') === 'bbbbbbbbbbb') body = '<title>Blocked - YouTube</title>';
                if (url.searchParams.get('v') === 'ccccccccccc') body =
                  '<div id="movie_player"></div><script>document.querySelector("div").getPlayerResponse = () => ({playabilityStatus:{status:"LOGIN_REQUIRED"}})</script>';
                return route.fulfill({status:200, contentType:'text/html', body});
            });
        }"#;
        session
            .tool("browser_run_code_unsafe", json!({"code":fixture}))
            .unwrap();
    }

    #[test]
    #[ignore = "requires actual Playwright MCP, Chromium, Cua Driver and the Qt native window fixture"]
    fn real_agent_loop_uses_browser_observations_and_approved_native_actions() {
        use crate::agent_controller::Controller;
        use crate::agent_runtime::{self, Call, Effect, ModelStep, Registry, Run, Status, Tool};
        use crate::chibi;
        use crate::native_app_driver::NativeAppDriver;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::Instant;
        let profile = tempfile::tempdir().unwrap();
        let mut session = real_session(profile.path());
        install_controlled_pages(&mut session);
        let browser = Browser::enabled(
            std::env::var_os("LYNN_TEST_MCP_CLI").unwrap().into(),
            Mode::Dedicated,
        )
        .unwrap();
        browser.0.lock().unwrap().as_mut().unwrap().session = Some(session);
        let driver = PathBuf::from(std::env::var_os("LYNN_TEST_CUA_DRIVER").unwrap());
        let native = NativeAppDriver::enabled(&driver, None).unwrap();
        let registry = Registry::new([
            Tool::SearchYoutube,
            Tool::PlayYoutube,
            Tool::FindWindows,
            Tool::InspectWindow,
            Tool::ClickWindow,
            Tool::ChibiStart,
            Tool::ChibiWait,
        ]);
        let controller = Controller::default();
        let mut run = Run::new(
            1,
            "Play the fixture tutorial and click Apply in the Lynn test fixture.".into(),
        );
        let task = run.id.clone();
        let _lease = controller.begin("integration-fixture", &run).unwrap();
        let allowed = || controller.allowed(&task);
        let children = controller.children("integration-fixture", &task).unwrap();
        let overlap = Arc::new(AtomicUsize::new(0));
        let worker: chibi::Worker = Arc::new(move |assignment, allowed, save| {
            overlap.fetch_add(1, Ordering::SeqCst);
            let started = Instant::now();
            while overlap.load(Ordering::SeqCst) < 2
                && allowed()
                && started.elapsed() < Duration::from_secs(5)
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(
                overlap.load(Ordering::SeqCst),
                2,
                "children did not overlap"
            );
            chibi::execute(&assignment, allowed, save, |_, previous, _| {
                let (name, args) = if assignment.application.is_empty() {
                    let video = &assignment.evidence[0]["data"][0];
                    assert_eq!(video["title"], "Lynn Pilot Clip");
                    (
                        "finish",
                        json!({"summary": format!("Evidence 1 identifies the tutorial {}", video["id"].as_str().unwrap()), "status":"completed"}),
                    )
                } else if let Some(previous) = previous {
                    assert_eq!(
                        previous.result.effect,
                        Effect::Verified,
                        "{}",
                        previous.result.summary
                    );
                    (
                        "finish",
                        json!({"summary":previous.result.summary,"status":"completed"}),
                    )
                } else {
                    ("locate_app", json!({"app":"Lynn test fixture"}))
                };
                Ok(ModelStep::Call(Call {
                    id: name.into(),
                    name: name.into(),
                    arguments: args,
                    wire: Value::Null,
                }))
            })
        });
        let mut child_ids = Vec::new();
        let mut model_calls = 0;
        let mut approvals = Vec::new();
        agent_runtime::execute_with_chibis(&mut run,&registry,allowed,|state,previous|{
            model_calls+=1;
            let (name,arguments)=match model_calls {
                1=>("plan",json!({"reason":"Two outcomes","steps":[{"description":"Verify playback","expected_result":"Playback advances","after":[]},{"description":"Activate Apply","expected_result":"Control activated","after":["Verify playback"]}]})),
                2=>("search_youtube",json!({"query":"Lynn Pilot Clip"})),
                3=>{assert_eq!(previous.unwrap().result.effect,Effect::Verified);
                    ("chibi_start",json!({"key":"tutorial","objective":"Identify the tutorial from the approved results","evidence":[1],"application":""}))},
                4=>{child_ids.push(previous.unwrap().result.data[0]["id"].as_str().unwrap().to_owned());
                    ("chibi_start",json!({"key":"app","objective":"Locate the fixture application","evidence":[],"application":"Lynn test fixture"}))},
                5=>{child_ids.push(previous.unwrap().result.data[0]["id"].as_str().unwrap().to_owned());
                    ("chibi_wait",json!({"children":child_ids}))},
                6=>{let previous=previous.unwrap();assert_eq!(previous.result.effect,Effect::Unverified);
                    let reports=previous.result.data.as_array().unwrap();
                    assert!(reports.iter().all(|report| report["status"]=="succeeded"),"{reports:?}");
                    let video=state.records[0].observation.as_ref().unwrap().data[0]["id"].as_str().unwrap();
                    assert!(reports[0]["result"].as_str().unwrap().contains(video));
                    assert!(reports[1]["result"].as_str().unwrap().contains("installed launcher"));
                    ("play_youtube",json!({"video_id":video}))},
                7=>{let previous=previous.unwrap();assert_eq!(previous.result.effect,Effect::Verified,"{}",previous.result.summary);
                    ("complete_step",json!({"step":1,"evidence":previous.record_id}))},
                8=>("find_windows",json!({"query":"Lynn test fixture"})),
                9=>{let previous=previous.unwrap();assert_eq!(previous.result.effect,Effect::Verified);
                    ("inspect_window",json!({"window":previous.result.data[0]}))},
                10=>{assert!(previous.unwrap().result.summary.contains("Apply"));
                    ("click_window",json!({"window":"Lynn test fixture","control":"Apply"}))},
                11=>{let previous=previous.unwrap();assert!(matches!(previous.result.effect,Effect::Verified|Effect::Unverified));
                    let path=PathBuf::from(std::env::var_os("LYNN_TEST_NATIVE_EFFECT").unwrap());
                    assert_eq!(std::fs::read_to_string(path).unwrap(),"applied");
                    if previous.result.effect==Effect::Verified {("complete_step",json!({"step":2,"evidence":previous.record_id}))}
                    else {("finish",json!({"summary":"Playback verified and click delivered; accessibility effect was uncertain.","status":"partial"}))}
                }
                _=>("finish",json!({"summary":"Playback and native click verified.","status":"completed"})),
            };
            Ok(ModelStep::Call(Call{id:model_calls.to_string(),name:name.into(),arguments,wire:Value::Null}))
        },|action,run,save| match action {
            agent_runtime::Action::ChibiStart {..} | agent_runtime::Action::ChibiWait {..} =>
                children.dispatch(&controller,action,run,&worker,&allowed,save),
            _ => crate::agent_tools::perform_with(&controller,&native,&browser,profile.path(),action,run,&allowed,save)
        },|state|{
            controller.publish(state)?;
            if let Some(approval)=&state.approval {
                if !approvals.contains(&approval.id) {
                    approvals.push(approval.id.clone());
                    controller.decide("integration-fixture",&state.id,&approval.id,true)?;
                }
            }
            Ok(())
        },|state|children.snapshot(state)).unwrap();
        children.drain();
        assert_eq!(approvals.len(), 6);
        assert_eq!(run.records.len(), 8);
        assert!(
            matches!(run.status, Status::Succeeded | Status::Partial),
            "{}",
            run.report()
        );
        assert_eq!(
            run.records[4].observation.as_ref().unwrap().effect,
            Effect::Verified
        );
        browser.disconnect();
        native.disconnect();
    }

    #[test]
    #[ignore = "requires the pinned Playwright MCP package and Chromium"]
    fn real_general_browser_reads_fills_and_clicks_approved_tab() {
        let profile = tempfile::tempdir().unwrap();
        let mut session = real_session(profile.path());
        let fixture = r#"async page => {
            await page.context().route('https://lynn-fixture.test/**', route => {
                if (route.request().url().endsWith('/redirect')) return route.fulfill({status:302,headers:{location:'https://outside-fixture.test/'}});
                const body = `<title>Lynn browser fixture</title><label>Report title<input aria-label="Report title"></label><button onclick="document.querySelector('#result').textContent='Applied'">Apply</button><p id="result">Ready</p><div style="height:2000px">Long page</div>`;
                return route.fulfill({status:200,contentType:'text/html',body});
            });
            await page.context().route('https://outside-fixture.test/**', route => route.fulfill({status:200,contentType:'text/html',body:'<title>Other domain</title>'}));
        }"#;
        session
            .tool("browser_run_code_unsafe", json!({"code":fixture}))
            .unwrap();
        let opened = session
            .navigate("task", &web_url("https://lynn-fixture.test/").unwrap())
            .unwrap();
        let id = opened.data["id"].as_str().unwrap().to_owned();
        assert!(opened.verified);
        assert!(session
            .web_action("other-task", &id, WebAction::Read)
            .is_err());
        let read = session.web_action("task", &id, WebAction::Read).unwrap();
        eprintln!("Browser page: {}", read.data);
        let controls = read.data["controls"].as_array().unwrap();
        let field = controls
            .iter()
            .find(|control| control[1].as_str().unwrap().contains("Report title"))
            .unwrap()[0]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(
            session
                .web_action("task", &id, WebAction::Fill(&field, "Lynn fixture"))
                .unwrap()
                .verified
        );
        let actual: Value = session
            .evaluate("() => document.querySelector('input').value")
            .unwrap();
        assert_eq!(actual, "Lynn fixture");
        let read = session.web_action("task", &id, WebAction::Read).unwrap();
        let apply = read.data["controls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|control| control[1].as_str().unwrap().contains("Apply"))
            .unwrap()[0]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(
            session
                .web_action("task", &id, WebAction::Click(&apply))
                .unwrap()
                .verified
        );
        assert_eq!(
            session
                .evaluate::<String>("() => document.querySelector('#result').textContent")
                .unwrap(),
            "Applied"
        );
        assert!(
            session
                .web_action("task", &id, WebAction::Scroll("down", 2))
                .unwrap()
                .verified
        );
        assert!(session.evaluate::<f64>("() => window.scrollY").unwrap() > 0.0);
        let redirected = session.navigate(
            "task",
            &web_url("https://lynn-fixture.test/redirect").unwrap(),
        );
        assert!(redirected.is_err() || redirected.is_ok_and(|result| !result.verified));
        assert!(session
            .observed
            .values()
            .all(|target| target.tab.url.host_str() != Some("outside-fixture.test")));
        assert!(web_url("file:///tmp/private").is_none());
    }

    #[test]
    #[ignore = "requires the pinned Playwright MCP package and Chromium"]
    fn real_mcp_search_select_and_verify_a_playing_video() {
        let profile = tempfile::tempdir().unwrap();
        let mut session = real_session(profile.path());
        install_controlled_pages(&mut session);
        let video = parse_youtube("https://www.youtube.com/watch?v=abcdef12345").unwrap();
        let decoy = parse_youtube("https://www.youtube.com/watch?v=zzzzzzzzzzz").unwrap();
        session.open(&video, false).unwrap();
        session.open(&decoy, false).unwrap();
        let browser = Browser::enabled(
            std::env::var_os("LYNN_TEST_MCP_CLI").unwrap().into(),
            Mode::Dedicated,
        )
        .unwrap();
        browser.0.lock().unwrap().as_mut().unwrap().session = Some(session);
        let Some(ChatVideo::Open(action)) =
            chat_video("Play Lynn Pilot Clip on YouTube", false, None)
        else {
            panic!("chat route did not recognize the play request");
        };
        let result = browser.open(profile.path(), &action).unwrap().unwrap();
        assert_eq!(result.video_id.as_deref(), Some("abcdef12345"));
        assert!(
            result.reply.contains("verified it’s playing"),
            "{}",
            result.reply
        );
        let page: Page = browser
            .run(profile.path(), |session| session.evaluate(PAGE))
            .unwrap()
            .unwrap();
        assert!(same_page(&parse_youtube(&page.url).unwrap(), &video));
        assert_eq!(
            browser
                .run(profile.path(), Session::tabs)
                .unwrap()
                .unwrap()
                .iter()
                .filter(|tab| same_page(&tab.url, &video))
                .count(),
            1
        );
        assert!(browser
            .focus(profile.path(), "")
            .unwrap()
            .unwrap()
            .reply
            .contains("more than one"));
        assert!(browser
            .focus(profile.path(), "decoy")
            .unwrap()
            .unwrap()
            .reply
            .contains("I switched to Decoy"));
        let blocked = parse_youtube("https://www.youtube.com/watch?v=bbbbbbbbbbb").unwrap();
        assert!(browser
            .run(profile.path(), |session| session.open(&blocked, true))
            .unwrap()
            .unwrap()
            .reply
            .contains("couldn’t verify playback"));
        let gated = parse_youtube("https://www.youtube.com/watch?v=ccccccccccc").unwrap();
        assert!(browser
            .run(profile.path(), |session| session.open(&gated, true))
            .unwrap()
            .unwrap()
            .reply
            .contains("YouTube asks you to sign in"));
        browser.disconnect();
        assert!(browser.open(profile.path(), &action).is_none());
        assert!(profile.path().join("profile").is_dir());
    }

    #[test]
    #[ignore = "requires public YouTube, the pinned Playwright MCP package, and Chromium"]
    fn real_youtube_search_and_playback() {
        let profile = tempfile::tempdir().unwrap();
        let mut session = real_session(profile.path());
        let Some(ChatVideo::Open(action)) = chat_video(
            "Play Big Buck Bunny 60fps 4K Official Blender Foundation Short Film on YouTube",
            false,
            None,
        ) else {
            panic!("missing play route")
        };
        let result = session
            .open(
                &action.youtube_destination().unwrap(),
                action.requests_playback(),
            )
            .unwrap();
        eprintln!("{}", result.reply);
        assert!(
            result.reply.contains("verified it’s playing")
                || result.reply.contains("YouTube asks you to sign in"),
            "{}",
            result.reply
        );
        let video_id = result.video_id.unwrap();
        let selected: Page = session.evaluate(PAGE).unwrap();
        assert_eq!(
            parse_youtube(&selected.url)
                .as_ref()
                .and_then(super::video_id),
            Some(video_id.as_str())
        );
    }
}
