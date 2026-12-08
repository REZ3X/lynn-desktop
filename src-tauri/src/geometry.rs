use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(self) -> i32 {
        self.right - self.left
    }
    pub fn height(self) -> i32 {
        self.bottom - self.top
    }
}

#[derive(Deserialize)]
pub struct ScreenPoint {
    pub x: i32,
    pub y: i32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopGeometry {
    pub work_area: Rect,
    pub companion_area: Rect,
    foreground: Option<Rect>,
    pub fullscreen: bool,
    idle_ms: Option<u32>,
    pub overflow: Option<Rect>,
    pub chat_open: bool,
    pub landing_windows: Option<Vec<Rect>>,
}

#[cfg(any(windows, target_os = "linux", test))]
fn beside(
    avatar: Rect,
    area: Rect,
    width: i32,
    height: i32,
    gap: i32,
    reply: bool,
) -> Option<(i32, i32)> {
    if width > area.width() || height > area.height() {
        return None;
    }
    let center = (avatar.left + avatar.right) / 2;
    // The canvas has transparent gutters. Chat leaves them for dragging; the
    // reply sits closer to the shoulder without crossing the outer silhouette.
    let inset = if reply { avatar.width() / 9 } else { 0 };
    let right = avatar.right - inset + gap;
    let left = avatar.left + inset - gap - width;
    let y = (avatar.top
        + if reply {
            avatar.height() / 6
        } else {
            (avatar.height() - height) / 2
        })
    .clamp(area.top, area.bottom - height);
    let right_fits = right >= area.left && right + width <= area.right;
    let left_fits = left >= area.left && left + width <= area.right;
    let x = if right_fits && (!left_fits || center < (area.left + area.right) / 2) {
        right
    } else if left_fits {
        left
    } else {
        let x = (center - width / 2).clamp(area.left, area.right - width);
        let above = area.bottom.min(avatar.top - gap) - height;
        if above >= area.top {
            return Some((x, above));
        }
        let below = area.top.max(avatar.bottom + gap);
        if below + height <= area.bottom {
            return Some((x, below));
        }
        return None;
    };
    Some((x, y))
}

#[cfg(any(windows, target_os = "linux", test))]
pub fn panel_frame(
    avatar: Rect,
    area: Rect,
    overflow: Option<Rect>,
    preferred: (i32, i32),
    minimum: (i32, i32),
    gap: i32,
    reply: bool,
) -> Option<Rect> {
    let intersects = |a: Rect, b: Rect| {
        a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
    };
    let overflow = overflow.filter(|overflow| intersects(area, *overflow));
    let around = |obstacle: Rect, region: Rect, inset: i32| {
        [
            Rect {
                right: region.right.min(obstacle.left - inset),
                ..region
            },
            Rect {
                left: region.left.max(obstacle.right + inset),
                ..region
            },
            Rect {
                bottom: region.bottom.min(obstacle.top - inset),
                ..region
            },
            Rect {
                top: region.top.max(obstacle.bottom + inset),
                ..region
            },
        ]
    };
    let regions = overflow.map_or([area; 4], |overflow| around(overflow, area, gap));
    let (width, height) = preferred;
    let frame_at = |(x, y), width, height| Rect {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    };
    if reply && width <= area.width() {
        let x = (avatar.left + (avatar.width() - width) / 2).clamp(area.left, area.right - width);
        let y = avatar.top.min(area.bottom) - gap - height;
        let above = frame_at((x, y), width, height);
        if y >= area.top && !overflow.is_some_and(|overflow| intersects(above, overflow)) {
            return Some(above);
        }
    }
    if let Some(frame) = [area]
        .into_iter()
        .chain(regions)
        .filter_map(|region| beside(avatar, region, width, height, gap, reply))
        .map(|position| frame_at(position, width, height))
        .find(|frame| !overflow.is_some_and(|overflow| intersects(*frame, overflow)))
    {
        return Some(frame);
    }
    if minimum == preferred {
        return None;
    }

    // Shrink the chat only when its usual size cannot fit around the avatar.
    // Pick the largest remaining rectangle so the log stays readable.
    regions
        .into_iter()
        .flat_map(|region| around(avatar, region, gap))
        .filter_map(|region| {
            let width = preferred.0.min(region.width());
            let height = preferred.1.min(region.height());
            if width < minimum.0 || height < minimum.1 {
                return None;
            }
            let x = (avatar.left + (avatar.width() - width) / 2)
                .clamp(region.left, region.right - width);
            let y = (avatar.top + (avatar.height() - height) / 2)
                .clamp(region.top, region.bottom - height);
            Some(frame_at((x, y), width, height))
        })
        .max_by_key(|frame| {
            (
                i64::from(frame.width()) * i64::from(frame.height()),
                frame.width(),
            )
        })
}

#[cfg(any(windows, test))]
fn fullscreen_frame(frame: Rect, monitor: Rect, captioned: bool, maximized: bool) -> bool {
    if captioned && maximized {
        return false;
    }
    // DWM bounds and display coordinates can round differently under scaling.
    frame.left.abs_diff(monitor.left) <= 2
        && frame.top.abs_diff(monitor.top) <= 2
        && frame.right.abs_diff(monitor.right) <= 2
        && frame.bottom.abs_diff(monitor.bottom) <= 2
        && monitor.right > monitor.left
        && monitor.bottom > monitor.top
}

#[cfg(windows)]
pub fn desktop(
    under_cursor: bool,
    companion_center: Option<ScreenPoint>,
) -> Option<DesktopGeometry> {
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO,
        MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
    };
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetForegroundWindow, GetShellWindow, GetWindowLongPtrW, GetWindowRect,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, GWL_STYLE, WS_CAPTION,
    };

    fn rect(source: RECT) -> Rect {
        Rect {
            left: source.left,
            top: source.top,
            right: source.right,
            bottom: source.bottom,
        }
    }

    // Win32 supplies physical coordinates, including negative positions on secondary displays.
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut cursor = POINT::default();
        let monitor = if under_cursor && GetCursorPos(&mut cursor) != 0 {
            MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST)
        } else {
            MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY)
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let companion_area = companion_center.and_then(|point| {
            let monitor = MonitorFromPoint(
                POINT {
                    x: point.x,
                    y: point.y,
                },
                MONITOR_DEFAULTTONEAREST,
            );
            let mut companion = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            (!monitor.is_null() && GetMonitorInfoW(monitor, &mut companion) != 0)
                .then(|| rect(companion.rcWork))
        });
        let mut process = 0;
        let (foreground, fullscreen) = if !under_cursor
            && !hwnd.is_null()
            && hwnd != GetShellWindow()
            && IsWindowVisible(hwnd) != 0
            && !is_taskbar_surface(hwnd)
            && IsIconic(hwnd) == 0
        {
            GetWindowThreadProcessId(hwnd, &mut process);
            let mut bounds = RECT::default();
            let frame = DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&mut bounds as *mut RECT).cast(),
                size_of::<RECT>() as u32,
            );
            if process != std::process::id()
                && (frame >= 0 || GetWindowRect(hwnd, &mut bounds) != 0)
            {
                let bounds = rect(bounds);
                let zoomed = IsZoomed(hwnd) != 0;
                let captioned =
                    GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION;
                let covers_monitor =
                    fullscreen_frame(bounds, rect(info.rcMonitor), captioned, zoomed);
                let capture_ui = covers_monitor && is_capture_process(process);
                (
                    (!covers_monitor && !zoomed && !capture_ui).then_some(bounds),
                    covers_monitor && !capture_ui,
                )
            } else {
                (None, false)
            }
        } else {
            (None, false)
        };
        let mut input = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        let idle_ms =
            (GetLastInputInfo(&mut input) != 0).then(|| GetTickCount().wrapping_sub(input.dwTime));
        Some(DesktopGeometry {
            work_area: rect(info.rcWork),
            companion_area: companion_area.unwrap_or_else(|| rect(info.rcWork)),
            foreground,
            fullscreen,
            idle_ms,
            overflow: tray_overflow(),
            chat_open: false,
            landing_windows: None,
        })
    }
}

