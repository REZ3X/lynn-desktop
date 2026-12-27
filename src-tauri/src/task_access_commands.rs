use crate::mcp_extension::Configuration;
use crate::task_access::{Access, Overview};
use std::sync::Arc;
use tauri::{Manager, WebviewWindow};

pub type AccessState = Result<Arc<Access>, String>;

pub fn access(window: &WebviewWindow) -> Result<Arc<Access>, String> {
    if window.label() != "chat" {
        return Err("Open Lynn’s chat options to manage task access.".into());
    }
    window.state::<AccessState>().inner().clone()
}

#[tauri::command]
pub fn task_access_status(window: WebviewWindow) -> Result<Overview, String> {
    access(&window)?.overview()
}

#[tauri::command]
pub fn task_connector_add(
    window: WebviewWindow,
    configuration: Configuration,
) -> Result<String, String> {
    access(&window)?.add(configuration)
}

#[tauri::command]
pub async fn task_connector_connect(window: WebviewWindow, id: String) -> Result<(), String> {
    let access = access(&window)?;
    tauri::async_runtime::spawn_blocking(move || access.connect(&id))
        .await
        .map_err(|_| "Lynn’s connector worker stopped.")?
}

#[tauri::command]
pub fn task_connector_disconnect(
    window: WebviewWindow,
    id: String,
    remove: bool,
) -> Result<(), String> {
    access(&window)?.disconnect(&id, remove)
}

#[cfg(any(windows, target_os = "linux"))]
#[tauri::command]
pub async fn task_folder_pick(window: WebviewWindow, writable: bool) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;

    let access = access(&window)?;
    let dialog = window
        .dialog()
        .file()
        .set_title("Choose a folder for Lynn")
        .set_parent(&window);
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = dialog.blocking_pick_folder() else {
            return Ok(false);
        };
        let path = path.into_path().map_err(|_| "Choose a local folder.")?;
        access.grant_folder(&path, writable)?;
        Ok(true)
    })
    .await
    .map_err(|_| "Lynn’s folder picker stopped.")?
}

#[tauri::command]
pub fn task_folder_revoke(window: WebviewWindow, id: String) -> Result<(), String> {
    access(&window)?.revoke_folder(&id)
}
