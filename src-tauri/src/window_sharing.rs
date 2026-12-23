use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{menu::MenuItem, AppHandle, Emitter, Manager, WebviewWindow};

use crate::{companion_preferences::CompanionPreferences, connection, screen_capture};
use screen_capture::CaptureKind;
use screen_capture::CaptureSource;

#[derive(Clone)]
struct Session {
    target: CaptureSource,
    account: String,
    id: u64,
}

#[derive(Clone, Default, Serialize)]
pub struct Status {
    pub title: Option<String>,
    pub notice: Option<String>,
    pub kind: Option<CaptureKind>,
}

#[derive(Default)]
struct Inner {
    session: Option<Session>,
    status: Status,
    generation: u64,
    busy: bool,
    last_attempt: Option<Instant>,
}

#[derive(Default)]
pub struct WindowSharing(Mutex<Inner>);
pub struct SharingMenu(pub MenuItem<tauri::Wry>);

fn state(app: &AppHandle) -> tauri::State<'_, WindowSharing> {
    app.state::<WindowSharing>()
}

fn status(app: &AppHandle) -> Status {
    state(app)
        .0
        .lock()
        .map(|state| state.status.clone())
        .unwrap_or_default()
}

fn publish(app: &AppHandle, status: Status) {
    if let Some(menu) = app.try_state::<SharingMenu>() {
        let _ = menu.0.set_enabled(status.title.is_some());
    }
    let _ = app.emit_to("chat", "window-sharing", &status);
    let _ = app.emit_to("companion", "window-sharing", status);
}

#[tauri::command]
pub fn window_sharing_status(window: WebviewWindow) -> Status {
    if !matches!(window.label(), "chat" | "companion") {
        return Status::default();
    }
    status(window.app_handle())
}

#[tauri::command]
pub fn shareable_windows(window: WebviewWindow) -> Result<Vec<CaptureSource>, String> {
    if window.label() != "chat" || !connection::chat_enabled() {
        return Err("Open Lynn’s connected chat to select a display or window.".into());
    }
    screen_capture::choices()
}

#[tauri::command]
pub async fn start_window_sharing(
    window: WebviewWindow,
    source_id: String,
) -> Result<Status, String> {
    if window.label() != "chat" || !connection::chat_enabled() {
        return Err("Open Lynn’s connected chat to select a display or window.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let app = window.app_handle();
        let account = connection::sharing_account(app)?;
        let target = screen_capture::choices()?
            .into_iter()
            .find(|item| item.id == source_id)
            .ok_or(
                "That sharing source is no longer available. Refresh the list and select it again.",
            )?;
        let shared = state(app);
        let mut inner = shared
            .0
            .lock()
            .map_err(|_| "Window sharing is unavailable.")?;
        inner.generation = inner.generation.wrapping_add(1);
        inner.status = Status {
            title: Some(target.title.clone()),
            notice: None,
            kind: Some(target.kind),
        };
        inner.session = Some(Session {
            target,
            account,
            id: inner.generation,
        });
        inner.last_attempt = None;
        let new_status = inner.status.clone();
        drop(inner);
        publish(app, new_status.clone());
        Ok(new_status)
    })
    .await
    .map_err(|_| "Could not start window sharing.")?
}

#[tauri::command]
pub fn stop_window_sharing(window: WebviewWindow) -> Result<Status, String> {
    if window.label() != "chat" {
        return Err("Open Lynn’s chat to manage sharing.".into());
    }
    stop(window.app_handle());
    Ok(status(window.app_handle()))
}

pub fn stop(app: &AppHandle) {
    let shared_state = state(app);
    let Ok(mut shared) = shared_state.0.lock() else {
        return;
    };
    if shared.session.take().is_some() {
        shared.status = Status::default();
        drop(shared);
        publish(app, status(app));
    }
}

pub fn check_window(app: &AppHandle) {
    let shared = state(app);
    let Ok(mut inner) = shared.0.lock() else {
        return;
    };
    if inner
        .session
        .as_ref()
        .is_some_and(|session| !screen_capture::exists(&session.target))
    {
        inner.session = None;
        inner.status = Status {
            title: None,
            notice: Some("The shared display or window is no longer available.".into()),
            kind: None,
        };
        drop(inner);
        publish(app, status(app));
    }
}

fn can_send(app: &AppHandle, session: &Session, manual: bool) -> bool {
    let current = state(app).0.lock().is_ok_and(|state| {
        state
            .session
            .as_ref()
            .is_some_and(|active| active.id == session.id)
    });
    current
        && connection::chat_enabled()
        && screen_capture::ready(&session.target, manual)
        && app
            .state::<Mutex<CompanionPreferences>>()
            .lock()
            .is_ok_and(|prefs| !prefs.quiet)
        && app
            .get_webview_window("companion")
            .is_some_and(|window| window.is_visible().unwrap_or(false))
        && (manual
            || app
                .get_webview_window("chat")
                .is_some_and(|window| !window.is_visible().unwrap_or(true)))
}

