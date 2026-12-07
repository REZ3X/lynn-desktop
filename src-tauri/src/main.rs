#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ambient;
mod browser_action;
mod companion_preferences;
mod companion_ui;
mod connection;
mod conversation;
mod credential_store;
mod expression;
mod geometry;
mod media;
mod screen_capture;
mod window_sharing;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

use companion_preferences::CompanionPreferences;

static GRABBED: AtomicBool = AtomicBool::new(false);
static COMPANION_REQUESTED: AtomicBool = AtomicBool::new(false);
static COMPANION_STARTED: AtomicBool = AtomicBool::new(false);

struct VisibilityItem(MenuItem<tauri::Wry>);

fn show_window(window: &WebviewWindow) -> tauri::Result<()> {
    window.show()?;
    if window.is_minimized()? {
        window.unminimize()?;
    }
    window.set_focus()
}

fn show_controls(app: AppHandle) -> Result<(), String> {
    let controls = app
        .get_webview_window("main")
        .ok_or("Lynn controls are unavailable.")?;
    show_window(&controls).map_err(|err| err.to_string())
}

#[tauri::command]
fn show_chat(app: AppHandle, options: Option<bool>) -> Result<(), String> {
    if !COMPANION_STARTED.load(Ordering::Relaxed) {
        return show_controls(app);
    }
    let chat = app
        .get_webview_window("chat")
        .ok_or("Lynn’s chat is unavailable.")?;
    let overlay = app
        .get_webview_window("companion")
        .ok_or("Lynn’s overlay is unavailable.")?;
    show_companion(&app)?;
    if !companion_ui::anchor(&chat, &overlay) && !chat.is_visible().unwrap_or(false) {
        chat.center().map_err(|err| err.to_string())?;
    }
    show_window(&chat).map_err(|err| err.to_string())?;
    companion_ui::raise(&chat);
    let _ = app.emit_to("chat", "chat-opened", options.unwrap_or(false));
    Ok(())
}

#[tauri::command]
fn dismiss_chat(window: WebviewWindow) -> Result<(), String> {
    if window.label() != "chat" {
        return Ok(());
    }
    window.hide().map_err(|err| err.to_string())
}

#[tauri::command]
fn find_another_spot(window: WebviewWindow) -> Result<(), String> {
    if window.label() != "chat" {
        return Ok(());
    }
    window.hide().map_err(|err| err.to_string())?;
    window
        .emit_to("companion", "find-another-spot", ())
        .map_err(|err| err.to_string())
}

#[tauri::command]
fn open_preview(app: AppHandle) -> Result<(), String> {
    show_companion(&app)?;
    if let Some(controls) = app.get_webview_window("main") {
        controls.hide().map_err(|err| err.to_string())?;
    }
    Ok(())
}

fn show_companion(app: &AppHandle) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("The desktop overlay preview requires Windows.".into());
    }
    let overlay = app
        .get_webview_window("companion")
        .ok_or("Lynn's overlay is unavailable.")?;
    overlay
        .set_always_on_top(true)
        .map_err(|err| err.to_string())?;
    COMPANION_REQUESTED.store(true, Ordering::Relaxed);
    COMPANION_STARTED.store(true, Ordering::Relaxed);
    if let Some(item) = app.try_state::<VisibilityItem>() {
        let _ = item.0.set_text("Hide Lynn");
    }
    Ok(())
}

#[tauri::command]
fn overlay_preferences(
    window: WebviewWindow,
    preferences: State<'_, Mutex<CompanionPreferences>>,
) -> Result<CompanionPreferences, String> {
    if window.label() != "companion" {
        return Err("Open the companion to read its movement preferences.".into());
    }
    preferences
        .lock()
        .map(|prefs| *prefs)
        .map_err(|_| "Lynn’s preferences are unavailable.".into())
}

#[tauri::command]
fn desktop_geometry(
    app: AppHandle,
    under_cursor: Option<bool>,
    companion_center: Option<geometry::ScreenPoint>,
    scan_for_landing: Option<bool>,
) -> Option<geometry::DesktopGeometry> {
    let mut result = geometry::desktop(under_cursor.unwrap_or(false), companion_center)?;
    if scan_for_landing.unwrap_or(false) {
        let area = if under_cursor.unwrap_or(false) {
            result.work_area
        } else {
            result.companion_area
        };
        result.landing_windows = Some(geometry::landing_windows(area));
    }
    result.chat_open = app
        .get_webview_window("chat")
        .is_some_and(|chat| chat.is_visible().unwrap_or(false));
    Some(result)
}

