# Desktop updates

Lynn checks the stable release channel at startup, every six hours while running, and through **Check for updates** in the tray. Background checks announce a new version once per session. Choosing an available update in the tray opens a scrollable changelog with the installed and available versions. Users can choose **Later** or **Download and restart**. Failed checks leave the local companion usable. Windows uses the standard NSIS installer, while Linux replaces its AppImage. Users who run a copy from a read-only location can download a new copy manually.

The update endpoint is `https://growing-lynn.rejaka.id/v1/check/stable/{{target}}-{{arch}}/{{current_version}}`. Lynn Grow reads published GitHub releases and selects signed packages. Tauri checks the package signature against the embedded public key and requires the signed version to match the response. [Tauri updater](https://v2.tauri.app/plugin/updater/)

## Release preparation

The tag workflow uses `tauri.update.conf.json` to generate `.sig` files for all three release packages. Configure the `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` GitHub Actions secrets from the protected local key material before a future tagged build. Keep a secure backup of the key and password. The public key in `tauri.conf.json` must match that key; losing it would prevent signing future updates for existing installs.

The first version that includes the updater needs a manual installation. The installed version, API metadata and package signatures must agree. Routine updates reuse the existing application data and identity.

## Local verification

The updater passed a signed HTTPS discovery, download and replacement test against the Lynn Grow fixture. A disposable Linux AppImage also checked for an update on startup, showed it in the tray, downloaded and installed a signed candidate after confirmation, and restarted in an isolated X11 session. Its saved roaming preference survived the upgrade. The Windows x64 cross-compilation passed. A manual Windows installation and tests with existing AI credentials and conversation history are still part of release validation.
