use crate::agent_controller::Controller;
use crate::agent_runtime::{Action, Effect, Observation, Registry, Run, Tool};
use crate::browser_action;
use crate::entertainment::Operation;
use crate::{mcp_browser::Browser, native_app_driver::NativeAppDriver, native_entertainment};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::{Manager, WebviewWindow};

pub fn registry(window: &WebviewWindow) -> Registry {
    let mut tools = vec![Tool::LaunchApp];
    if window.state::<NativeAppDriver>().available() {
        tools.extend([Tool::FindWindows, Tool::InspectWindow, Tool::ClickWindow]);
    }
    if window.state::<Browser>().available() {
        tools.extend([Tool::SearchYoutube, Tool::PlayYoutube, Tool::FocusTab]);
    }
    if cfg!(windows) {
        tools.extend([Tool::MediaStatus, Tool::MediaControl, Tool::FocusTab]);
    }
    Registry::new(tools)
}

pub fn perform(
    window: &WebviewWindow,
    data: &Path,
    action: &Action,
    run: &mut Run,
    allowed: &impl Fn() -> bool,
    save: &mut dyn FnMut(&Run) -> Result<(), String>,
) -> Observation {
    let controller = window.state::<Controller>();
    let native = window.state::<NativeAppDriver>();
    let browser = window.state::<Browser>();
    perform_with(
        &controller,
        &native,
        &browser,
        data,
        action,
        run,
        allowed,
        save,
    )
}

