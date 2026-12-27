#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent_controller;
mod agent_runtime;
mod agent_tools;
mod ambient;
mod browser_action;
mod callback_page;
mod chibi;
mod chrome_research;
mod companion_preferences;
mod companion_ui;
mod connection;
mod conversation;
mod credential_store;
mod entertainment;
mod entertainment_mcp;
mod expression;
mod gemini;
mod geometry;
mod harness;
mod mcp_browser;
mod mcp_client;
mod mcp_extension;
mod media;
mod native_app_driver;
mod native_entertainment;
mod reports;
mod response_stream;
mod screen_capture;
mod task_access;
mod task_access_commands;
mod task_files;
mod task_tools;
#[cfg(any(windows, target_os = "linux"))]
mod updates;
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

struct VisibilityItem(MenuItem<tauri::Wry>);
struct ControlsItem(MenuItem<tauri::Wry>);
struct TaskItem(MenuItem<tauri::Wry>);

pub(crate) fn update_tray_task(app: &AppHandle, active: bool) {
    if let Some(item) = app.try_state::<TaskItem>() {
        let _ = item.0.set_enabled(active);
    }
}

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
    show_window(&controls).map_err(|err| err.to_string())?;
    let _ = app.emit_to("main", "setup-opened", ());
    Ok(())
}

fn show_tray_panel(app: AppHandle) -> Result<(), String> {
    if connection::chat_enabled() {
        show_chat(app, None)
    } else {
        show_controls(app)
    }
}

pub(crate) fn update_tray_connection(app: &AppHandle, connected: bool) {
    if let Some(item) = app.try_state::<ControlsItem>() {
        let _ = item
            .0
            .set_text(if connected { "Chat" } else { "Connect AI" });
    }
}

#[tauri::command]
fn show_chat(app: AppHandle, options: Option<bool>) -> Result<(), String> {
    if !connection::chat_enabled() {
        return Ok(());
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
    if window.label() != "chat" || !connection::chat_enabled() {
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
    if !cfg!(any(windows, target_os = "linux")) {
        return Err("The desktop overlay requires Windows or Linux.".into());
    }
    let overlay = app
        .get_webview_window("companion")
        .ok_or("Lynn's overlay is unavailable.")?;
    overlay
        .set_always_on_top(true)
        .map_err(|err| err.to_string())?;
    COMPANION_REQUESTED.store(true, Ordering::Relaxed);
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
    let overlay = app.get_webview_window("companion")?;
    let mut result = platform_geometry(&overlay, under_cursor.unwrap_or(false), companion_center)?;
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

fn platform_geometry(
    overlay: &WebviewWindow,
    under_cursor: bool,
    center: Option<geometry::ScreenPoint>,
) -> Option<geometry::DesktopGeometry> {
    #[cfg(target_os = "linux")]
    {
        let by_point = |x, y| overlay.monitor_from_point(x, y).ok().flatten();
        let primary = || overlay.primary_monitor().ok().flatten();
        let current = center
            .and_then(|point| by_point(f64::from(point.x), f64::from(point.y)))
            .or_else(|| overlay.current_monitor().ok().flatten())
            .or_else(primary)?;
        let work = under_cursor
            .then(|| {
                let position = overlay.cursor_position().ok()?;
                by_point(position.x, position.y)
            })
            .flatten()
            .unwrap_or_else(|| current.clone());
        let bounds = |monitor: &tauri::Monitor| {
            let area = monitor.work_area();
            geometry::Rect {
                left: area.position.x,
                top: area.position.y,
                right: area.position.x + area.size.width as i32,
                bottom: area.position.y + area.size.height as i32,
            }
        };
        Some(geometry::monitor_desktop(bounds(&work), bounds(&current)))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = overlay;
        geometry::desktop(under_cursor, center)
    }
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
        || !connection::chat_enabled()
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
        let text = geometry::app_comment(ledge, variant);
        let app = window.app_handle().clone();
        tauri::async_runtime::spawn_blocking(move || {
            connection::offer_proactive_chat(&app, text, None)
        });
    }
}

fn watch_pointer(overlay: WebviewWindow, chat: WebviewWindow, reply: WebviewWindow) {
    std::thread::spawn(move || {
        let mut previous = None;
        let mut fullscreen_since = None;
        let mut next_fullscreen_check = Instant::now();
        let mut previous_foreground = 0;
        let mut previous_overflow = None;
        let mut capture_overlay = false;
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
                if desktop.as_ref().is_some_and(|desktop| desktop.fullscreen) {
                    fullscreen_since.get_or_insert(now);
                } else {
                    fullscreen_since = None;
                }
                let foreground = geometry::foreground_key();
                let overflow = desktop.and_then(|desktop| desktop.overflow);
                // Explorer's transient flyout owns this layer while its controls
                // are open. Restore Lynn's normal order as soon as it closes.
                refresh_layer = overflow.is_none()
                    && (previous_foreground != foreground || previous_overflow.is_some());
                let capture_now = geometry::capture_overlay_active();
                if capture_now && (!capture_overlay || previous_foreground != foreground) {
                    companion_ui::yield_to_capture(&chat, foreground);
                    companion_ui::yield_to_capture(&reply, foreground);
                }
                refresh_layer |= capture_overlay && !capture_now;
                capture_overlay = capture_now;
                previous_foreground = foreground;
                previous_overflow = overflow;
                next_fullscreen_check = now + Duration::from_millis(125);
            }
            let visible = overlay.is_visible().unwrap_or(false);
            // Short-lived compositor overlays should not flash Lynn off.
            let fullscreen = fullscreen_since
                .is_some_and(|start| now.duration_since(start) >= Duration::from_millis(450));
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
            if !capture_overlay {
                companion_ui::watch_panels(
                    &overlay,
                    &chat,
                    &reply,
                    connection::chat_enabled(),
                    refresh_layer || !visible,
                );
            }
            if let (Ok(cursor), Ok(origin), Ok(size)) = (
                overlay.cursor_position(),
                overlay.inner_position(),
                overlay.inner_size(),
            ) {
                let x = (cursor.x - f64::from(origin.x)) / f64::from(size.width.max(1));
                let y = (cursor.y - f64::from(origin.y)) / f64::from(size.height.max(1));
                // Approximate the model silhouette for the desktop prototype.
                let hit = GRABBED.load(Ordering::Relaxed)
                    || ((x - 0.5) / 0.39).powi(2) + ((y - 0.51) / 0.50).powi(2) <= 1.0;
                if previous != Some(hit) && overlay.set_ignore_cursor_events(!hit).is_ok() {
                    previous = Some(hit);
                }
            }
        }
    });
}