#[tauri::command]
fn companion_grip(window: WebviewWindow, grabbed: bool) -> Result<(), String> {
    if window.label() != "companion" {
        return Err("Only the companion can be grabbed.".into());
    }
    GRABBED.store(grabbed, Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
fn make_desktop_comment(
    window: WebviewWindow,
    preferences: State<'_, Mutex<CompanionPreferences>>,
    ledge: Option<geometry::Rect>,
    variant: u8,
) {
    if window.label() != "companion"
        || !window.is_visible().unwrap_or(false)
        || !preferences
            .lock()
            .is_ok_and(|preferences| !preferences.quiet)
        || window
            .get_webview_window("chat")
            .is_some_and(|chat| chat.is_visible().unwrap_or(false))
    {
        return;
    }
    if !window_sharing::offer_if_sharing(window.app_handle()) {
        companion_ui::offer_reply(window.app_handle(), geometry::app_comment(ledge, variant));
    }
}

fn watch_pointer(overlay: WebviewWindow, chat: WebviewWindow, reply: WebviewWindow) {
    std::thread::spawn(move || {
        let mut previous = None;
        let mut fullscreen = false;
        let mut next_fullscreen_check = Instant::now();
        let mut previous_foreground = 0;
        let mut previous_overflow = None;
        let mut next_share_check = Instant::now();
        let mut delay = Duration::from_millis(32);
        loop {
            std::thread::sleep(delay);
            let requested = COMPANION_REQUESTED.load(Ordering::Relaxed);
            let now = Instant::now();
            if now >= next_share_check {
                window_sharing::check_window(overlay.app_handle());
                next_share_check = now + Duration::from_secs(1);
            }
            let mut refresh_layer = false;
            if requested && now >= next_fullscreen_check {
                let desktop = geometry::desktop(false, None);
                fullscreen = desktop.as_ref().is_some_and(|desktop| desktop.fullscreen);
                let foreground = geometry::foreground_key();
                let overflow = desktop.and_then(|desktop| desktop.overflow);
                // Explorer's transient flyout owns this layer while its controls
                // are open. Restore Lynn's normal order as soon as it closes.
                refresh_layer = overflow.is_none()
                    && (previous_foreground != foreground || previous_overflow.is_some());
                previous_foreground = foreground;
                previous_overflow = overflow;
                next_fullscreen_check = now + Duration::from_millis(125);
            }
            let visible = overlay.is_visible().unwrap_or(false);
            if !requested || fullscreen {
                if visible {
                    let _ = overlay.hide();
                }
                companion_ui::watch_panels(&overlay, &chat, &reply, false, false);
                GRABBED.store(false, Ordering::Relaxed);
                delay = Duration::from_millis(220);
                continue;
            }
            delay = Duration::from_millis(32);
            if !visible {
                let _ = overlay.show();
            }
            if refresh_layer || (!visible && previous_overflow.is_none()) {
                companion_ui::raise(&overlay);
            }
            companion_ui::watch_panels(&overlay, &chat, &reply, true, refresh_layer || !visible);
            if let (Ok(cursor), Ok(origin), Ok(size)) = (
                overlay.cursor_position(),
                overlay.inner_position(),
                overlay.inner_size(),
            ) {
                let x = (cursor.x - f64::from(origin.x)) / f64::from(size.width.max(1));
                let y = (cursor.y - f64::from(origin.y)) / f64::from(size.height.max(1));
                // Approximate the model silhouette for the desktop prototype.
                let hit = GRABBED.load(Ordering::Relaxed)
                    || ((x - 0.5) / 0.26).powi(2) + ((y - 0.55) / 0.48).powi(2) <= 1.0;
                if previous != Some(hit) && overlay.set_ignore_cursor_events(!hit).is_ok() {
                    previous = Some(hit);
                }
            }
        }
    });
}

fn main() {
    let builder = tauri::Builder::default();
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        let _ = show_chat(app.clone(), None);
    }));

    builder
        .manage(Mutex::new(CompanionPreferences::default()))
        .manage(companion_ui::Reply::default())
        .manage(window_sharing::WindowSharing::default())
        .invoke_handler(tauri::generate_handler![
            show_chat,
            dismiss_chat,
            find_another_spot,
            companion_ui::reply_text,
            make_desktop_comment,
            window_sharing::window_sharing_status,
            window_sharing::shareable_windows,
            window_sharing::start_window_sharing,
            window_sharing::stop_window_sharing,
            open_preview,
            desktop_geometry,
            companion_grip,
            overlay_preferences,
            connection::preview_status,
            connection::preview_connect,
            connection::chat_history,
            connection::chat_memory,
            connection::chat_reply,
            connection::chat_clear,
            connection::preview_disconnect
        ])
        .setup(|app| {
            let data = app.path().app_local_data_dir().ok();
            if let Some(path) = &data {
                let _ = std::fs::create_dir_all(path);
            }
            let settings_path = data
                .as_ref()
                .map(|path| path.join("companion-settings.sqlite3"));
            let preferences = settings_path
                .as_deref()
                .and_then(|path| CompanionPreferences::load(path).ok())
                .unwrap_or_default();
            if let Ok(mut state) = app.state::<Mutex<CompanionPreferences>>().lock() {
                *state = preferences;
            }
            let controls = MenuItem::with_id(app, "controls", "Chat", true, None::<&str>)?;
            let pause = CheckMenuItem::with_id(
                app,
                "pause",
                "Pause roaming",
                true,
                preferences.paused,
                None::<&str>,
            )?;
            let quiet = CheckMenuItem::with_id(
                app,
                "quiet",
                "Quiet mode",
                true,
                preferences.quiet,
                None::<&str>,
            )?;
            let visibility = MenuItem::with_id(app, "visibility", "Show Lynn", true, None::<&str>)?;
            let stop_sharing = MenuItem::with_id(
                app,
                "stop-sharing",
                "Stop window sharing",
                false,
                None::<&str>,
            )?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[&controls, &pause, &quiet, &stop_sharing, &visibility, &quit],
            )?;
            app.manage(VisibilityItem(visibility.clone()));
            app.manage(window_sharing::SharingMenu(stop_sharing));
            let overlay = app
                .get_webview_window("companion")
                .expect("companion window is configured");
            overlay.set_ignore_cursor_events(true)?;
            let chat = app
                .get_webview_window("chat")
                .expect("chat window is configured");
            let reply = app
                .get_webview_window("reply")
                .expect("reply window is configured");
            if let (Some(desktop), Ok(size)) =
                (geometry::desktop(false, None), overlay.outer_size())
            {
                let area = desktop.work_area;
                let x =
                    area.left + ((area.width() - size.width as i32).max(0) as f64 * 0.71) as i32;
                let y = (area.bottom - size.height as i32).max(area.top);
                let _ = overlay.set_position(tauri::PhysicalPosition::new(x, y));
            }
            watch_pointer(overlay, chat, reply);
            let mut tray = TrayIconBuilder::new()
                .tooltip("Lynn")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id().as_ref() {
                    "controls" => {
                        let _ = show_chat(app.clone(), None);
                    }
                    "pause" | "quiet" => {
                        if let (Ok(paused), Ok(quiet)) = (pause.is_checked(), quiet.is_checked()) {
                            let preferences = CompanionPreferences { paused, quiet };
                            if let Ok(mut state) = app.state::<Mutex<CompanionPreferences>>().lock()
                            {
                                *state = preferences;
                            }
                            if let Some(path) = settings_path.as_deref() {
                                let _ = preferences.save(path);
                            }
                            let _ = app.emit_to("companion", "companion-preferences", preferences);
                        }
                    }
                    "visibility" => {
                        if COMPANION_REQUESTED.load(Ordering::Relaxed) {
                            COMPANION_REQUESTED.store(false, Ordering::Relaxed);
                            let _ = visibility.set_text("Show Lynn");
                        } else {
                            let _ = show_companion(app);
                        }
                    }
                    "stop-sharing" => window_sharing::stop(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if matches!(
                        event,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        }
                    ) {
                        let _ = show_chat(tray.app_handle().clone(), None);
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            let handle = app.handle();
            let should_show_companion =
                cfg!(windows) && data.as_deref().is_some_and(connection::has_local_session);
            if !should_show_companion || open_preview(handle.clone()).is_err() {
                let _ = show_controls(handle.clone());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if window.label() == "companion" {
                    COMPANION_REQUESTED.store(false, Ordering::Relaxed);
                    if let Some(item) = window.try_state::<VisibilityItem>() {
                        let _ = item.0.set_text("Show Lynn");
                    }
                }
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("could not start Lynn");
}