#[cfg(windows)]
fn visible_windows(area: Rect) -> Vec<(Rect, u32)> {
    use std::mem::size_of;
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Dwm::{
        DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetShellWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible,
    };

    unsafe extern "system" fn collect(window: HWND, data: LPARAM) -> BOOL {
        let (area, windows) = unsafe { &mut *(data as *mut (Rect, Vec<(Rect, u32)>)) };
        let mut process = 0;
        let mut cloaked = 0_u32;
        let mut bounds = RECT::default();
        unsafe {
            GetWindowThreadProcessId(window, &mut process);
            if process == std::process::id()
                || window == GetShellWindow()
                || IsWindowVisible(window) == 0
                || IsIconic(window) != 0
                || is_taskbar_surface(window)
            {
                return 1;
            }
            if DwmGetWindowAttribute(
                window,
                DWMWA_CLOAKED as u32,
                (&mut cloaked as *mut u32).cast(),
                size_of::<u32>() as u32,
            ) >= 0
                && cloaked != 0
            {
                return 1;
            }
            if DwmGetWindowAttribute(
                window,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&mut bounds as *mut RECT).cast(),
                size_of::<RECT>() as u32,
            ) < 0
                && GetWindowRect(window, &mut bounds) == 0
            {
                return 1;
            }
        }
        if bounds.right > area.left
            && bounds.left < area.right
            && bounds.bottom > area.top
            && bounds.top < area.bottom
            && bounds.right > bounds.left
            && bounds.bottom > bounds.top
        {
            windows.push((
                Rect {
                    left: bounds.left,
                    right: bounds.right,
                    top: bounds.top,
                    bottom: bounds.bottom,
                },
                process,
            ));
        }
        1
    }
    let mut state = (area, Vec::<(Rect, u32)>::new());
    unsafe {
        EnumWindows(
            Some(collect),
            (&mut state as *mut (Rect, Vec<(Rect, u32)>)) as LPARAM,
        );
    }
    state.1
}

