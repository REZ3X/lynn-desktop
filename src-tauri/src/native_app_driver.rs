use crate::mcp_client::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{atomic::AtomicBool, Arc, Mutex};
use std::time::Duration;

const TOOLS: [&str; 3] = ["list_windows", "get_window_state", "click"];
const DRIVER_VERSION: &str = "0.73.7";

#[derive(Default)]
pub struct NativeAppDriver(Mutex<State>);

#[derive(Default)]
enum State {
    #[default]
    Disabled,
    Connected(Config),
    Disconnected,
}

struct Config {
    executable: PathBuf,
    vlc: Option<PathBuf>,
}

#[derive(Clone)]
enum WindowOperation {
    Inspect,
    Click(String),
    PauseVlc,
}

struct WindowRequest {
    window: String,
    operation: WindowOperation,
}

impl WindowRequest {
    fn parse(prompt: &str) -> Option<Self> {
        let prompt = prompt.trim().trim_end_matches(['.', '?', '!']);
        if prompt.chars().any(char::is_control) {
            return None;
        }
        let lower = prompt.to_ascii_lowercase();
        let prompt = ["could you ", "can you ", "please "]
            .iter()
            .find_map(|prefix| lower.starts_with(prefix).then(|| &prompt[prefix.len()..]))
            .unwrap_or(prompt);
        let lower = prompt.to_ascii_lowercase();
        let (window, operation) =
            if matches!(lower.as_str(), "pause vlc" | "pause vlc media player") {
                ("vlc", WindowOperation::PauseVlc)
            } else if lower.starts_with("inspect controls in ") {
                (
                    &prompt["inspect controls in ".len()..],
                    WindowOperation::Inspect,
                )
            } else if lower.starts_with("click ") {
                let end = lower.rfind(" in ")?;
                if end < "click ".len() {
                    return None;
                }
                let label = prompt["click ".len()..end]
                    .trim()
                    .trim_matches(['"', '“', '”'])
                    .trim();
                if label.is_empty() || label.chars().count() > 100 {
                    return None;
                }
                (
                    &prompt[end + " in ".len()..],
                    WindowOperation::Click(label.into()),
                )
            } else {
                return None;
            };
        let window = window.trim().trim_matches(['"', '“', '”']).trim();
        (!window.is_empty() && window.chars().count() <= 120).then(|| Self {
            window: window.into(),
            operation,
        })
    }
}

#[derive(Clone)]
pub struct ApprovedAction {
    window: Window,
    identity: ProcessIdentity,
    operation: WindowOperation,
}

impl ApprovedAction {
    pub fn label(&self) -> String {
        let title = crate::entertainment::clean_label(&self.window.title);
        match &self.operation {
            WindowOperation::Inspect => format!("Inspect controls in “{title}”"),
            WindowOperation::Click(label) => format!("Click “{label}” in “{title}”"),
            WindowOperation::PauseVlc => format!("Pause playback in “{title}”"),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct ProcessIdentity {
    executable: PathBuf,
    started: u64,
}

#[cfg(target_os = "linux")]
fn process_identity(pid: u32) -> Option<ProcessIdentity> {
    let directory = PathBuf::from(format!("/proc/{pid}"));
    let stat = std::fs::read_to_string(directory.join("stat")).ok()?;
    // The command name can contain spaces and parentheses. Start time is field 22.
    let started = stat
        .rsplit_once(") ")?
        .1
        .split_whitespace()
        .nth(19)?
        .parse()
        .ok()?;
    let executable = std::fs::read_link(directory.join("exe"))
        .ok()?
        .canonicalize()
        .ok()?;
    Some(ProcessIdentity {
        executable,
        started,
    })
}

#[cfg(windows)]
fn process_identity(pid: u32) -> Option<ProcessIdentity> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, FILETIME},
        System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    let mut times: [FILETIME; 4] = unsafe { std::mem::zeroed() };
    let found = unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let [created, exited, kernel, user] = &mut times;
        let result = GetProcessTimes(handle, created, exited, kernel, user);
        CloseHandle(handle);
        result != 0
    };
    if !found {
        return None;
    }
    let created = times[0];
    Some(ProcessIdentity {
        executable: crate::geometry::process_path(pid)?.canonicalize().ok()?,
        started: (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime),
    })
}

