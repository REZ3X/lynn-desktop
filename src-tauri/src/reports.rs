use serde::{Deserialize, Serialize};
use std::io::{Cursor, Read};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const ENDPOINT: &str = "https://growing-lynn.rejaka.id/v1/reports";
const MAX_REQUEST: usize = 31 * 1024 * 1024;
const ISSUES: &str = "https://github.com/REZ3X/lynn-desktop/issues/";

pub fn show(app: &AppHandle) -> Result<(), String> {
    let window = match app.get_webview_window("report") {
        Some(window) => window,
        None => WebviewWindowBuilder::new(app, "report", WebviewUrl::App("index.html".into()))
            .title("Report an issue · Lynn")
            .inner_size(540.0, 700.0)
            .min_inner_size(360.0, 440.0)
            .center()
            .disable_drag_drop_handler()
            .content_protected(cfg!(windows))
            .visible(false)
            .build()
            .map_err(|error| error.to_string())?,
    };
    super::show_window(&window).map_err(|error| error.to_string())
}

fn check_window(window: &WebviewWindow) -> Result<(), String> {
    if window.label() != "report" {
        return Err("Open Lynn’s issue reporter.".into());
    }
    Ok(())
}

#[derive(Serialize)]
pub struct Environment {
    version: &'static str,
    platform: String,
    provider: &'static str,
}

fn platform() -> String {
    #[cfg(target_os = "linux")]
    let os = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|contents| {
            contents.lines().find_map(|line| {
                line.strip_prefix("PRETTY_NAME=")
                    .map(|value| value.trim_matches('"').to_owned())
            })
        })
        .unwrap_or_else(|| "Linux".into());
    #[cfg(windows)]
    let os = {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd.exe")
            .args(["/C", "ver"])
            .creation_flags(0x08000000)
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .map(|value| value.trim().to_owned())
            .unwrap_or_else(|| "Windows".into())
    };
    #[cfg(not(any(windows, target_os = "linux")))]
    let os = std::env::consts::OS.to_owned();
    format!("{os} ({})", std::env::consts::ARCH)
}

#[tauri::command]
pub async fn report_environment(window: WebviewWindow) -> Result<Environment, String> {
    check_window(&window)?;
    let data = window.app_handle().path().app_local_data_dir().ok();
    tauri::async_runtime::spawn_blocking(move || Environment {
        version: env!("CARGO_PKG_VERSION"),
        platform: platform(),
        provider: data
            .as_deref()
            .map_or("Signed-out preview", crate::connection::report_provider),
    })
    .await
    .map_err(|_| "Could not read Lynn’s environment.".into())
}

#[derive(Serialize, Deserialize)]
pub struct Receipt {
    number: u64,
    url: String,
}

struct Upload {
    window: WebviewWindow,
    bytes: Cursor<Vec<u8>>,
    total: u64,
    last_progress: u64,
}

impl Read for Upload {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let count = self.bytes.read(buffer)?;
        let progress = self.bytes.position() * 100 / self.total;
        if progress != self.last_progress {
            self.last_progress = progress;
            let _ = self.window.emit("report-progress", progress);
        }
        Ok(count)
    }
}

#[tauri::command]
pub async fn report_submit(
    window: WebviewWindow,
    request: tauri::ipc::Request<'_>,
) -> Result<Receipt, String> {
    check_window(&window)?;
    // Tauri reserves Content-Type for its binary IPC transport.
    let content_type = request
        .headers()
        .get("x-lynn-report-content-type")
        .and_then(|header| header.to_str().ok())
        .filter(|value| value.starts_with("multipart/form-data;") && value.len() <= 180)
        .ok_or("Invalid report upload.")?
        .to_owned();
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("Invalid report data.".into());
    };
    if bytes.is_empty() || bytes.len() > MAX_REQUEST {
        return Err("The report exceeds the upload limit.".into());
    }
    let bytes = bytes.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let client = reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(150))
            .build()
            .map_err(|_| "Could not start the report upload.")?;
        let total = bytes.len() as u64;
        let upload = Upload {
            window,
            bytes: Cursor::new(bytes),
            total,
            last_progress: 0,
        };
        let response = client
            .post(ENDPOINT)
            .header(reqwest::header::CONTENT_TYPE, content_type)
            .body(reqwest::blocking::Body::sized(upload, total))
            .send()
            .map_err(|_| "Could not reach Lynn Grow. Your draft is saved. Retry when connected.")?;
        let status = response.status();
        if !status.is_success() {
            #[derive(Deserialize)]
            struct Failure {
                error: String,
            }
            let failure = response.take(4096);
            let message = serde_json::from_reader::<_, Failure>(failure)
                .ok()
                .filter(|failure| failure.error.len() <= 300)
                .map(|failure| failure.error)
                .unwrap_or_else(|| {
                    "Lynn Grow could not finish sending your report. Retry shortly.".into()
                });
            return Err(message);
        }
        let receipt: Receipt = serde_json::from_reader(response.take(4096))
            .map_err(|_| "The report receipt was unreadable. Retry to check its status.")?;
        if receipt.number == 0 || receipt.url != format!("{ISSUES}{}", receipt.number) {
            return Err("The report receipt did not match Lynn’s issue tracker.".into());
        }
        Ok(receipt)
    })
    .await
    .map_err(|_| "Lynn could not finish the report upload.".to_owned())?
}

#[tauri::command]
pub fn report_open(window: WebviewWindow, number: Option<u64>) -> Result<(), String> {
    check_window(&window)?;
    let url = match number {
        Some(number) if number > 0 => format!("{ISSUES}{number}"),
        Some(_) => return Err("Invalid issue number.".into()),
        None => format!("{ISSUES}new?template=bug-report.yml"),
    };
    open::that(url).map_err(|_| "Could not open the GitHub issue tracker.".into())
}