pub struct SharedFrame {
    pub png: Vec<u8>,
    session: Session,
}

impl SharedFrame {
    pub fn source_kind(&self) -> &'static str {
        match self.session.target.kind {
            screen_capture::CaptureKind::Window => "selected window (not other apps)",
            screen_capture::CaptureKind::Display => {
                "selected display (including apps visible there)"
            }
        }
    }

    pub fn can_send(&self, app: &AppHandle) -> bool {
        can_send(app, &self.session, true)
    }
}

pub fn active_for_account(app: &AppHandle, account: &str) -> bool {
    state(app).0.lock().is_ok_and(|inner| {
        inner
            .session
            .as_ref()
            .is_some_and(|session| session.account == account)
    })
}

#[cfg(windows)]
fn panel_handles(app: &AppHandle) -> [usize; 6] {
    ["companion", "chat", "reply", "main", "report", "update"].map(|label| {
        app.get_webview_window(label)
            .and_then(|window| window.hwnd().ok())
            .map_or(0, |hwnd| hwnd.0 as usize)
    })
}

#[cfg(not(windows))]
fn panel_handles(_: &AppHandle) -> [usize; 6] {
    [0; 6]
}

pub(crate) fn task_source(app: &AppHandle, account: &str) -> Option<(u64, String)> {
    let session = state(app).0.lock().ok()?.session.clone()?;
    (session.account == account && can_send(app, &session, true))
        .then_some((session.id, session.target.title))
}

pub(crate) fn capture_for_task(
    app: &AppHandle,
    account: &str,
    source: u64,
) -> Result<SharedFrame, String> {
    if task_source(app, account).is_none_or(|(id, _)| id != source) {
        return Err("The shared source changed. Approve the current source again.".into());
    }
    let frame = capture_for_chat(app, account)?;
    if frame.session.id != source || !frame.can_send(app) {
        return Err("The shared source changed before capture.".into());
    }
    Ok(frame)
}

pub fn capture_for_chat(app: &AppHandle, account: &str) -> Result<SharedFrame, String> {
    let session = state(app)
        .0
        .lock()
        .ok()
        .and_then(|inner| inner.session.clone())
        .filter(|session| session.account == account)
        .ok_or("Choose a display or window under Screen sharing first.")?;
    if !can_send(app, &session, true) {
        return Err(match session.target.kind {
            CaptureKind::Window => "The selected window is unavailable or sharing is paused. Restore the window, turn off Quiet mode, or choose the display to follow changes between apps.",
            CaptureKind::Display => "The selected display is unavailable or sharing is paused. Turn off Quiet mode or select the display again.",
        }.into());
    }
    let png = screen_capture::snapshot(&session.target, true, panel_handles(app))?;
    let frame = SharedFrame { png, session };
    if !frame.can_send(app) {
        return Err("Screen sharing ended.".into());
    }
    Ok(frame)
}

// Returns true when a sharing session owns this interval, even if its window
// is currently in the background. In that case no window image is collected.
pub fn offer_if_sharing(app: &AppHandle) -> bool {
    let shared = state(app);
    let Ok(mut inner) = shared.0.lock() else {
        return true;
    };
    let Some(session) = inner.session.clone() else {
        return false;
    };
    if inner.busy
        || !screen_capture::ready(&session.target, false)
        || inner
            .last_attempt
            .is_some_and(|when| when.elapsed() < Duration::from_secs(45))
    {
        return true;
    }
    inner.busy = true;
    inner.last_attempt = Some(Instant::now());
    drop(inner);

    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let allowed = || can_send(&app, &session, false);
        let outcome = if allowed() {
            screen_capture::snapshot(&session.target, false, panel_handles(&app)).and_then(
                |image| connection::comment_on_shared_view(&app, &session.account, &image, allowed),
            )
        } else {
            Ok(None)
        };
        let permitted = allowed();
        let shared = state(&app);
        let Ok(mut inner) = shared.0.lock() else {
            return;
        };
        inner.busy = false;
        if !permitted
            || !inner
                .session
                .as_ref()
                .is_some_and(|active| active.id == session.id)
        {
            return;
        }
        let speech = match outcome {
            Ok(comment) => {
                inner.status.notice = None;
                comment
            }
            Err(error) => {
                inner.status.notice = Some(error);
                None
            }
        };
        drop(inner);
        if let Some(text) = speech.filter(|_| allowed()) {
            connection::offer_proactive_chat(&app, &text, Some(&session.account));
        }
        publish(&app, status(&app));
    });
    true
}
