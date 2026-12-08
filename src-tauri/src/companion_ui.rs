use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

#[derive(Default)]
pub struct Reply(Mutex<Option<(String, Instant)>>);

pub fn set_reply(app: &AppHandle, text: String) {
    if !text.is_empty() && !crate::connection::chat_enabled() {
        return;
    }
    if let Ok(mut reply) = app.state::<Reply>().0.lock() {
        *reply = (!text.is_empty()).then(|| (text.clone(), Instant::now()));
    }
    let _ = app.emit_to("reply", "chat-bubble", text);
}

pub fn offer_reply(app: &AppHandle, text: &str) -> bool {
    if !crate::connection::chat_enabled() {
        return false;
    }
    let reply = app.state::<Reply>();
    let Ok(mut slot) = reply.0.lock() else {
        return false;
    };
    if slot
        .as_ref()
        .is_some_and(|(_, when)| when.elapsed() < Duration::from_secs(16))
    {
        return false;
    }
    *slot = Some((text.to_owned(), Instant::now()));
    drop(slot);
    let _ = app.emit_to("reply", "chat-bubble", text);
    true
}

#[tauri::command]
pub fn reply_text(window: WebviewWindow) -> String {
    if !crate::connection::chat_enabled() {
        return String::new();
    }
    window
        .state::<Reply>()
        .0
        .lock()
        .ok()
        .and_then(|reply| {
            reply
                .as_ref()
                .filter(|(_, when)| when.elapsed() < Duration::from_millis(8500))
                .map(|(text, _)| text.clone())
        })
        .unwrap_or_default()
}

#[cfg(windows)]
pub fn anchor(panel: &WebviewWindow, overlay: &WebviewWindow) -> bool {
    use crate::geometry::{desktop, panel_frame, Rect, ScreenPoint};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER,
    };

    let (Ok(position), Ok(avatar_size), Ok(scale)) = (
        overlay.outer_position(),
        overlay.outer_size(),
        overlay.scale_factor(),
    ) else {
        return false;
    };
    let avatar = Rect {
        left: position.x,
        top: position.y,
        right: position.x + avatar_size.width as i32,
        bottom: position.y + avatar_size.height as i32,
    };
    let Some(geometry) = desktop(
        false,
        Some(ScreenPoint {
            x: (avatar.left + avatar.right) / 2,
            y: (avatar.top + avatar.bottom) / 2,
        }),
    ) else {
        return false;
    };
    let config = panel
        .app_handle()
        .config()
        .app
        .windows
        .iter()
        .find(|config| config.label == panel.label());
    let Some(config) = config else {
        return false;
    };
    let pixels = |logical: f64| (logical * scale).round() as i32;
    let preferred = (pixels(config.width), pixels(config.height));
    let reply = panel.label() == "reply";
    let minimum = if reply {
        preferred
    } else {
        (pixels(160.0), pixels(180.0))
    };
    // The avatar scene has a transparent gutter above the ears.
    let visual_anchor = if reply {
        Rect {
            top: avatar.top + pixels(14.0),
            ..avatar
        }
    } else {
        avatar
    };
    let Some(frame) = panel_frame(
        visual_anchor,
        geometry.companion_area,
        geometry.overflow,
        preferred,
        minimum,
        pixels(if reply { 4.0 } else { 8.0 }),
        reply,
    ) else {
        return false;
    };

    if let (Ok(origin), Ok(size)) = (panel.outer_position(), panel.outer_size()) {
        if origin.x == frame.left
            && origin.y == frame.top
            && size.width as i32 == frame.width()
            && size.height as i32 == frame.height()
        {
            return true;
        }
    }
    let Ok(handle) = panel.hwnd() else {
        return false;
    };
    unsafe {
        SetWindowPos(
            handle.0.cast(),
            std::ptr::null_mut(),
            frame.left,
            frame.top,
            frame.width(),
            frame.height(),
            SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER,
        ) != 0
    }
}

#[cfg(target_os = "linux")]
pub fn anchor(panel: &WebviewWindow, overlay: &WebviewWindow) -> bool {
    use crate::geometry::{panel_frame, Rect, ScreenPoint};
    let (Ok(position), Ok(size), Ok(scale)) = (
        overlay.outer_position(),
        overlay.outer_size(),
        overlay.scale_factor(),
    ) else {
        return false;
    };
    let avatar = Rect {
        left: position.x,
        top: position.y,
        right: position.x + size.width as i32,
        bottom: position.y + size.height as i32,
    };
    let center = ScreenPoint {
        x: avatar.left + avatar.width() / 2,
        y: avatar.top + avatar.height() / 2,
    };
    let Some(geometry) = crate::platform_geometry(overlay, false, Some(center)) else {
        return false;
    };
    let Some(config) = panel
        .app_handle()
        .config()
        .app
        .windows
        .iter()
        .find(|config| config.label == panel.label())
    else {
        return false;
    };
    let px = |logical: f64| (logical * scale).round() as i32;
    let reply = panel.label() == "reply";
    let size = (px(config.width), px(config.height));
    let minimum = if reply { size } else { (px(160.0), px(180.0)) };
    let Some(frame) = panel_frame(
        avatar,
        geometry.companion_area,
        None,
        size,
        minimum,
        px(8.0),
        reply,
    ) else {
        return false;
    };
    let position = tauri::PhysicalPosition::new(frame.left, frame.top);
    let size = tauri::PhysicalSize::new(frame.width() as u32, frame.height() as u32);
    (panel
        .outer_position()
        .is_ok_and(|current| current == position)
        || panel.set_position(position).is_ok())
        && (panel.outer_size().is_ok_and(|current| current == size) || panel.set_size(size).is_ok())
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn anchor(_: &WebviewWindow, _: &WebviewWindow) -> bool {
    false
}

#[cfg(windows)]
pub fn raise(window: &WebviewWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
    };
    if let Ok(handle) = window.hwnd() {
        unsafe {
            SetWindowPos(
                handle.0.cast(),
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }
}

#[cfg(not(windows))]
pub fn raise(_: &WebviewWindow) {}

#[cfg(windows)]
pub fn yield_to_capture(window: &WebviewWindow, capture: usize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
    };
    if let Ok(handle) = window.hwnd() {
        // Keep the panel visible and directly below the selection overlay.
        unsafe {
            SetWindowPos(
                handle.0.cast(),
                capture as _,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
            );
        }
    }
}

#[cfg(not(windows))]
pub fn yield_to_capture(_: &WebviewWindow, _: usize) {}

pub fn watch_panels(
    overlay: &WebviewWindow,
    chat: &WebviewWindow,
    reply: &WebviewWindow,
    visible: bool,
    refresh_layer: bool,
) {
    let chat_open = chat.is_visible().unwrap_or(false);
    if chat_open {
        if !visible {
            let _ = chat.hide();
        } else {
            anchor(chat, overlay);
            if refresh_layer {
                raise(chat);
            }
        }
    }
    let show_reply = visible
        && !chat_open
        && overlay.state::<Reply>().0.lock().is_ok_and(|reply| {
            reply
                .as_ref()
                .is_some_and(|(_, when)| when.elapsed() < Duration::from_millis(8500))
        })
        && anchor(reply, overlay);
    let reply_visible = reply.is_visible().unwrap_or(false);
    if show_reply && !reply_visible {
        let _ = reply.show();
        raise(reply);
    } else if !show_reply && reply_visible {
        let _ = reply.hide();
    } else if show_reply && refresh_layer {
        raise(reply);
    }
}
