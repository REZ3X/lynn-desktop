#[cfg(windows)]
mod windows_backend {
    use crate::entertainment::{clean_label, entertainment_site, Operation, Target};
    use std::{collections::HashMap, thread, time::Duration};
    use windows::{
        Media::Control::{
            GlobalSystemMediaTransportControlsSession as Session,
            GlobalSystemMediaTransportControlsSessionManager as Manager,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
        },
        Win32::{
            Foundation::HWND,
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
                COINIT_MULTITHREADED,
            },
            UI::Accessibility::{
                CUIAutomation, IUIAutomation, IUIAutomationElement,
                IUIAutomationSelectionItemPattern, IUIAutomationTreeWalker,
                UIA_DocumentControlTypeId, UIA_SelectionItemPatternId, UIA_TabControlTypeId,
                UIA_TabItemControlTypeId,
            },
        },
    };
    use windows_sys::Win32::{
        Foundation::{HWND as RawWindow, LPARAM},
        UI::WindowsAndMessaging::{
            EnumWindows, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
            SetForegroundWindow, ShowWindowAsync, SW_RESTORE,
        },
    };

    struct Apartment;
    impl Apartment {
        fn new() -> Result<Self, String> {
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
                .ok()
                .map_err(|_| {
                    "Windows couldn’t start its local entertainment service.".to_owned()
                })?;
            Ok(Self)
        }
    }
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }

    fn browser_name(image: &str) -> Option<&'static str> {
        match image {
            "chrome.exe" => Some("Chrome"),
            "msedge.exe" => Some("Edge"),
            "brave.exe" => Some("Brave"),
            "firefox.exe" => Some("Firefox"),
            "vivaldi.exe" => Some("Vivaldi"),
            "opera.exe" => Some("Opera"),
            _ => None,
        }
    }

    struct OpenTab {
        target: Target,
        hwnd: usize,
        selection: IUIAutomationSelectionItemPattern,
    }

    fn windows() -> Vec<(usize, u32, &'static str)> {
        unsafe extern "system" fn visit(hwnd: RawWindow, data: LPARAM) -> i32 {
            let candidates = unsafe { &mut *(data as *mut Vec<(usize, u32, &'static str)>) };
            if candidates.len() >= 18 {
                return 0;
            }
            if unsafe { IsWindowVisible(hwnd) } != 0 {
                let mut process = 0;
                unsafe { GetWindowThreadProcessId(hwnd, &mut process) };
                if let Some(browser) = crate::geometry::process_image(process)
                    .as_deref()
                    .and_then(browser_name)
                {
                    candidates.push((hwnd as usize, process, browser));
                }
            }
            1
        }
        let mut windows = Vec::new();
        unsafe {
            EnumWindows(
                Some(visit),
                (&mut windows as *mut Vec<(usize, u32, &'static str)>) as LPARAM,
            )
        };
        windows
    }

    fn tab_strip(
        automation: &IUIAutomation,
        hwnd: usize,
    ) -> Option<(IUIAutomationTreeWalker, IUIAutomationElement)> {
        let root = unsafe { automation.ElementFromHandle(HWND(hwnd as _)).ok()? };
        let walker = unsafe { automation.ControlViewWalker().ok()? };
        let mut stack = vec![(root, 0)];
        let mut remaining = 180;
        while let Some((item, depth)) = stack.pop() {
            if remaining == 0 {
                break;
            }
            remaining -= 1;
            let kind = unsafe { item.CurrentControlType() }.ok();
            if kind == Some(UIA_TabControlTypeId) {
                return Some((walker, item));
            }
            if kind == Some(UIA_DocumentControlTypeId) || depth >= 7 {
                continue;
            }
            let mut child = unsafe { walker.GetLastChildElement(&item) };
            for _ in 0..40 {
                let Ok(item) = child else { break };
                child = unsafe { walker.GetPreviousSiblingElement(&item) };
                stack.push((item, depth + 1));
            }
        }
        None
    }

    fn tab_items(
        walker: &IUIAutomationTreeWalker,
        strip: &IUIAutomationElement,
    ) -> Vec<IUIAutomationElement> {
        let mut output = Vec::new();
        let mut stack = vec![(strip.clone(), 0)];
        let mut remaining = 200;
        while let Some((item, depth)) = stack.pop() {
            if remaining == 0 || output.len() >= 80 {
                break;
            }
            remaining -= 1;
            let kind = unsafe { item.CurrentControlType() }.ok();
            if kind == Some(UIA_TabItemControlTypeId) {
                output.push(item);
                continue;
            }
            if kind == Some(UIA_DocumentControlTypeId) || depth >= 5 {
                continue;
            }
            let mut child = unsafe { walker.GetLastChildElement(&item) };
            for _ in 0..80 {
                let Ok(item) = child else {
                    break;
                };
                child = unsafe { walker.GetPreviousSiblingElement(&item) };
                stack.push((item, depth + 1));
            }
        }
        output
    }

    fn open_tabs() -> Result<Vec<OpenTab>, String> {
        let automation: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
                .map_err(|_| "Windows couldn’t access the browser’s tab strip.")?;
        let mut output = Vec::new();
        for (window_index, (hwnd, process, browser)) in windows().into_iter().enumerate() {
            let Some((walker, strip)) = tab_strip(&automation, hwnd) else {
                continue;
            };
            for (tab_index, element) in tab_items(&walker, &strip).into_iter().enumerate() {
                let Ok(name) = (unsafe { element.CurrentName() }) else {
                    continue;
                };
                let title = clean_label(&name.to_string());
                if title.is_empty() {
                    continue;
                }
                let Ok(selection) = (unsafe {
                    element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                        UIA_SelectionItemPatternId,
                    )
                }) else {
                    continue;
                };
                // Use the window and accessible name as well as the original position.
                // A changed or reordered target must be chosen again.
                let key = format!("{hwnd:x}:{process}:{tab_index}:{title}");
                let origin = format!(
                    "{browser}, window {}, tab {}",
                    window_index + 1,
                    tab_index + 1
                );
                output.push(OpenTab {
                    target: Target {
                        key,
                        title,
                        origin,
                        playing: false,
                    },
                    hwnd,
                    selection,
                });
            }
        }
        Ok(output)
    }

    pub fn tabs() -> Result<Vec<Target>, String> {
        let _apartment = Apartment::new()?;
        Ok(open_tabs()?.into_iter().map(|tab| tab.target).collect())
    }

    pub fn focus_tab(key: &str) -> Result<String, String> {
        let _apartment = Apartment::new()?;
        let tab = open_tabs()?
            .into_iter()
            .find(|tab| tab.target.key == key)
            .ok_or("That browser tab changed or closed. Ask me to find it again.")?;
        unsafe {
            if IsIconic(tab.hwnd as _) != 0 {
                ShowWindowAsync(tab.hwnd as _, SW_RESTORE);
            }
            tab.selection
                .Select()
                .map_err(|_| "The browser didn’t accept the tab selection.")?;
            SetForegroundWindow(tab.hwnd as _);
        }
        let selected =
            unsafe { tab.selection.CurrentIsSelected() }.is_ok_and(|selected| selected.as_bool());
        if !selected {
            return Ok(format!(
                "I asked the browser to select {}. The browser hasn’t confirmed the switch.",
                tab.target.title
            ));
        }
        let foreground = unsafe { GetForegroundWindow() } as usize == tab.hwnd;
        Ok(if foreground {
            format!("I switched to {}.", tab.target.label())
        } else {
            format!(
                "I selected {}. Bring that browser window forward to see it.",
                tab.target.label()
            )
        })
    }

    fn source_name(source: &str) -> &'static str {
        let id = source.to_ascii_lowercase();
        if id.contains("spotify") {
            "Spotify"
        } else if id.contains("chrome") {
            "Chrome"
        } else if id.contains("msedge") || id.contains("microsoftedge") {
            "Edge"
        } else if id.contains("firefox") {
            "Firefox"
        } else if id.contains("brave") {
            "Brave"
        } else if id.contains("netflix") {
            "Netflix"
        } else if id.contains("youtube") {
            "YouTube"
        } else {
            "Windows media"
        }
    }

    fn is_playing(session: &Session) -> bool {
        session
            .GetPlaybackInfo()
            .and_then(|info| info.PlaybackStatus())
            .is_ok_and(|status| status == Playback::Playing)
    }

    fn media_sessions() -> Result<Vec<(Target, Session)>, String> {
        let manager = Manager::RequestAsync()
            .and_then(|request| request.join())
            .map_err(|_| "Windows media sessions aren’t available.")?;
        let sessions = manager
            .GetSessions()
            .map_err(|_| "Windows couldn’t list media sessions.")?;
        let mut found = Vec::new();
        let mut occurrences = HashMap::new();
        let mut accessible_tabs = None;
        for index in 0..sessions.Size().unwrap_or(0).min(24) {
            let Ok(session) = sessions.GetAt(index) else {
                continue;
            };
            let source = session
                .SourceAppUserModelId()
                .map(|source| source.to_string())
                .unwrap_or_default();
            let info = session
                .TryGetMediaPropertiesAsync()
                .and_then(|request| request.join())
                .ok();
            let title = info
                .as_ref()
                .and_then(|info| info.Title().ok())
                .map(|value| clean_label(&value.to_string()))
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "Untitled media".into());
            let artist = info
                .as_ref()
                .and_then(|info| info.Artist().ok())
                .map(|value| clean_label(&value.to_string()))
                .unwrap_or_default();
            let app = source_name(&source);
            let mut site = entertainment_site(&title);
            if site.is_none()
                && title != "Untitled media"
                && matches!(app, "Chrome" | "Edge" | "Firefox" | "Brave")
            {
                let browser_tabs =
                    accessible_tabs.get_or_insert_with(|| open_tabs().unwrap_or_default());
                let needle = title.to_ascii_lowercase();
                let mut found_sites: Vec<_> = browser_tabs
                    .iter()
                    .filter(|tab| {
                        tab.target.origin.starts_with(app) && {
                            let name = tab.target.title.to_ascii_lowercase();
                            name.strip_prefix(&needle).is_some_and(|suffix| {
                                suffix.starts_with(" - ") || suffix.starts_with(" | ")
                            })
                        }
                    })
                    .filter_map(|tab| entertainment_site(&tab.target.title))
                    .collect();
                found_sites.sort_unstable();
                found_sites.dedup();
                if found_sites.len() == 1 {
                    site = found_sites.pop();
                }
            }
            let origin = site.map_or_else(|| app.to_owned(), |site| format!("{app} / {site}"));
            let fingerprint = format!("{source}\n{title}\n{artist}");
            let count = occurrences.entry(fingerprint.clone()).or_insert(0);
            *count += 1;
            let key = fingerprint;
            let label = if artist.is_empty() {
                title
            } else {
                format!("{title} — {artist}")
            };
            let playing = is_playing(&session);
            found.push((
                Target {
                    key,
                    title: label,
                    origin,
                    playing,
                },
                session,
            ));
        }
        // Windows exposes no stable per-tab session identifier. Never act on an
        // indistinguishable duplicate, even if the other details still match.
        for (target, _) in &mut found {
            if occurrences.get(&target.key).copied().unwrap_or(0) > 1 {
                target.origin.push_str(" · identical session");
            }
        }
        Ok(found)
    }

    pub fn media() -> Result<Vec<Target>, String> {
        let _apartment = Apartment::new()?;
        Ok(media_sessions()?
            .into_iter()
            .map(|(target, _)| target)
            .collect())
    }

    pub fn control_media(key: &str, action: Operation) -> Result<String, String> {
        let _apartment = Apartment::new()?;
        let sessions = media_sessions()?;
        let mut matches = sessions.into_iter().filter(|(target, _)| target.key == key);
        let (target, session) = matches
            .next()
            .ok_or("That media session changed. Ask me what’s playing, then try again.")?;
        if matches.next().is_some() {
            return Err("Windows reports identical media sessions. Close or stop one player, then ask me again.".into());
        }
        let (request, verb) = match action {
            Operation::Pause => (session.TryPauseAsync(), "pause"),
            Operation::Resume => (session.TryPlayAsync(), "resume"),
            Operation::Toggle => (session.TryTogglePlayPauseAsync(), "toggle playback"),
            Operation::Next => (session.TrySkipNextAsync(), "skip forward"),
            Operation::Previous => (session.TrySkipPreviousAsync(), "skip back"),
            _ => return Err("That is not a playback control.".into()),
        };
        if !request.and_then(|request| request.join()).unwrap_or(false) {
            return Ok(format!(
                "{} didn’t accept the request to {verb}.",
                target.label()
            ));
        }
        if matches!(action, Operation::Pause | Operation::Resume) {
            for _ in 0..5 {
                let state = session
                    .GetPlaybackInfo()
                    .and_then(|info| info.PlaybackStatus())
                    .ok();
                if (action == Operation::Pause && state == Some(Playback::Paused))
                    || (action == Operation::Resume && state == Some(Playback::Playing))
                {
                    return Ok(format!(
                        "{} {}.",
                        if action == Operation::Pause {
                            "Paused"
                        } else {
                            "Resumed"
                        },
                        target.label()
                    ));
                }
                thread::sleep(Duration::from_millis(55));
            }
        }
        Ok(format!(
            "{} accepted the request to {verb}.",
            target.label()
        ))
    }
}

#[cfg(windows)]
pub use windows_backend::{control_media, focus_tab, media, tabs};

#[cfg(not(windows))]
pub use unsupported::{control_media, focus_tab, media, tabs};

#[cfg(not(windows))]
mod unsupported {
    use crate::entertainment::{Operation, Target};
    const ERROR: &str = "These local entertainment controls require Windows.";
    pub fn tabs() -> Result<Vec<Target>, String> {
        Err(ERROR.into())
    }
    pub fn media() -> Result<Vec<Target>, String> {
        Err(ERROR.into())
    }
    pub fn focus_tab(_: &str) -> Result<String, String> {
        Err(ERROR.into())
    }
    pub fn control_media(_: &str, _: Operation) -> Result<String, String> {
        Err(ERROR.into())
    }
}