#[cfg(windows)]
pub fn landing_windows(area: Rect) -> Vec<Rect> {
    visible_windows(area)
        .into_iter()
        .map(|(bounds, _)| bounds)
        .collect()
}

#[cfg(windows)]
pub fn app_comment(ledge: Option<Rect>, variant: u8) -> &'static str {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };

    let mut process = 0;
    if let Some(ledge) = ledge {
        process = visible_windows(ledge)
            .into_iter()
            .find(|(bounds, _)| *bounds == ledge)
            .map_or(0, |(_, process)| process);
    } else {
        unsafe {
            let foreground = GetForegroundWindow();
            if !foreground.is_null() && !is_taskbar_surface(foreground) {
                GetWindowThreadProcessId(foreground, &mut process);
            }
        }
    }
    crate::ambient::app_comment(&process_image(process).unwrap_or_default(), variant)
}

#[cfg(windows)]
fn is_capture_process(process: u32) -> bool {
    process_image(process).is_some_and(|name| {
        matches!(
            name.as_str(),
            "screenclippinghost.exe" | "snippingtool.exe" | "screensketch.exe"
        )
    })
}

#[cfg(windows)]
pub fn capture_overlay_active() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };
    let mut process = 0;
    unsafe {
        let foreground = GetForegroundWindow();
        if !foreground.is_null() {
            GetWindowThreadProcessId(foreground, &mut process);
        }
    }
    is_capture_process(process)
}

#[cfg(not(windows))]
pub fn capture_overlay_active() -> bool {
    false
}

#[cfg(windows)]
pub(crate) fn process_image(process: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    if process == 0 || process == std::process::id() {
        return None;
    }
    let mut path = [0_u16; 1024];
    let mut length = path.len() as u32;
    let found = unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return None;
        }
        let result =
            QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut length);
        CloseHandle(handle);
        result != 0
    };
    found.then(|| {
        let executable = String::from_utf16_lossy(&path[..length as usize]);
        executable
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
    })
}

#[cfg(not(windows))]
pub fn app_comment(_: Option<Rect>, variant: u8) -> &'static str {
    crate::ambient::app_comment("", variant)
}

#[cfg(not(windows))]
pub fn landing_windows(_: Rect) -> Vec<Rect> {
    Vec::new()
}

#[cfg(windows)]
pub(crate) fn is_taskbar_surface(window: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW;
    let mut name = [0; 96];
    let length = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
    matches!(
        String::from_utf16_lossy(&name[..length.max(0) as usize]).as_str(),
        "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
    )
}

#[cfg(windows)]
fn tray_overflow() -> Option<Rect> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetWindowRect, IsWindowVisible,
    };
    for class in [
        "TopLevelWindowForOverflowXamlIsland",
        "NotifyIconOverflowWindow",
    ] {
        let name: Vec<_> = class.encode_utf16().chain([0]).collect();
        let mut frame = RECT::default();
        let mut cloaked = 0_u32;
        unsafe {
            let window = FindWindowW(name.as_ptr(), std::ptr::null());
            if !window.is_null()
                && IsWindowVisible(window) != 0
                && (DwmGetWindowAttribute(
                    window,
                    DWMWA_CLOAKED as u32,
                    (&mut cloaked as *mut u32).cast(),
                    size_of::<u32>() as u32,
                ) < 0
                    || cloaked == 0)
                && GetWindowRect(window, &mut frame) != 0
                && frame.right > frame.left
                && frame.bottom > frame.top
            {
                return Some(Rect {
                    left: frame.left,
                    top: frame.top,
                    right: frame.right,
                    bottom: frame.bottom,
                });
            }
        }
    }
    None
}

#[cfg(not(windows))]
pub fn desktop(_: bool, _: Option<ScreenPoint>) -> Option<DesktopGeometry> {
    None
}