#[cfg(not(any(windows, target_os = "linux")))]
fn process_identity(_: u32) -> Option<ProcessIdentity> {
    None
}

fn is_browser(executable: &Path) -> bool {
    let name = executable
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    [
        "chrome",
        "google-chrome",
        "chromium",
        "msedge",
        "microsoft-edge",
        "brave",
        "firefox",
        "opera",
        "vivaldi",
        "waterfox",
        "librewolf",
        "zen-browser",
    ]
    .iter()
    .any(|browser| name == *browser || name.starts_with(&format!("{browser}-")))
}

impl NativeAppDriver {
    pub fn enabled(executable: &Path, vlc: Option<&Path>) -> Result<Self, String> {
        if !cfg!(any(windows, target_os = "linux")) {
            return Err("The native app pilot runs on Windows and Linux.".into());
        }
        let executable = checked_executable(executable, "cua-driver")?;
        let vlc = vlc
            .map(|path| checked_executable(path, "vlc"))
            .transpose()?;
        Ok(Self(Mutex::new(State::Connected(Config {
            executable,
            vlc,
        }))))
    }

    pub fn available(&self) -> bool {
        self.0
            .lock()
            .is_ok_and(|state| matches!(*state, State::Connected(_)))
    }

    pub fn find_windows(
        &self,
        query: &str,
        cancellation: Arc<AtomicBool>,
    ) -> Result<Vec<String>, String> {
        self.with_config(|config| {
            let list = config.session(
                &["list_windows"],
                json!({"desktop":{"display":true}}),
                |client| {
                    client.set_cancellation(Some(cancellation));
                    read_windows(client, json!({"on_screen_only":true}))
                },
            )?;
            let query = query.to_lowercase();
            Ok(list
                .windows
                .into_iter()
                .filter(|window| {
                    window.pid > 0
                        && window.pid != std::process::id()
                        && window.window_id > 0
                        && window.on_screen
                        && !window.title.trim().is_empty()
                        && (window.title.to_lowercase().contains(&query)
                            || window.app_name.to_lowercase().trim_end_matches(".exe") == query)
                        && process_identity(window.pid).is_some()
                })
                .take(12)
                .map(|window| crate::entertainment::clean_label(&window.title))
                .collect())
        })
    }

    pub fn prepare_inspection(&self, window: &str) -> Result<ApprovedAction, String> {
        self.with_config(|config| {
            config.prepare(WindowRequest {
                window: window.into(),
                operation: WindowOperation::Inspect,
            })
        })
    }

    pub fn prepare_click(&self, window: &str, control: &str) -> Result<ApprovedAction, String> {
        self.with_config(|config| {
            config.prepare(WindowRequest {
                window: window.into(),
                operation: WindowOperation::Click(control.into()),
            })
        })
    }

    pub fn execute_checked(
        &self,
        approval: &ApprovedAction,
        cancellation: Arc<AtomicBool>,
    ) -> Result<String, String> {
        self.with_config(|config| config.execute_with_cancel(approval, Some(cancellation)))
    }

    pub fn prepare(&self, prompt: &str) -> Option<Result<ApprovedAction, String>> {
        let request = WindowRequest::parse(prompt)?;
        if matches!(request.operation, WindowOperation::PauseVlc)
            && self
                .0
                .lock()
                .is_ok_and(|state| matches!(*state, State::Disabled))
        {
            return None;
        }
        Some(self.with_config(|config| config.prepare(request)))
    }

    pub fn execute(&self, approval: &ApprovedAction) -> String {
        self.with_config(|config| config.execute(approval))
            .unwrap_or_else(|error| error)
    }

