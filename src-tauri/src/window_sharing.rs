use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{menu::MenuItem, AppHandle, Emitter, Manager, WebviewWindow};

use crate::{
    companion_preferences::CompanionPreferences, companion_ui, connection, screen_capture,
};
use screen_capture::WindowChoice;

#[derive(Clone)]
struct Session {
    target: WindowChoice,
    account: String,
    id: u64,
}

#[derive(Clone, Default, Serialize)]
pub struct Status {
    pub title: Option<String>,
    pub notice: Option<String>,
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
pub fn shareable_windows(window: WebviewWindow) -> Result<Vec<WindowChoice>, String> {
    if window.label() != "chat" {
        return Err("Open Lynn’s chat to select a window.".into());
    }
    screen_capture::choices()
}

#[tauri::command]
pub async fn start_window_sharing(
    window: WebviewWindow,
    window_id: String,
) -> Result<Status, String> {
    if window.label() != "chat" {
        return Err("Open Lynn’s chat to select a window.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let app = window.app_handle();
        let account = connection::sharing_account(app)?;
        let target = screen_capture::choices()?
            .into_iter()
            .find(|item| item.id == window_id)
            .ok_or("That window is no longer available. Refresh the list and select it again.")?;
        let shared = state(app);
        let mut inner = shared
            .0
            .lock()
            .map_err(|_| "Window sharing is unavailable.")?;
        inner.generation = inner.generation.wrapping_add(1);
        inner.status = Status {
            title: Some(target.title.clone()),
            notice: None,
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
            notice: Some("The shared window closed.".into()),
        };
        drop(inner);
        publish(app, status(app));
    }
}

fn can_send(app: &AppHandle, session: &Session) -> bool {
    let current = state(app).0.lock().is_ok_and(|state| {
        state
            .session
            .as_ref()
            .is_some_and(|active| active.id == session.id)
    });
    current
        && screen_capture::foreground(&session.target)
        && app
            .state::<Mutex<CompanionPreferences>>()
            .lock()
            .is_ok_and(|prefs| !prefs.quiet)
        && app
            .get_webview_window("companion")
            .is_some_and(|window| window.is_visible().unwrap_or(false))
        && app
            .get_webview_window("chat")
            .is_some_and(|window| !window.is_visible().unwrap_or(true))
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
        || !screen_capture::foreground(&session.target)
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
        let allowed = || can_send(&app, &session);
        let outcome = if allowed() {
            screen_capture::snapshot(&session.target).and_then(|image| {
                connection::comment_on_window(&app, &session.account, &image, allowed)
            })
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
            companion_ui::offer_reply(&app, &text);
        }
        publish(&app, status(&app));
    });
    true
}