#[cfg(target_os = "linux")]
pub fn linux_desktop(
    overlay: &tauri::WebviewWindow,
    under_cursor: bool,
    center: Option<ScreenPoint>,
) -> Option<DesktopGeometry> {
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
        Rect {
            left: area.position.x,
            top: area.position.y,
            right: area.position.x + area.size.width as i32,
            bottom: area.position.y + area.size.height as i32,
        }
    };
    Some(DesktopGeometry {
        work_area: bounds(&work),
        companion_area: bounds(&current),
        foreground: None,
        fullscreen: false,
        idle_ms: None,
        overflow: None,
        chat_open: false,
        landing_windows: None,
    })
}

#[cfg(windows)]
pub fn foreground_key() -> usize {
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() as usize }
}

#[cfg(not(windows))]
pub fn foreground_key() -> usize {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_speech_bubble_prefers_above_the_avatar_and_stays_clear_of_the_tray() {
        let work = Rect {
            left: 0,
            right: 1200,
            top: 0,
            bottom: 840,
        };
        let avatar = Rect {
            left: 400,
            right: 580,
            top: 225,
            bottom: 453,
        };
        let above = panel_frame(avatar, work, None, (220, 104), (220, 104), 8, true).unwrap();
        assert_eq!(above.bottom, avatar.top - 8);
        assert_eq!((above.left + above.right) / 2, 490);
        let tray = Rect {
            left: 370,
            right: 620,
            top: 110,
            bottom: 220,
        };
        let beside =
            panel_frame(avatar, work, Some(tray), (220, 104), (220, 104), 8, true).unwrap();
        assert!(
            beside.top >= tray.bottom || beside.right <= tray.left || beside.left >= tray.right
        );
    }

    #[test]
    fn panels_choose_clear_space_next_to_avatar_on_secondary_monitor() {
        let area = Rect {
            left: -1440,
            right: 0,
            top: 12,
            bottom: 860,
        };
        let avatar = Rect {
            left: -195,
            right: -15,
            top: 620,
            bottom: 848,
        };
        assert_eq!(beside(avatar, area, 328, 360, 8, false), Some((-531, 500)));
        assert_eq!(beside(avatar, area, 220, 88, 8, true), Some((-403, 658)));
        let avatar = Rect {
            left: -1430,
            right: -1250,
            ..avatar
        };
        assert_eq!(beside(avatar, area, 328, 360, 8, false), Some((-1242, 500)));
    }

    #[test]
    fn narrow_screen_uses_vertical_clearance_or_hides_the_panel() {
        let area = Rect {
            left: 0,
            right: 480,
            top: 0,
            bottom: 760,
        };
        let avatar = Rect {
            left: 150,
            right: 330,
            top: 420,
            bottom: 648,
        };
        assert_eq!(beside(avatar, area, 328, 360, 8, false), Some((76, 52)));
        let avatar = Rect {
            top: 245,
            bottom: 473,
            ..avatar
        };
        assert_eq!(beside(avatar, area, 328, 360, 8, false), None);
    }

    #[test]
    fn chat_compacts_to_fit_between_the_avatar_and_the_visible_tray_flyout() {
        let area = Rect {
            left: 0,
            right: 480,
            top: 0,
            bottom: 760,
        };
        let avatar = Rect {
            left: 150,
            right: 330,
            top: 245,
            bottom: 473,
        };
        let overflow = Rect {
            left: 120,
            right: 480,
            top: 480,
            bottom: 760,
        };
        let chat = panel_frame(
            avatar,
            area,
            Some(overflow),
            (328, 360),
            (160, 180),
            8,
            false,
        );
        assert_eq!(
            chat,
            Some(Rect {
                left: 76,
                right: 404,
                top: 0,
                bottom: 237
            })
        );
    }

    #[test]
    fn chat_returns_to_its_regular_scaled_size_when_there_is_room() {
        let area = Rect {
            left: -1600,
            right: 0,
            top: 0,
            bottom: 1000,
        };
        let avatar = Rect {
            left: -470,
            right: -200,
            top: 400,
            bottom: 742,
        };
        let frame = panel_frame(avatar, area, None, (492, 540), (240, 270), 12, false).unwrap();
        assert_eq!(frame.width(), 492);
        assert_eq!(frame.height(), 540);
        assert_eq!(frame.right, avatar.left - 12);
    }

    #[test]
    fn fullscreen_requires_monitor_bounds_and_excludes_normal_maximized_windows() {
        let monitor = Rect {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        let taskbar_work_area = Rect {
            bottom: 1040,
            ..monitor
        };
        assert!(fullscreen_frame(
            Rect { top: 1, ..monitor },
            monitor,
            false,
            true
        ));
        assert!(!fullscreen_frame(monitor, monitor, true, true));
        assert!(!fullscreen_frame(taskbar_work_area, monitor, false, false));
    }
}