    fn with_config<T>(&self, run: impl FnOnce(&Config) -> Result<T, String>) -> Result<T, String> {
        let state = self
            .0
            .lock()
            .map_err(|_| "Native app control is unavailable.")?;
        match &*state {
            State::Connected(config) => run(config),
            State::Disabled => {
                Err("Native app control is off. Start Lynn with Cua Driver to enable it.".into())
            }
            State::Disconnected => {
                Err("Native app control is disconnected. Restart Lynn to reconnect it.".into())
            }
        }
    }

    pub fn disconnect(&self) {
        if let Ok(mut state) = self.0.lock() {
            if matches!(*state, State::Connected(_)) {
                *state = State::Disconnected;
            }
        }
    }
}

fn checked_executable(path: &Path, name: &str) -> Result<PathBuf, String> {
    let path = path
        .canonicalize()
        .map_err(|_| format!("I couldn’t locate the {name} executable."))?;
    let expected = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    if !path.is_file()
        || !path
            .file_name()
            .and_then(|file| file.to_str())
            .is_some_and(|file| file.eq_ignore_ascii_case(&expected))
    {
        return Err(format!("Supply the path to the {expected} executable."));
    }
    Ok(path)
}

impl Config {
    fn prepare(&self, request: WindowRequest) -> Result<ApprovedAction, String> {
        if cfg!(target_os = "linux") && std::env::var_os("DISPLAY").is_none() {
            return Err("Native app control needs an X11 or XWayland desktop session.".into());
        }
        // This process can list window metadata only. It cannot inspect or act on a window.
        let list = self.session(
            &["list_windows"],
            json!({"desktop": {"display": true}}),
            |client| read_windows(client, json!({"on_screen_only": true})),
        )?;
        let selector = request.window.to_lowercase();
        let mut matches = list.windows.into_iter().filter(|window| {
            window.pid > 0
                && window.pid != std::process::id()
                && window.window_id > 0
                && window.on_screen
                && !window.title.trim().is_empty()
                && (window.title.to_lowercase().contains(&selector)
                    || window.app_name.to_lowercase().trim_end_matches(".exe") == selector)
        });
        let window = matches
            .next()
            .ok_or("I couldn’t find that window. Open it and use its title in your request.")?;
        if matches.next().is_some() {
            return Err("More than one window matches. Use a more specific window title.".into());
        }
        let identity = process_identity(window.pid)
            .ok_or("I couldn’t verify which application owns that window.")?;
        if matches!(request.operation, WindowOperation::PauseVlc) {
            let is_vlc = identity
                .executable
                .file_stem()
                .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("vlc"));
            if !is_vlc
                || self
                    .vlc
                    .as_ref()
                    .is_some_and(|path| path != &identity.executable)
            {
                return Err("I couldn’t verify the VLC executable for that window.".into());
            }
        }
        if is_browser(&identity.executable) {
            return Err("Use Lynn’s browser control for tabs in that browser.".into());
        }
        Ok(ApprovedAction {
            window,
            identity,
            operation: request.operation,
        })
    }

    fn execute(&self, approval: &ApprovedAction) -> Result<String, String> {
        self.execute_with_cancel(approval, None)
    }

    fn execute_with_cancel(
        &self,
        approval: &ApprovedAction,
        cancellation: Option<Arc<AtomicBool>>,
    ) -> Result<String, String> {
        let window = &approval.window;
        if process_identity(window.pid).as_ref() != Some(&approval.identity) {
            return Err(
                "That application changed. Ask again to approve its current window.".into(),
            );
        }
        let tools = match &approval.operation {
            WindowOperation::Inspect => &TOOLS[..2],
            WindowOperation::Click(_) | WindowOperation::PauseVlc => &TOOLS[..],
        };
        self.session(tools, window.permission_scope(), |client| {
            client.set_cancellation(cancellation);
            let live = read_windows(client, json!({"pid": window.pid, "on_screen_only": true}))?;
            if !live.windows.iter().any(|candidate| {
                candidate.pid == window.pid
                    && candidate.window_id == window.window_id
                    && candidate.title == window.title
                    && candidate.on_screen
            }) {
                return Err("That window changed or closed. Ask again to approve a window.".into());
            }
            perform_window_action(approval, |name, args| call(client, name, args))
        })
    }

    fn session<T>(
        &self,
        tools: &[&str],
        resources: Value,
        run: impl FnOnce(&mut Client) -> Result<T, String>,
    ) -> Result<T, String> {
        let manifest = tempfile::NamedTempFile::new()
            .map_err(|_| "I couldn’t prepare the native app permissions.")?;
        serde_json::to_writer(
            manifest.as_file(),
            &json!({
                "version": 3, "expires_after": "5m", "idle_timeout": "1m",
                "allow": {"tools": tools}, "resources": resources
            }),
        )
        .map_err(|_| "I couldn’t write the native app permissions.")?;

        let mut command = Command::new(&self.executable);
        command
            .arg("mcp")
            .env("CUA_DRIVER_PERMISSION_MODE", "bounded")
            .env("CUA_DRIVER_CAPABILITY_MANIFEST_FILE", manifest.path())
            .env("CUA_DRIVER_CAPABILITY_MANIFEST_APPROVED", "1")
            .env("CUA_DRIVER_RS_TELEMETRY_ENABLED", "0")
            .env_remove("CUA_DRIVER_DANGEROUSLY_BYPASS_APPROVALS");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        let mut client = Client::start(
            &mut command,
            "Cua Driver",
            "lynn-native-app",
            Some(("cua-driver", DRIVER_VERSION)),
        )?;
        let listed = client.request("tools/list", json!({}))?;
        if !listed["tools"].as_array().is_some_and(|offered| {
            tools
                .iter()
                .all(|name| offered.iter().any(|tool| tool["name"] == *name))
        }) {
            return Err("Cua Driver is missing a required native app tool.".into());
        }
        run(&mut client)
    }
}