pub(crate) fn perform_with(
    controller: &Controller,
    native: &NativeAppDriver,
    browser: &Browser,
    data: &Path,
    action: &Action,
    run: &mut Run,
    allowed: &impl Fn() -> bool,
    save: &mut dyn FnMut(&Run) -> Result<(), String>,
) -> Observation {
    let cancellation = controller.cancellation(&run.id);
    let approve = |run: &mut Run,
                   label: String,
                   save: &mut dyn FnMut(&Run) -> Result<(), String>|
     -> Result<bool, String> {
        if !controller.approve(run, label, allowed, save)? || !allowed() {
            return Ok(false);
        }
        run.records
            .last_mut()
            .ok_or("Task action is missing its journal claim.")?
            .dispatched = true;
        save(run)?;
        Ok(allowed())
    };
    let result: Result<Observation, String> = (|| match action {
        Action::SearchYoutube { query } => {
            if !approve(run, action.label(), save)? {
                return Ok(Observation::denied("YouTube search was not approved."));
            }
            let candidates = browser.search_candidates(data, query, cancellation.clone())?;
            if candidates.is_empty() {
                return Ok(Observation::failed(
                    "No playable YouTube results were found.",
                ));
            }
            Ok(Observation {
                effect: Effect::Verified,
                summary: format!("Found {} YouTube candidates.", candidates.len()),
                data: json!(candidates),
            })
        }
        Action::PlayYoutube { video_id } => {
            let observed = run.records.iter().any(|record| {
                record.tool == "search_youtube"
                    && record.observation.as_ref().is_some_and(|result| {
                        result
                            .data
                            .as_array()
                            .is_some_and(|items| items.iter().any(|item| item["id"] == *video_id))
                    })
            });
            let url = format!("https://www.youtube.com/watch?v={video_id}");
            if !observed
                && !run.objective.contains(&url)
                && !run
                    .objective
                    .contains(&format!("https://youtu.be/{video_id}"))
            {
                return Ok(Observation::failed(
                    "Choose a video from a current search result or a link supplied by the user.",
                ));
            }
            let Some(action) = browser_action::youtube_video(video_id) else {
                return Err("Invalid YouTube video.".into());
            };
            if !approve(run, format!("Open and play YouTube video {url}"), save)? {
                return Ok(Observation::denied("Video playback was not approved."));
            }
            let result = browser
                .task_open(data, &action, cancellation.clone())
                .ok_or("Playwright is disconnected.")??;
            Ok(if result.verified {
                Observation::verified(result.reply)
            } else {
                Observation::unverified(result.reply)
            })
        }
        Action::FindWindows { query } => {
            if !approve(run, format!("Find visible windows matching {query} and share their titles with the selected AI"), save)? {
                    return Ok(Observation::denied("Window discovery was not approved."));
                }
            let windows = native.find_windows(query, cancellation.clone())?;
            Ok(if windows.is_empty() {
                Observation::failed(format!("No visible window matched {query}."))
            } else {
                Observation {
                    effect: Effect::Verified,
                    summary: format!("Found visible windows: {}", windows.join(", ")),
                    data: json!(windows),
                }
            })
        }
        Action::InspectWindow { window: title } | Action::ClickWindow { window: title, .. } => {
            let approval = match action {
                Action::ClickWindow { control, .. } => native.prepare_click(title, control)?,
                _ => native.prepare_inspection(title)?,
            };
            let label = if matches!(action, Action::InspectWindow { .. }) {
                format!(
                    "{} and share accessible control labels with the selected AI",
                    approval.label()
                )
            } else {
                approval.label()
            };
            if !approve(run, label, save)? {
                return Ok(Observation::denied(
                    "Native window action was not approved.",
                ));
            }
            let result = native.execute_checked(&approval, cancellation.clone())?;
            Ok(
                if matches!(action, Action::ClickWindow { .. })
                    && !result.starts_with("I activated “")
                {
                    Observation::unverified(result)
                } else {
                    Observation::verified(result)
                },
            )
        }
        Action::LaunchApp { app } => {
            let target = find_application(app).ok_or(
                "I couldn't find that application in the installed app list or executable path.",
            )?;
            if !approve(
                run,
                format!("Launch {app} ({})", target.path().display()),
                save,
            )? {
                return Ok(Observation::denied("Application launch was not approved."));
            }
            if !target.path().is_file() {
                return Err("The approved application moved before launch.".into());
            }
            target.launch()?;
            let deadline = Instant::now() + Duration::from_secs(7);
            while native.available() && allowed() && Instant::now() < deadline {
                if let Ok(windows) = native.find_windows(app, cancellation.clone()) {
                    if !windows.is_empty() {
                        return Ok(Observation::verified(format!(
                            "{app} is open: {}",
                            windows.join(", ")
                        )));
                    }
                }
                std::thread::sleep(Duration::from_millis(350));
            }
            Ok(Observation::unverified(format!(
                "I requested that {app} open, but couldn't verify its window."
            )))
        }
        Action::MediaStatus { target } => {
            if !approve(run, action.label(), save)? {
                return Ok(Observation::denied("Media status was not approved."));
            }
            let target_name = target.to_lowercase();
            let matches = native_entertainment::media()?
                .into_iter()
                .filter(|candidate| {
                    target_name.is_empty()
                        || candidate.label().to_lowercase().contains(&target_name)
                })
                .map(|candidate| {
                    json!({
                        "label":candidate.label(),"playing":candidate.playing
                    })
                })
                .collect::<Vec<_>>();
            if matches.is_empty() {
                return Ok(Observation::failed("No matching media player was found."));
            }
            let labels = matches
                .iter()
                .filter_map(|item| item["label"].as_str())
                .collect::<Vec<_>>();
            Ok(Observation {
                effect: Effect::Verified,
                summary: format!("Media sessions: {}", labels.join(", ")),
                data: json!(matches),
            })
        }
        Action::MediaControl { target, operation } => {
            let mut matches = native_entertainment::media()?
                .into_iter()
                .filter(|candidate| {
                    candidate.label().eq_ignore_ascii_case(target)
                        || candidate.origin.eq_ignore_ascii_case(target)
                        || candidate.title.eq_ignore_ascii_case(target)
                });
            let candidate = matches
                .next()
                .ok_or("No exact player matches the request. Inspect media status first.")?;
            if matches.next().is_some() {
                return Err("More than one player matches. Choose an exact player label.".into());
            }
            if !approve(
                run,
                format!("{operation} media in {}", candidate.label()),
                save,
            )? {
                return Ok(Observation::denied("Media control was not approved."));
            }
            let op = match operation.as_str() {
                "pause" => Operation::Pause,
                "resume" => Operation::Resume,
                "next" => Operation::Next,
                "previous" => Operation::Previous,
                _ => return Err("Invalid media control.".into()),
            };
            let result = native_entertainment::control_media(&candidate.key, op)?;
            let verified = native_entertainment::media()
                .ok()
                .and_then(|items| items.into_iter().find(|item| item.key == candidate.key))
                .is_some_and(|item| match op {
                    Operation::Pause => !item.playing,
                    Operation::Resume => item.playing,
                    Operation::Next | Operation::Previous => item.title != candidate.title,
                    _ => false,
                });
            Ok(if verified {
                Observation::verified(result)
            } else {
                Observation::unverified(result)
            })
        }
        Action::FocusTab { title } => {
            if browser.available() {
                if !approve(run, action.label(), save)? {
                    return Ok(Observation::denied("Tab switch was not approved."));
                }
                let result = browser
                    .task_focus(data, title, cancellation.clone())
                    .ok_or("Playwright is disconnected.")??;
                return Ok(if result.verified {
                    Observation::verified(result.reply)
                } else {
                    Observation::failed(result.reply)
                });
            }
            let mut matches = native_entertainment::tabs()?
                .into_iter()
                .filter(|candidate| {
                    candidate.label().eq_ignore_ascii_case(title)
                        || candidate.title.eq_ignore_ascii_case(title)
                });
            let candidate = matches.next().ok_or("No exact tab matched.")?;
            if matches.next().is_some() {
                return Err("Multiple tabs match that title.".into());
            }
            if !approve(run, format!("Switch to {}", candidate.label()), save)? {
                return Ok(Observation::denied("Tab switch was not approved."));
            }
            Ok(Observation::unverified(native_entertainment::focus_tab(
                &candidate.key,
            )?))
        }
        Action::Plan { .. } | Action::CompleteStep { .. } | Action::Finish { .. } => {
            Err("Invalid connector action.".into())
        }
    })();
    result.unwrap_or_else(|error| {
        if run.records.last().is_some_and(|record| record.dispatched)
            && matches!(
                action,
                Action::PlayYoutube { .. }
                    | Action::LaunchApp { .. }
                    | Action::ClickWindow { .. }
                    | Action::MediaControl { .. }
                    | Action::FocusTab { .. }
            )
        {
            Observation::unverified(error)
        } else {
            Observation::failed(error)
        }
    })
}

