use serde::Serialize;

#[derive(Clone, Serialize)]
pub struct WindowChoice {
    pub id: String,
    pub title: String,
    #[serde(skip)]
    pub handle: usize,
    #[serde(skip)]
    pub pid: u32,
    #[serde(skip)]
    pub thread: u32,
}

#[cfg(windows)]
mod windows {
    use super::WindowChoice;
    use std::{sync::mpsc, time::Duration};
    use windows_capture::{
        capture::{Context, GraphicsCaptureApiHandler},
        frame::Frame,
        graphics_capture_api::{GraphicsCaptureApi, InternalCaptureControl},
        settings::{
            ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
            MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
        },
        window::Window,
    };
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetShellWindow, GetWindowDisplayAffinity, GetWindowThreadProcessId,
        IsIconic, IsWindow, WDA_NONE,
    };

    const FRAME_EDGE: usize = 768;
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

    pub fn choices() -> Result<Vec<WindowChoice>, String> {
        let windows = Window::enumerate().map_err(|_| "Could not list open windows.")?;
        Ok(windows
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
                Some(WindowChoice {
                    id: format!("{handle:x}-{pid}-{thread}"),
                    title,
                    handle,
                    pid,
                    thread,
                })
            })
            .take(50)
            .collect())
    }

    pub fn exists(target: &WindowChoice) -> bool {
        let window = Window::from_raw_hwnd(target.handle as _);
        (unsafe { IsWindow(window.as_raw_hwnd()) != 0 })
            && identifiers(window) == (target.pid, target.thread)
    }

    pub fn foreground(target: &WindowChoice) -> bool {
        let window = Window::from_raw_hwnd(target.handle as _);
        (unsafe { GetForegroundWindow() == window.as_raw_hwnd() })
            && exists(target)
            && eligible(window)
    }

    pub fn snapshot(target: &WindowChoice) -> Result<Vec<u8>, String> {
        if !foreground(target) {
            return Err("Bring the shared window to the front.".into());
        }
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
            Window::from_raw_hwnd(target.handle as _),
            cursor,
            DrawBorderSettings::Default,
            secondary,
            MinimumUpdateIntervalSettings::Default,
            DirtyRegionSettings::Default,
            ColorFormat::Rgba8,
            send,
        );
        let capture = OneFrame::start_free_threaded(settings)
            .map_err(|_| "Windows could not capture the selected window.")?;
        let result = receive.recv_timeout(CAPTURE_TIMEOUT);
        if capture.is_finished() {
            let _ = capture.wait();
        } else {
            let _ = capture.stop();
        }
        if !foreground(target) {
            return Err("The selected window changed during capture.".into());
        }
        result.map_err(|_| "Windows did not return a frame for this window.")?
    }

    struct OneFrame(Option<mpsc::SyncSender<Result<Vec<u8>, String>>>);

    impl GraphicsCaptureApiHandler for OneFrame {
        type Flags = mpsc::SyncSender<Result<Vec<u8>, String>>;
        type Error = std::convert::Infallible;

        fn new(context: Context<Self::Flags>) -> Result<Self, Self::Error> {
            Ok(Self(Some(context.flags)))
        }

        fn on_frame_arrived(
            &mut self,
            frame: &mut Frame,
            control: InternalCaptureControl,
        ) -> Result<(), Self::Error> {
            if let Some(send) = self.0.take() {
                let _ = send.try_send(encode(frame));
            }
            control.stop();
            Ok(())
        }

        fn on_closed(&mut self) -> Result<(), Self::Error> {
            if let Some(send) = self.0.take() {
                let _ = send.try_send(Err("The selected window closed.".into()));
            }
            Ok(())
        }
    }

    fn encode(frame: &mut Frame) -> Result<Vec<u8>, String> {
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
            return Err("The selected window returned an empty frame.".into());
        }
        let edge = width.max(height).max(FRAME_EDGE);
        let (small_w, small_h) = (
            (width * FRAME_EDGE / edge).max(1),
            (height * FRAME_EDGE / edge).max(1),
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
                let i = (y * height / small_h) * pitch + (x * width / small_w) * 4;
                let pixel = &pixels[i..i + 4];
                let color = if pixel[3] == 0 {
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
pub use windows::{choices, exists, foreground, snapshot};
#[cfg(not(windows))]
pub fn choices() -> Result<Vec<WindowChoice>, String> {
    Ok(Vec::new())
}
#[cfg(not(windows))]
pub fn exists(_: &WindowChoice) -> bool {
    false
}
#[cfg(not(windows))]
pub fn foreground(_: &WindowChoice) -> bool {
    false
}
#[cfg(not(windows))]
pub fn snapshot(_: &WindowChoice) -> Result<Vec<u8>, String> {
    Err("Window sharing requires Windows.".into())
}