fn call(client: &mut Client, name: &str, args: Value) -> Result<Value, String> {
    let response = client.request("tools/call", json!({"name": name, "arguments": args}))?;
    if response["isError"] == true {
        return Err("Cua Driver couldn’t complete the request. Check that the window is open and accessible.".into());
    }
    response
        .get("structuredContent")
        .cloned()
        .ok_or_else(|| "Cua Driver returned an unreadable response.".into())
}

fn read_windows(client: &mut Client, args: Value) -> Result<WindowList, String> {
    serde_json::from_value(call(client, "list_windows", args)?)
        .map_err(|_| "Cua Driver couldn’t read the window list.".into())
}

#[derive(Deserialize)]
struct WindowList {
    windows: Vec<Window>,
}

#[derive(Clone, Deserialize)]
struct Window {
    pid: u32,
    window_id: u64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    app_name: String,
    #[serde(default, rename = "is_on_screen")]
    on_screen: bool,
}

impl Window {
    fn permission_scope(&self) -> Value {
        json!({
            "desktop": {
                "display": false,
                "applications": [self.pid],
                "windows": [{"pid": self.pid, "window_id": self.window_id}]
            }
        })
    }
}

#[derive(Deserialize)]
struct Snapshot {
    pid: u32,
    window_id: u64,
    window_title: String,
    elements: Vec<Element>,
    ui_tree_revision: u64,
    #[serde(default)]
    degraded: bool,
    #[serde(default)]
    truncated: bool,
}

#[derive(Deserialize)]
struct Element {
    role: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    actions: Vec<String>,
    #[serde(default)]
    element_token: String,
}

impl Element {
    fn clickable(&self) -> bool {
        self.enabled
            && !self.element_token.is_empty()
            && self.actions.iter().any(|action| {
                matches!(
                    action.to_ascii_lowercase().as_str(),
                    "press" | "invoke" | "click" | "toggle"
                )
            })
    }
}

