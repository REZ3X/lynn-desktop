use serde::Serialize;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptureKind {
    Display,
    Window,
}

#[derive(Clone, Serialize)]
pub struct CaptureSource {
    pub kind: CaptureKind,
    pub id: String,
    pub title: String,
    #[serde(skip)]
    pub handle: usize,
    #[serde(skip)]
    pub pid: u32,
    #[serde(skip)]
    pub thread: u32,
    #[serde(skip)]
    pub device: String,
}

#[cfg(windows)]
mod windows {
    use super::{CaptureKind, CaptureSource};
    use crate::geometry::Rect;
    use std::{sync::mpsc, time::Duration};
    use windows_capture::{
        capture::{Context, GraphicsCaptureApiHandler},
        frame::Frame,
        graphics_capture_api::{GraphicsCaptureApi, InternalCaptureControl},
        monitor::Monitor,
        settings::{
            ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
            GraphicsCaptureItemType, MinimumUpdateIntervalSettings, SecondaryWindowSettings,
            Settings,
        },
        window::Window,
    };
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONULL,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetShellWindow, GetWindowDisplayAffinity, GetWindowRect,
        GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, WDA_NONE,
    };

    const REMARK_FRAME_EDGE: usize = 768;
    const CHAT_FRAME_EDGE: usize = 1440;
    const CAPTURE_TIMEOUT: Duration = Duration::from_secs(3);

    fn identifiers(window: Window) -> (u32, u32) {
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(window.as_raw_hwnd(), &mut pid) };
        (pid, thread)
    }

    fn eligible(window: Window) -> bool {
        let hwnd = window.as_raw_hwnd();
        let mut affinity = WDA_NONE;
        let mut cloaked = 0_u32;
        unsafe {
            hwnd != GetShellWindow()
                && window.is_valid()
                && !crate::geometry::is_taskbar_surface(hwnd)
                && IsIconic(hwnd) == 0
                && (GetWindowDisplayAffinity(hwnd, &mut affinity) == 0 || affinity == WDA_NONE)
                && (DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED as u32,
                    (&mut cloaked as *mut u32).cast(),
                    size_of::<u32>() as u32,
                ) < 0
                    || cloaked == 0)
        }
    }

    pub fn choices() -> Result<Vec<CaptureSource>, String> {
        let mut sources = Vec::new();
        if let Ok(monitors) = Monitor::enumerate() {
            for (index, monitor) in monitors.into_iter().enumerate() {
                let Ok(device) = monitor.device_name() else {
                    continue;
                };
                let handle = monitor.as_raw_hmonitor() as usize;
                let size = monitor.width().ok().zip(monitor.height().ok());
                let title = size.map_or_else(
                    || format!("Display {}", index + 1),
                    |(width, height)| format!("Display {} ({} × {})", index + 1, width, height),
                );
                sources.push(CaptureSource {
                    kind: CaptureKind::Display,
                    id: format!("display:{handle:x}:{device}"),
                    title,
                    handle,
                    device,
                    pid: 0,
                    thread: 0,
                });
            }
        }
        let windows = Window::enumerate().map_err(|_| "Could not list open windows.")?;
        sources.extend(
            windows
                .into_iter()
                .filter_map(|window| {
                    let (pid, thread) = identifiers(window);
                    if pid == 0 || pid == std::process::id() || thread == 0 || !eligible(window) {
                        return None;
                    }
                    let handle = window.as_raw_hwnd() as usize;
                    let title: String = window.title().ok()?.trim().chars().take(120).collect();
                    if title.is_empty() {
                        return None;
                    }
                    Some(CaptureSource {
                        kind: CaptureKind::Window,
                        id: format!("window:{handle:x}-{pid}-{thread}"),
                        title,
                        handle,
                        device: String::new(),
                        pid,
                        thread,
                    })
                })
                .take(50),
        );
        Ok(sources)
    }

    pub fn exists(target: &CaptureSource) -> bool {
        if target.kind == CaptureKind::Display {
            let monitor = Monitor::from_raw_hmonitor(target.handle as _);
            return monitor
                .device_name()
                .is_ok_and(|name| name == target.device);
        }
        let window = Window::from_raw_hwnd(target.handle as _);
        (unsafe { IsWindow(window.as_raw_hwnd()) != 0 })
            && identifiers(window) == (target.pid, target.thread)
    }

    pub fn ready(target: &CaptureSource, manual: bool) -> bool {
        if crate::geometry::capture_overlay_active() || !exists(target) {
            return false;
        }
        let foreground = unsafe { GetForegroundWindow() };
        if target.kind == CaptureKind::Display {
            return manual
                || unsafe {
                    MonitorFromWindow(foreground, MONITOR_DEFAULTTONULL) as usize == target.handle
                };
        }
        let window = Window::from_raw_hwnd(target.handle as _);
        (manual || foreground == window.as_raw_hwnd()) && eligible(window)
    }

    pub fn snapshot(
        target: &CaptureSource,
        manual: bool,
        panels: [usize; 6],
    ) -> Result<Vec<u8>, String> {
        if !ready(target, manual) {
            return Err("The shared view isn’t available right now.".into());
        }
        let max_edge = if manual {
            CHAT_FRAME_EDGE
        } else {
            REMARK_FRAME_EDGE
        };
        let result = match target.kind {
            CaptureKind::Window => {
                capture(Window::from_raw_hwnd(target.handle as _), max_edge, None)
            }
            CaptureKind::Display => {
                let redaction = DisplayRedaction::new(target.handle, panels)?;
                capture(
                    Monitor::from_raw_hmonitor(target.handle as _),
                    max_edge,
                    Some(redaction),
                )
            }
        }?;
        if !ready(target, manual) {
            return Err("The shared view changed during capture.".into());
        }
        Ok(result)
    }

    struct DisplayRedaction {
        bounds: Rect,
        panels: [usize; 6],
        before: [Option<Rect>; 6],
    }

    impl DisplayRedaction {
        fn new(monitor: usize, panels: [usize; 6]) -> Result<Self, String> {
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if unsafe { GetMonitorInfoW(monitor as _, &mut info) } == 0 {
                return Err("The selected display changed.".into());
            }
            Ok(Self {
                bounds: to_rect(info.rcMonitor),
                panels,
                before: panel_rects(panels)?,
            })
        }

        fn masks(&self, width: usize, height: usize) -> Result<Vec<Rect>, String> {
            if self.bounds.width() as usize != width || self.bounds.height() as usize != height {
                return Err("The selected display changed size. Try sharing it again.".into());
            }
            Ok(self
                .before
                .into_iter()
                .zip(panel_rects(self.panels)?)
                .filter_map(|(before, after)| before.or(after).zip(after.or(before)))
                .map(|(before, after)| Rect {
                    left: before.left.min(after.left) - self.bounds.left,
                    top: before.top.min(after.top) - self.bounds.top,
                    right: before.right.max(after.right) - self.bounds.left,
                    bottom: before.bottom.max(after.bottom) - self.bounds.top,
                })
                .collect())
        }
    }

    fn to_rect(rect: RECT) -> Rect {
        Rect {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        }
    }

    fn panel_rects(panels: [usize; 6]) -> Result<[Option<Rect>; 6], String> {
        let mut rectangles = [None; 6];
        for (index, panel) in panels.into_iter().enumerate() {
            let mut rect = RECT::default();
            if panel == 0 {
                // The report and updater windows are created on demand.
                if index >= 4 {
                    continue;
                }
                return Err(
                    "Lynn couldn’t locate her overlay windows for this display capture.".into(),
                );
            }
            if unsafe { IsWindowVisible(panel as _) } != 0 {
                if unsafe { GetWindowRect(panel as _, &mut rect) } == 0 {
                    return Err("Lynn couldn’t mask her overlay in this display capture.".into());
                }
                rectangles[index] = Some(to_rect(rect));
            }
        }
        Ok(rectangles)
    }

    fn capture<T: TryInto<GraphicsCaptureItemType> + Send + 'static>(
        target: T,
        max_edge: usize,
        redaction: Option<DisplayRedaction>,
    ) -> Result<Vec<u8>, String> {
        let (send, receive) = mpsc::sync_channel(1);
        let cursor = if GraphicsCaptureApi::is_cursor_settings_supported().unwrap_or(false) {
            CursorCaptureSettings::WithoutCursor
        } else {
            CursorCaptureSettings::Default
        };
        let secondary = if GraphicsCaptureApi::is_secondary_windows_supported().unwrap_or(false) {
            SecondaryWindowSettings::Exclude
        } else {
            SecondaryWindowSettings::Default
        };
        let settings = Settings::new(
            target,
            cursor,
            DrawBorderSettings::Default,
            secondary,
            MinimumUpdateIntervalSettings::Default,
            DirtyRegionSettings::Default,
            ColorFormat::Rgba8,
            (send, max_edge, redaction),
        );
        let capture = OneFrame::start_free_threaded(settings)
            .map_err(|_| "Windows could not capture the selected view.")?;
        let result = receive.recv_timeout(CAPTURE_TIMEOUT);
        if capture.is_finished() {
            let _ = capture.wait();
        } else {
            let _ = capture.stop();
        }
        result.map_err(|_| "Windows did not return a frame for this view.")?
    }

    type FrameSender = mpsc::SyncSender<Result<Vec<u8>, String>>;
    struct OneFrame {
        send: Option<FrameSender>,
        max_edge: usize,
        redaction: Option<DisplayRedaction>,
    }

    impl GraphicsCaptureApiHandler for OneFrame {
        type Flags = (FrameSender, usize, Option<DisplayRedaction>);
        type Error = std::convert::Infallible;

        fn new(context: Context<Self::Flags>) -> Result<Self, Self::Error> {
            Ok(Self {
                send: Some(context.flags.0),
                max_edge: context.flags.1,
                redaction: context.flags.2,
            })
        }

        fn on_frame_arrived(
            &mut self,
            frame: &mut Frame,
            control: InternalCaptureControl,
        ) -> Result<(), Self::Error> {
            if let Some(send) = self.send.take() {
                let _ = send.try_send(encode(frame, self.max_edge, self.redaction.as_ref()));
            }
            control.stop();
            Ok(())
        }

        fn on_closed(&mut self) -> Result<(), Self::Error> {
            if let Some(send) = self.send.take() {
                let _ = send.try_send(Err("The selected window or display closed.".into()));
            }
            Ok(())
        }
    }

    fn encode(
        frame: &mut Frame,
        max_edge: usize,
        redaction: Option<&DisplayRedaction>,
    ) -> Result<Vec<u8>, String> {
        let mut buffer = frame
            .buffer()
            .map_err(|_| "The captured frame could not be read.")?;
        let (width, height) = (buffer.width() as usize, buffer.height() as usize);
        let pitch = buffer.row_pitch() as usize;
        let pixels = buffer.as_raw_buffer();
        if width < 2
            || height < 2
            || pitch < width.saturating_mul(4)
            || pixels.len() < pitch.saturating_mul(height)
        {
            return Err("The selected view returned an empty frame.".into());
        }
        let masks = redaction
            .map(|display| display.masks(width, height))
            .transpose()?
            .unwrap_or_default();
        let edge = width.max(height).max(max_edge);
        let (small_w, small_h) = (
            (width * max_edge / edge).max(1),
            (height * max_edge / edge).max(1),
        );
        let mut rgb = Vec::with_capacity(small_w * small_h * 3);
        let mut varied = false;
        let first = if pixels[3] == 0 {
            &[0, 0, 0][..]
        } else {
            &pixels[..3]
        };
        for y in 0..small_h {
            for x in 0..small_w {
                let source_x = x * width / small_w;
                let source_y = y * height / small_h;
                let i = source_y * pitch + source_x * 4;
                let pixel = &pixels[i..i + 4];
                let masked = masks.iter().any(|rect| {
                    let (x, y) = (source_x as i32, source_y as i32);
                    x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
                });
                let color = if masked || pixel[3] == 0 {
                    &[0, 0, 0][..]
                } else {
                    &pixel[..3]
                };
                varied |= color != first;
                rgb.extend_from_slice(color);
            }
        }
        if !varied {
            return Err("Windows returned a blank or protected image.".into());
        }
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, small_w as u32, small_h as u32);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder
            .write_header()
            .map_err(|_| "The window image could not be prepared.")?;
        writer
            .write_image_data(&rgb)
            .map_err(|_| "The window image could not be prepared.")?;
        drop(writer);
        Ok(png)
    }
}

#[cfg(windows)]
pub use windows::{choices, exists, ready, snapshot};
#[cfg(not(windows))]
pub fn choices() -> Result<Vec<CaptureSource>, String> {
    Ok(Vec::new())
}
#[cfg(not(windows))]
pub fn exists(_: &CaptureSource) -> bool {
    false
}
#[cfg(not(windows))]
pub fn ready(_: &CaptureSource, _: bool) -> bool {
    false
}
#[cfg(not(windows))]
pub fn snapshot(_: &CaptureSource, _: bool, _: [usize; 6]) -> Result<Vec<u8>, String> {
    Err("Window sharing requires Windows.".into())
}
