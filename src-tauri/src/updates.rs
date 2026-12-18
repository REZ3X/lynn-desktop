use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{menu::MenuItem, AppHandle, Manager, Wry};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::UpdaterExt;

const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);

#[derive(Default)]
struct UpdateState {
    checking: AtomicBool,
    notified_version: Mutex<Option<String>>,
}

pub fn start(app: &AppHandle, item: MenuItem<Wry>) {
    app.manage(UpdateState::default());
    use tauri::utils::{config::BundleType, platform::bundle_type};
    #[cfg(windows)]
    let supported = matches!(bundle_type(), Some(BundleType::Nsis));
    #[cfg(target_os = "linux")]
    let supported =
        matches!(bundle_type(), Some(BundleType::AppImage)) && app.env().appimage.is_some();
    if !supported {
        let _ = item.set_text("Updates require a packaged Lynn build");
        let _ = item.set_enabled(false);
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || loop {
        check(app.clone(), item.clone(), false);
        std::thread::sleep(CHECK_INTERVAL);
    });
}

pub fn check(app: AppHandle, item: MenuItem<Wry>, manual: bool) {
    if app
        .state::<UpdateState>()
        .checking
        .swap(true, Ordering::AcqRel)
    {
        return;
    }
    let _ = item.set_enabled(false);
    let _ = item.set_text("Checking for updates…");
    tauri::async_runtime::spawn(async move {
        let result = run_check(&app, &item, manual).await;
        if let Err(error) = result {
            eprintln!("Lynn update: {error}");
            let _ = item.set_text("Check for updates");
            if manual {
                app.dialog()
                    .message("Lynn couldn’t complete the update. You can retry from the tray or download the latest version from lynn.rejaka.id.")
                    .title("Lynn update")
                    .show(|_| {});
            }
        }
        app.state::<UpdateState>()
            .checking
            .store(false, Ordering::Release);
        let _ = item.set_enabled(true);
    });
}