fn main() {
    let mut args = std::env::args_os().skip(1).peekable();
    let mut first = args.next();
    if first
        .as_deref()
        .is_some_and(|arg| arg == "--entertainment-mcp")
    {
        let research = match args.next() {
            None => Ok(None),
            Some(flag) if flag == "--chrome-research-port" => args
                .next()
                .and_then(|port| port.to_str().and_then(|port| port.parse::<u16>().ok()))
                .filter(|_| args.next().is_none())
                .ok_or("Supply the local Chrome research port.".to_owned())
                .and_then(chrome_research::ChromeResearch::new)
                .map(Some),
            _ => Err("Unrecognized Lynn entertainment MCP option.".into()),
        };
        let result = research.and_then(|research| {
            entertainment_mcp::serve(research).map_err(|error| error.to_string())
        });
        if let Err(error) = result {
            eprintln!("Lynn entertainment MCP ended: {error}");
            std::process::exit(1);
        }
        return;
    }
    let native_enabled = first
        .as_deref()
        .is_some_and(|arg| arg == "--native-app-driver");
    let native_driver = if native_enabled {
        let result = args
            .next()
            .ok_or_else(|| "Supply the path to Cua Driver.".to_owned())
            .and_then(|driver| {
                let legacy_vlc = args.next_if(|value| !value.to_string_lossy().starts_with("--"));
                native_app_driver::NativeAppDriver::enabled(
                    std::path::Path::new(&driver),
                    legacy_vlc.as_deref().map(std::path::Path::new),
                )
            });
        first = args.next();
        match result {
            Ok(driver) => driver,
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
    } else {
        native_app_driver::NativeAppDriver::default()
    };
    let existing_browser = first
        .as_deref()
        .is_some_and(|arg| arg == "--playwright-mcp-existing");
    let browser_enabled = existing_browser
        || first
            .as_deref()
            .is_some_and(|arg| arg == "--playwright-mcp");
    if native_enabled && first.is_some() && !browser_enabled {
        eprintln!("Unexpected option after the native app driver paths.");
        std::process::exit(1);
    }
    let browser = if browser_enabled {
        let result = (|| {
            let path = args
                .next()
                .ok_or("Supply the path to Playwright MCP’s cli.js.")?;
            let mode = if existing_browser {
                let channel = args
                    .next()
                    .map(|channel| channel.into_string())
                    .transpose()
                    .map_err(|_| "Supply chrome or msedge as the browser name.")?;
                let profile = args
                    .next()
                    .map(|profile| profile.into_string())
                    .transpose()
                    .map_err(|_| "Supply a valid browser profile folder name.")?;
                mcp_browser::Mode::existing(channel.as_deref().unwrap_or("chrome"), profile)?
            } else {
                mcp_browser::Mode::Dedicated
            };
            if args.next().is_some() {
                return Err("Unexpected Playwright MCP launch option.".into());
            }
            mcp_browser::Browser::enabled(path.into(), mode)
        })();
        match result {
            Ok(browser) => browser,
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
    } else {
        mcp_browser::Browser::default()
    };
    #[cfg(target_os = "linux")]
    configure_linux_renderer();

    let builder = tauri::Builder::default();
    #[cfg(any(windows, target_os = "linux"))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        let _ = show_tray_panel(app.clone());
    }));
    #[cfg(any(windows, target_os = "linux"))]
    let builder = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init());

    builder
        .manage(agent_controller::Controller::default())
        .manage(entertainment::PendingChoice::default())
        .manage(browser)
        .manage(Mutex::new(CompanionPreferences::default()))
        .manage(companion_ui::Reply::default())
        .manage(window_sharing::WindowSharing::default())
        .invoke_handler(tauri::generate_handler![
            show_chat,
            connection::companion_chat_enabled,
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
            connection::gemini_connect,
            connection::gemini_disconnect,
            connection::select_provider,
            connection::chat_history,
            connection::chat_memory,
            connection::chat_reply,
            connection::agent_start,
            connection::agent_status,
            connection::agent_decide,
            connection::agent_stop,
            connection::agent_stop_chibi,
            connection::agent_reconcile,
            connection::chat_clear,
            connection::preview_disconnect,
            task_access_commands::task_access_status,
            task_access_commands::task_connector_add,
            task_access_commands::task_connector_connect,
            task_access_commands::task_connector_disconnect,
            #[cfg(any(windows, target_os = "linux"))]
            task_access_commands::task_folder_pick,
            task_access_commands::task_folder_revoke,
            reports::report_environment,
            reports::report_submit,
            reports::report_open,
            #[cfg(any(windows, target_os = "linux"))]
            updates::update_offer,
            #[cfg(any(windows, target_os = "linux"))]
            updates::update_decision
        ])
        .setup(move |app| {
            let bundled_driver = if native_enabled {
                None
            } else {
                let binary = if cfg!(windows) {
                    "cua-driver.exe"
                } else {
                    "cua-driver"
                };
                app.path().resource_dir().ok().and_then(|dir| {
                    native_app_driver::NativeAppDriver::enabled(
                        &dir.join("cua-driver").join(binary),
                        None,
                    )
                    .ok()
                })
            };
            let native_enabled = native_enabled || bundled_driver.is_some();
            app.manage(bundled_driver.unwrap_or(native_driver));
            let data = app.path().app_local_data_dir().ok();
            if let Some(path) = &data {
                let _ = std::fs::create_dir_all(path);
            }
            app.manage::<task_access_commands::AccessState>(
                data.as_ref()
                    .ok_or_else(|| "Lynn’s local data folder is unavailable.".into())
                    .and_then(|path| task_access::Access::load(path.join("task-connectors.json")))
                    .map(std::sync::Arc::new),
            );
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
            let controls = MenuItem::with_id(app, "controls", "Connect AI", true, None::<&str>)?;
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
            let come_here =
                MenuItem::with_id(app, "come-here", "Come here, Lynn", true, None::<&str>)?;
            let stop_sharing = MenuItem::with_id(
                app,
                "stop-sharing",
                "Stop screen sharing",
                false,
                None::<&str>,
            )?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[
                    &controls,
                    &pause,
                    &quiet,
                    &stop_sharing,
                    &visibility,
                    &come_here,
                    &quit,
                ],
            )?;
            let disconnect_browser = MenuItem::with_id(
                app,
                "disconnect-browser",
                "Disconnect browser control",
                true,
                None::<&str>,
            )?;
            if browser_enabled {
                menu.insert(&disconnect_browser, 6)?;
            }
            let disconnect_native = MenuItem::with_id(
                app,
                "disconnect-native",
                "Disconnect native app control",
                true,
                None::<&str>,
            )?;
            if native_enabled {
                menu.insert(&disconnect_native, if browser_enabled { 7 } else { 6 })?;
            }
            #[cfg(any(windows, target_os = "linux"))]
            let update_item = MenuItem::with_id(
                app,
                "check-updates",
                "Check for updates",
                true,
                None::<&str>,
            )?;
            #[cfg(any(windows, target_os = "linux"))]
            menu.insert(
                &update_item,
                6 + usize::from(browser_enabled) + usize::from(native_enabled),
            )?;
            #[cfg(any(windows, target_os = "linux"))]
            updates::start(app.handle(), update_item.clone());
            let report =
                MenuItem::with_id(app, "report-issue", "Report an issue", true, None::<&str>)?;
            menu.insert(&report, menu.items()?.len().saturating_sub(1))?;
            let stop_task =
                MenuItem::with_id(app, "stop-task", "Stop active task", false, None::<&str>)?;
            menu.insert(&stop_task, menu.items()?.len().saturating_sub(1))?;
            app.manage(TaskItem(stop_task));
            app.manage(VisibilityItem(visibility.clone()));
            app.manage(ControlsItem(controls));
            app.manage(window_sharing::SharingMenu(stop_sharing));
            let overlay = app
                .get_webview_window("companion")
                .expect("companion window is configured");
            if cfg!(windows) {
                overlay.set_ignore_cursor_events(true)?;
            }
            let chat = app
                .get_webview_window("chat")
                .expect("chat window is configured");
            let reply = app
                .get_webview_window("reply")
                .expect("reply window is configured");
            if let (Some(desktop), Ok(size)) = (
                platform_geometry(&overlay, false, None),
                overlay.outer_size(),
            ) {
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
                    #[cfg(any(windows, target_os = "linux"))]
                    "check-updates" => updates::check(app.clone(), update_item.clone(), true),
                    "controls" => {
                        let _ = show_tray_panel(app.clone());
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
                    "come-here" => {
                        if open_preview(app.clone()).is_ok() {
                            if let Some(chat) = app.get_webview_window("chat") {
                                let _ = chat.hide();
                            }
                            let _ = app.emit_to("companion", "come-here", ());
                        }
                    }
                    "stop-sharing" => window_sharing::stop(app),
                    "report-issue" => {
                        let _ = reports::show(app);
                    }
                    "stop-task" => app.state::<agent_controller::Controller>().stop_current(),
                    "disconnect-browser" => {
                        app.state::<agent_controller::Controller>().stop_current();
                        let _ = disconnect_browser.set_enabled(false);
                        let app = app.clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            app.state::<mcp_browser::Browser>().disconnect();
                        });
                    }
                    "disconnect-native" => {
                        app.state::<agent_controller::Controller>().stop_current();
                        let _ = disconnect_native.set_enabled(false);
                        let app = app.clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            app.state::<native_app_driver::NativeAppDriver>()
                                .disconnect();
                        });
                    }
                    "quit" if browser_enabled || native_enabled => {
                        app.state::<agent_controller::Controller>().stop_current();
                        let app = app.clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            app.state::<mcp_browser::Browser>().disconnect();
                            app.state::<native_app_driver::NativeAppDriver>()
                                .disconnect();
                            app.exit(0);
                        });
                    }
                    "quit" => {
                        app.state::<agent_controller::Controller>().stop_current();
                        app.exit(0);
                    }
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
                        let _ = show_tray_panel(tray.app_handle().clone());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            let handle = app.handle();
            let should_show_companion = cfg!(any(windows, target_os = "linux"))
                && data.as_deref().is_some_and(connection::has_local_session);
            connection::set_chat_enabled(handle, should_show_companion);
            if !should_show_companion || open_preview(handle.clone()).is_err() {
                let _ = show_controls(handle.clone());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                #[cfg(any(windows, target_os = "linux"))]
                if window.label() == "update" {
                    updates::cancel_offer(window.app_handle());
                }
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

#[cfg(target_os = "linux")]
fn configure_linux_renderer() {
    if [
        "WEBKIT_DMABUF_RENDERER_FORCE_SHM",
        "WEBKIT_DISABLE_DMABUF_RENDERER",
        "WEBKIT_DISABLE_COMPOSITING_MODE",
        "__NV_DISABLE_EXPLICIT_SYNC",
    ]
    .iter()
    .all(|name| std::env::var_os(name).is_none())
    {
        // These getters query the loaded library without initializing GTK.
        let version = unsafe {
            (
                webkit2gtk::ffi::webkit_get_major_version(),
                webkit2gtk::ffi::webkit_get_minor_version(),
            )
        };
        std::env::set_var(linux_renderer_flag(version), "1");
    }
}

#[cfg(target_os = "linux")]
fn linux_renderer_flag(version: (u32, u32)) -> &'static str {
    // Starting with 2.54, disabling DMA-BUF outright can lose undamaged regions
    // of transparent windows. Keep the compositor enabled on that path.
    if version >= (2, 54) {
        "WEBKIT_DMABUF_RENDERER_FORCE_SHM"
    } else {
        "WEBKIT_DISABLE_DMABUF_RENDERER"
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn linux_renderer_uses_shared_memory_compositing_on_newer_webkit() {
    assert_eq!(
        linux_renderer_flag((2, 50)),
        "WEBKIT_DISABLE_DMABUF_RENDERER"
    );
    assert_eq!(
        linux_renderer_flag((2, 52)),
        "WEBKIT_DISABLE_DMABUF_RENDERER"
    );
    assert_eq!(
        linux_renderer_flag((2, 54)),
        "WEBKIT_DMABUF_RENDERER_FORCE_SHM"
    );
}