enum Application {
    Executable(PathBuf),
    Shortcut(PathBuf),
    DesktopEntry(PathBuf),
}

impl Application {
    fn path(&self) -> &Path {
        match self {
            Self::Executable(path) | Self::Shortcut(path) | Self::DesktopEntry(path) => path,
        }
    }
    fn launch(&self) -> Result<(), String> {
        match self {
            Self::Executable(path) => std::process::Command::new(path)
                .spawn()
                .map(|_| ())
                .map_err(|_| "The application could not start.".into()),
            Self::Shortcut(path) => {
                open::that(path).map_err(|_| "The application shortcut could not open.".into())
            }
            Self::DesktopEntry(path) => std::process::Command::new("gio")
                .arg("launch")
                .arg(path)
                .spawn()
                .map(|_| ())
                .map_err(|_| "The desktop entry could not launch.".into()),
        }
    }
}

fn find_application(app: &str) -> Option<Application> {
    if app.is_empty()
        || !app
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
    {
        return None;
    }
    let name = app.to_lowercase();
    if cfg!(target_os = "linux") {
        let mut roots = vec![
            PathBuf::from("/usr/share/applications"),
            PathBuf::from("/usr/local/share/applications"),
        ];
        if let Some(data) = std::env::var_os("XDG_DATA_HOME") {
            roots.push(PathBuf::from(data).join("applications"));
        } else if let Some(home) = std::env::var_os("HOME") {
            roots.push(PathBuf::from(home).join(".local/share/applications"));
        }
        for root in roots {
            let Ok(entries) = std::fs::read_dir(root) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_none_or(|ext| ext != "desktop") {
                    continue;
                }
                let Ok(contents) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let section = contents.split("\n[").next().unwrap_or_default();
                if section.lines().any(|line| {
                    line.strip_prefix("Name=")
                        .is_some_and(|label| label.eq_ignore_ascii_case(app))
                }) || path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .is_some_and(|stem| stem.eq_ignore_ascii_case(app))
                {
                    if let Ok(path) = path.canonicalize() {
                        return Some(Application::DesktopEntry(path));
                    }
                }
            }
        }
    }
    if cfg!(windows) {
        for variable in ["APPDATA", "ProgramData"] {
            if let Some(root) = std::env::var_os(variable) {
                let programs = PathBuf::from(root).join("Microsoft/Windows/Start Menu/Programs");
                if let Some(path) = find_shortcut(&programs, app, 3) {
                    return Some(Application::Shortcut(path));
                }
            }
        }
    }
    let filename = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name
    };
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .find_map(|dir| {
            let path = dir.join(&filename).canonicalize().ok()?;
            path.is_file().then_some(Application::Executable(path))
        })
}

fn find_shortcut(dir: &Path, app: &str, depth: u32) -> Option<PathBuf> {
    if depth == 0 {
        return None;
    }
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
            && path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(|stem| stem.eq_ignore_ascii_case(app))
        {
            return path.canonicalize().ok();
        }
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            if let Some(found) = find_shortcut(&path, app, depth - 1) {
                return Some(found);
            }
        }
    }
    None
}