fn perform_window_action(
    approval: &ApprovedAction,
    mut call: impl FnMut(&str, Value) -> Result<Value, String>,
) -> Result<String, String> {
    let window = &approval.window;
    if matches!(&approval.operation, WindowOperation::PauseVlc) {
        return pause_player(window, call);
    }
    let mut args = json!({"pid": window.pid, "window_id": window.window_id,
                          "tree_format": "elements", "include_screenshot": false,
                          "max_elements": 250, "timeout_ms": 3000});
    if let WindowOperation::Click(label) = &approval.operation {
        args["query"] = json!(label);
    }
    let state: Snapshot = serde_json::from_value(call("get_window_state", args)?)
        .map_err(|_| "Cua Driver couldn’t read this window’s controls.")?;
    if state.pid != window.pid
        || state.window_id != window.window_id
        || state.window_title != window.title
    {
        return Err("That window changed. Ask again to approve its current state.".into());
    }
    if state.degraded {
        return Err("This window didn’t expose its accessibility controls.".into());
    }
    match &approval.operation {
        WindowOperation::PauseVlc => unreachable!(),
        WindowOperation::Inspect => {
            let labels: std::collections::BTreeSet<_> = state
                .elements
                .iter()
                .filter(|element| element.clickable())
                .map(|element| {
                    crate::entertainment::clean_label(
                        element.label.lines().next().unwrap_or_default(),
                    )
                })
                .filter(|label| !label.is_empty())
                .take(25)
                .collect();
            if labels.is_empty() {
                return Ok("I couldn’t find any clickable controls in this window.".into());
            }
            Ok(format!(
                "Clickable controls I found:\n{}",
                labels
                    .into_iter()
                    .map(|label| format!("• {label}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            ))
        }
        WindowOperation::Click(label) => {
            if state.truncated {
                return Err(
                    "The window returned an incomplete list. I couldn’t verify a unique control."
                        .into(),
                );
            }
            let label_lower = label.to_lowercase();
            let mut controls = state.elements.iter().filter(|element| {
                element.clickable()
                    && element
                        .label
                        .lines()
                        .next()
                        .is_some_and(|value| value.trim().to_lowercase() == label_lower)
            });
            let control = controls
                .next()
                .ok_or("I couldn’t find an enabled control with that exact label.")?;
            if controls.next().is_some() {
                return Err("More than one control has that label in this window.".into());
            }
            let action = call(
                "click",
                json!({"pid": window.pid, "window_id": window.window_id,
                "element_token": control.element_token, "ui_tree_revision": state.ui_tree_revision,
                "delivery_mode": "background"}),
            )?;
            match action["effect"].as_str() {
                Some("confirmed") => Ok(format!("I activated “{label}”.")),
                Some("unverifiable" | "suspected_noop") => Ok(format!(
                    "I sent the click to “{label}” but couldn’t verify its effect."
                )),
                _ => Err("Cua Driver didn’t confirm delivery to that control.".into()),
            }
        }
    }
}

impl Snapshot {
    fn playback_button(&self) -> Option<(bool, &Element)> {
        let mut matches = self.elements.iter().filter_map(|element| {
            let is_button = ["button", "push button", "push_button"]
                .iter()
                .any(|role| element.role.eq_ignore_ascii_case(role));
            if !is_button || !element.enabled || element.element_token.is_empty() {
                return None;
            }
            let label = element.label.lines().next()?.trim().to_ascii_lowercase();
            match label.as_str() {
                "pause" | "pause the playback" => Some((true, element)),
                "play" => Some((false, element)),
                _ => None,
            }
        });
        let button = matches.next()?;
        matches.next().is_none().then_some(button)
    }
}

#[cfg(test)]
fn pause_vlc(
    pids: &[u32],
    mut call: impl FnMut(&str, Value) -> Result<Value, String>,
) -> Result<String, String> {
    let mut window = None;
    for &pid in pids {
        let list: WindowList = serde_json::from_value(call("list_windows", json!({"pid": pid}))?)
            .map_err(|_| "Cua Driver couldn’t read the VLC window list.")?;
        for candidate in list.windows {
            if candidate.pid != pid || candidate.window_id == 0 {
                return Err("Cua Driver returned an unexpected VLC window.".into());
            }
            if window.replace(candidate).is_some() {
                return Err("I found more than one VLC window. Leave the player you want to pause open and try again.".into());
            }
        }
    }
    let window =
        window.ok_or("I couldn’t find an open VLC window. Open VLC and start a video first.")?;
    pause_player(&window, call)
}

fn pause_player(
    window: &Window,
    mut call: impl FnMut(&str, Value) -> Result<Value, String>,
) -> Result<String, String> {
    let read = |call: &mut dyn FnMut(&str, Value) -> Result<Value, String>| {
        let snapshot: Snapshot = serde_json::from_value(call(
            "get_window_state",
            json!({"pid": window.pid, "window_id": window.window_id,
                   "tree_format": "elements", "include_screenshot": false, "query": "pause|play",
                   "max_elements": 100, "timeout_ms": 3000}),
        )?)
        .map_err(|_| "Cua Driver couldn’t read VLC’s playback controls.")?;
        if snapshot.pid != window.pid
            || snapshot.window_id != window.window_id
            || (!window.title.is_empty() && snapshot.window_title != window.title)
        {
            return Err("The VLC window changed before I could verify it.".into());
        }
        if snapshot.degraded || snapshot.truncated {
            return Err("I couldn’t read VLC’s complete playback controls in this window.".into());
        }
        Ok::<_, String>(snapshot)
    };
    let before = read(&mut call)?;
    let (playing, button) = before
        .playback_button()
        .ok_or("I couldn’t identify a single playback button in VLC.")?;
    if !playing {
        return Ok("VLC is already paused or stopped.".into());
    }
    if !button.actions.iter().any(|action| {
        matches!(
            action.to_ascii_lowercase().as_str(),
            "press" | "invoke" | "click"
        )
    }) {
        return Err("VLC’s Pause button does not expose an accessibility action.".into());
    }
    let action = call(
        "click",
        json!({"pid": window.pid, "window_id": window.window_id,
               "element_token": button.element_token, "ui_tree_revision": before.ui_tree_revision,
               "delivery_mode": "background"}),
    )?;
    if !matches!(
        action["effect"].as_str(),
        Some("confirmed" | "unverifiable" | "suspected_noop")
    ) {
        return Err("Cua Driver did not deliver the Pause action to VLC.".into());
    }
    for _ in 0..3 {
        std::thread::sleep(Duration::from_millis(150));
        let after = read(&mut call)?;
        if after.window_title == before.window_title
            && after.playback_button().is_some_and(|(playing, _)| !playing)
        {
            return Ok("I paused VLC.".into());
        }
    }
    Err("I couldn’t verify that VLC paused.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires Cua Driver and the two windows from scripts/native-window-smoke.py"]
    fn real_driver_inspects_and_clicks_an_approved_window() {
        let driver = PathBuf::from(std::env::var_os("LYNN_TEST_CUA_DRIVER").unwrap());
        let native = NativeAppDriver::enabled(&driver, None).unwrap();
        let inspection = native
            .prepare("Inspect controls in Lynn test fixture")
            .unwrap()
            .unwrap();
        let result = native.execute(&inspection);
        assert!(result.contains("• Apply"), "{result}");
        let approval = native
            .prepare("Click Apply in Lynn test fixture")
            .unwrap()
            .unwrap();
        let sibling = native
            .prepare("Inspect controls in Lynn sibling fixture")
            .unwrap()
            .unwrap();
        assert_eq!(sibling.window.pid, approval.window.pid);
        assert_ne!(sibling.window.window_id, approval.window.window_id);
        // Bypass Lynn's target check here to exercise Cua Driver's own permission boundary.
        let refusal = native
            .with_config(|config| {
                config.session(
                    &["get_window_state"],
                    approval.window.permission_scope(),
                    |client| {
                        client.request(
                            "tools/call",
                            json!({"name": "get_window_state", "arguments": {
                                "pid": sibling.window.pid, "window_id": sibling.window.window_id,
                                "include_screenshot": false, "tree_format": "elements"
                            }}),
                        )
                    },
                )
            })
            .unwrap();
        assert_eq!(refusal["isError"], true);
        assert_eq!(
            refusal["structuredContent"]["refusal"]["code"],
            "bounded_resource_outside_manifest"
        );
        assert_eq!(approval.label(), "Click “Apply” in “Lynn test fixture”");
        let effect = std::env::var_os("LYNN_TEST_NATIVE_EFFECT").map(PathBuf::from);
        if let Some(path) = &effect {
            assert!(!path.exists(), "Preparing the request must not click");
        }
        let result = native.execute(&approval);
        assert!(
            result.contains("activated") || result.contains("sent the click"),
            "{result}"
        );
        if let Some(path) = effect {
            assert_eq!(std::fs::read_to_string(path).unwrap(), "applied");
        }
        native.disconnect();
        assert!(native.execute(&approval).contains("disconnected"));
    }

    fn snapshot(label: &str) -> Value {
        json!({"pid": 17, "window_id": 42, "window_title": "Clip - VLC media player",
        "ui_tree_revision": 9, "elements": [
            {"role": "push button", "enabled": true, "label": label,
             "actions": ["Press"], "element_token": "s00000001:3"}
        ]})
    }

    #[test]
    fn generic_click_refuses_a_different_window_or_ambiguous_control() {
        let request = WindowRequest::parse("Could you click “Apply” in “Clip”?").unwrap();
        assert_eq!(request.window, "Clip");
        let approval = ApprovedAction {
            window: serde_json::from_value(json!({"pid": 17, "window_id": 42,
                "title": "Clip - VLC media player"}))
            .unwrap(),
            identity: ProcessIdentity {
                executable: PathBuf::from("fixture"),
                started: 1,
            },
            operation: request.operation,
        };
        let mut wrong_window = snapshot("Apply");
        wrong_window["window_id"] = json!(43);
        let mut ambiguous = snapshot("Apply");
        let duplicate = ambiguous["elements"][0].clone();
        ambiguous["elements"]
            .as_array_mut()
            .unwrap()
            .push(duplicate);

        for response in [wrong_window, ambiguous] {
            let result = perform_window_action(&approval, |tool, args| {
                assert_eq!(tool, "get_window_state");
                assert_eq!(args["window_id"], 42);
                assert_eq!(args["include_screenshot"], false);
                Ok(response.clone())
            });
            assert!(result.is_err());
        }
    }

    #[test]
    fn pauses_once_and_checks_the_same_window_for_play() {
        let mut calls = Vec::new();
        let result = pause_vlc(&[17], |tool, args| {
            calls.push(tool.to_owned());
            Ok(match tool {
                "list_windows" => {
                    assert_eq!(args, json!({"pid": 17}));
                    json!({"windows": [{"pid": 17, "window_id": 42}]})
                }
                "get_window_state" => {
                    assert_eq!(args["window_id"], 42);
                    assert_eq!(args["include_screenshot"], false);
                    if calls.contains(&"click".to_owned()) {
                        snapshot("Play\nIf the playlist is empty, open a medium")
                    } else {
                        snapshot("Pause the playback")
                    }
                }
                "click" => {
                    assert_eq!(args["element_token"], "s00000001:3");
                    assert_eq!(args["ui_tree_revision"], 9);
                    assert_eq!(args["delivery_mode"], "background");
                    assert_eq!(args["pid"], 17);
                    assert_eq!(args["window_id"], 42);
                    json!({"effect": "unverifiable"})
                }
                _ => panic!("Unexpected tool {tool}"),
            })
        });
        assert_eq!(result.as_deref(), Ok("I paused VLC."));
        assert_eq!(
            calls,
            [
                "list_windows",
                "get_window_state",
                "click",
                "get_window_state"
            ]
        );
    }

    #[test]
    fn windows_invoke_still_requires_a_fresh_playback_readback() {
        let mut clicked = false;
        let result = pause_vlc(&[17], |tool, args| match tool {
            "list_windows" => Ok(json!({"windows": [{"pid": 17, "window_id": 42,
                "app_name": "vlc.exe", "is_on_screen": true, "minimized": false}]})),
            "get_window_state" => {
                let mut state = snapshot(if clicked {
                    "Play"
                } else {
                    "Pause the playback"
                });
                state["elements"][0]["role"] = json!("Button");
                state["elements"][0]["actions"] = json!(["invoke"]);
                Ok(state)
            }
            "click" => {
                assert!(!clicked);
                assert_eq!(args["window_id"], 42);
                assert_eq!(args["delivery_mode"], "background");
                clicked = true;
                Ok(json!({"path": "ax", "effect": "unverifiable", "verified": false}))
            }
            _ => panic!("Unexpected tool {tool}"),
        });
        assert!(clicked);
        assert_eq!(result.as_deref(), Ok("I paused VLC."));
    }

    #[test]
    fn leaves_ambiguous_windows_wrong_processes_and_already_paused_players_alone() {
        for list in [
            json!({"windows": [{"pid": 17, "window_id": 42}, {"pid": 17, "window_id": 43}]}),
            json!({"windows": [{"pid": 99, "window_id": 42}]}),
        ] {
            assert!(pause_vlc(&[17], |tool, _| {
                assert_eq!(tool, "list_windows");
                Ok(list.clone())
            })
            .is_err());
        }
        let result = pause_vlc(&[17], |tool, _| match tool {
            "list_windows" => Ok(json!({"windows": [{"pid": 17, "window_id": 42}]})),
            "get_window_state" => Ok(snapshot("Play")),
            _ => panic!("An already paused player must not receive a click"),
        });
        assert_eq!(result.as_deref(), Ok("VLC is already paused or stopped."));
    }

    #[test]
    fn does_not_confirm_playback_in_a_different_window() {
        let mut clicked = false;
        let result = pause_vlc(&[17], |tool, _| match tool {
            "list_windows" => Ok(json!({"windows": [{"pid": 17, "window_id": 42}]})),
            "get_window_state" if !clicked => Ok(snapshot("Pause the playback")),
            "get_window_state" => {
                let mut other = snapshot("Play");
                other["window_id"] = json!(43);
                Ok(other)
            }
            "click" => {
                assert!(!clicked);
                clicked = true;
                Ok(json!({"effect": "unverifiable"}))
            }
            _ => panic!("Unexpected tool {tool}"),
        });
        assert!(clicked);
        assert_eq!(
            result.unwrap_err(),
            "The VLC window changed before I could verify it."
        );
    }

    #[test]
    #[ignore = "requires Cua Driver and one accessible VLC window with an actively playing test clip"]
    fn real_cua_driver_pauses_vlc() {
        let driver = PathBuf::from(std::env::var_os("LYNN_TEST_CUA_DRIVER").unwrap());
        let vlc = PathBuf::from(std::env::var_os("LYNN_TEST_VLC").unwrap());
        let native = NativeAppDriver::enabled(&driver, Some(&vlc)).unwrap();
        let approval = native.prepare("Could you pause VLC?").unwrap().unwrap();
        assert_eq!(native.execute(&approval), "I paused VLC.");
        let approval = native.prepare("Pause VLC").unwrap().unwrap();
        assert_eq!(
            native.execute(&approval),
            "VLC is already paused or stopped."
        );
        native.disconnect();
        assert_eq!(
            native.execute(&approval),
            "Native app control is disconnected. Restart Lynn to reconnect it."
        );
    }
}