async fn run_check(app: &AppHandle, item: &MenuItem<Wry>, manual: bool) -> Result<(), String> {
    let update = app
        .updater_builder()
        .timeout(CHECK_TIMEOUT)
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())?;
    let Some(mut update) = update else {
        let _ = item.set_text("Check for updates");
        if manual {
            app.dialog()
                .message("You have the latest version of Lynn.")
                .title("Lynn update")
                .show(|_| {});
        }
        return Ok(());
    };
    if update.download_url.scheme() != "https" {
        return Err("The update package requires HTTPS.".into());
    }
    let version = update.version.to_string();
    let _ = item.set_text(format!("Update available ({version})"));
    if !manual {
        let state = app.state::<UpdateState>();
        if let Ok(mut notified) = state.notified_version.lock() {
            if notified.as_deref() != Some(&version) {
                *notified = Some(version.clone());
                let _ = app
                    .notification()
                    .builder()
                    .title("A new Lynn update is ready")
                    .body(format!(
                        "Version {version} is available from Lynn’s tray menu."
                    ))
                    .show();
            }
        }
        return Ok(());
    }

    let dialog = app
        .dialog()
        .message(format!(
            "Lynn {version} is available. Download the update and restart Lynn?"
        ))
        .title("Lynn update")
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Download and restart".into(),
            "Later".into(),
        ));
    let confirmed = tauri::async_runtime::spawn_blocking(move || dialog.blocking_show())
        .await
        .map_err(|e| e.to_string())?;
    if !confirmed {
        return Ok(());
    }

    let _ = item.set_text("Downloading update…");
    update.timeout = Some(DOWNLOAD_TIMEOUT);
    let mut received = 0u64;
    let mut last_percent = 0;
    let package = update
        .download(
            |chunk, total| {
                received += chunk as u64;
                if let Some(total) = total.filter(|&size| size > 0) {
                    let percent = (received.saturating_mul(100) / total).min(100);
                    if percent >= last_percent + 5 {
                        last_percent = percent;
                        let _ = item.set_text(format!("Downloading update… {percent}%"));
                    }
                }
            },
            || {
                let _ = item.set_text("Verifying update…");
            },
        )
        .await
        .map_err(|e| e.to_string())?;

    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        handle.state::<crate::mcp_browser::Browser>().disconnect();
        handle
            .state::<crate::native_app_driver::NativeAppDriver>()
            .disconnect();
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::window_sharing::stop(app);
    let _ = item.set_text("Installing update…");
    update.install(package).map_err(|e| e.to_string())?;
    #[cfg(target_os = "linux")]
    app.restart();
    #[allow(unreachable_code)]
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tauri_plugin_updater::UpdaterExt;

    // Generated using a throwaway key and `tauri signer sign --app-version 2.0.0`.
    const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDkyRUQxODg3RTYyOTBCOUQKUldTZEN5bm1oeGp0a3U4cUxqaWlZTExRSlVzUjcvSkFvVHhQVFkwbzc0MXNFNWNMazVtNHFjM0YK";
    const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVTZEN5bm1oeGp0a2xQZmRFN0FiNnhxUzg4U2lhRXd1OW1CTkczQ2hnUXZ3dVpENE9zcU10S3Y0bXU4endxZjhBcDk2M1FwSmhlTDJYLzFPYW5tUnN2NGlHdU5TOE14Y3dJPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk3NTY1MTAxCWZpbGU6cGFja2FnZS5BcHBJbWFnZQl2ZXJzaW9uOjIuMC4wCnR5UW1PQ3d2OExTa0FQaEJCMVhNV3pYb3FWODgwZUhBMlBYOW9TQjVvTjhLSmpWejRBQ1VCMk5KODY1aWJOejJ0WXJWTithck1Od21CWU9xK05sb0RnPT0K";
    const PACKAGE: &[u8] =
        b"\x7fELF Lynn updater test package with enough bytes for the format check";

    fn test_updater(installed: &std::path::Path, endpoint: &str) -> tauri_plugin_updater::Updater {
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        context.config_mut().plugins.0.insert(
            "updater".into(),
            json!({
                "pubkey": KEY,
                "requireSignedVersion": true,
                "endpoints": [endpoint]
            }),
        );
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(context)
            .unwrap();
        app.updater_builder()
            .executable_path(installed)
            .build()
            .unwrap()
    }

    #[test]
    fn update_requires_the_signed_bytes_and_announced_version() {
        let dir = tempfile::tempdir().unwrap();
        let installed = dir.path().join("Lynn.AppImage");
        std::fs::write(&installed, b"old package").unwrap();
        let updater = test_updater(&installed, "https://example.invalid/v1/check");
        let manifest = |version| json!({ "version": version, "url": "https://example.invalid/Lynn.AppImage", "signature": SIGNATURE });
        let update = updater.restore_update(manifest("2.0.0")).unwrap().unwrap();
        update.verify(PACKAGE).unwrap();
        assert!(update.verify(b"changed bytes").is_err());
        let mislabeled = updater.restore_update(manifest("2.0.1")).unwrap().unwrap();
        assert!(mislabeled.verify(PACKAGE).is_err());
        assert!(updater.restore_update(manifest("0.0.0")).unwrap().is_none());
        #[cfg(target_os = "linux")]
        {
            assert!(update.install(b"changed bytes").is_err());
            assert_eq!(std::fs::read(&installed).unwrap(), b"old package");
            update.install(PACKAGE).unwrap();
            assert_eq!(std::fs::read(&installed).unwrap(), PACKAGE);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires a local TLS Lynn Grow test fixture"]
    fn local_api_download_and_install() {
        let endpoint = std::env::var("LYNN_GROW_TEST_ENDPOINT").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let installed = dir.path().join("Lynn.AppImage");
        std::fs::write(&installed, b"old package").unwrap();
        let updater = test_updater(&installed, &endpoint);
        tauri::async_runtime::block_on(async {
            let update = updater.check().await.unwrap().unwrap();
            assert_eq!(update.version, "2.0.0");
            let bytes = update.download(|_, _| {}, || {}).await.unwrap();
            assert_eq!(bytes, PACKAGE);
            update.install(bytes).unwrap();
        });
        assert_eq!(std::fs::read(&installed).unwrap(), PACKAGE);
    }
}
