# Native app control

Lynn can inspect accessible controls, click, type, use keyboard shortcuts, scroll, focus and move or resize a native window you approve. She can also pause VLC and check whether playback paused. Native app control uses Cua Driver locally. Playwright still handles the browser pilot.

## Enable native app control

The Windows installers and Linux AppImage bundle Cua Driver 0.73.7. Open Lynn normally and approve an action in chat when you want her to use a native window. On Linux, the target window needs X11 or XWayland and a working AT-SPI accessibility session. [Cua Driver 0.73.7](https://github.com/trycua/cua/releases/tag/cua-driver-rs-v0.73.7)

For development builds or a separate Cua installation, quit and relaunch Lynn with its path. Lynn checks the driver version before sending any desktop request. [Cua Driver setup](https://cua.ai/docs/cua-driver/quickstart)

**Linux**

```bash
./Lynn-linux-x64.AppImage --native-app-driver /path/to/cua-driver
```

**Windows PowerShell**

```powershell
& "C:/path/to/lynn-desktop.exe" --native-app-driver "C:/path/to/cua-driver.exe"
```

You can append the browser options to enable Playwright in the same run. [Browser setup](playwright-browser.md)

## Approve a window action

- **“Inspect controls in Calculator.”** After approval, Lynn lists accessible controls and exposed visible text.
- **“Click Clear in Calculator.”** Use the exact accessible label from the list. Confirm the named control and window in the chat.
- **Task mode:** Ask Lynn to enter ordinary text into an identified field, scroll a named list, or bring a specific application window forward. Confirm the requested action and target.
- **“Pause VLC.”** Start playing media in one VLC window, then approve the pause request.

Use a more specific window title if several windows match. Individual approval requests expire after two minutes. In Task mode, you can explicitly allow repeated reads of one exact window for five minutes. Every input or window-management action requires its own approval. Choose **Cancel** to dismiss it, or **Disconnect native app control** in the tray to turn off the driver for the session. Screen sharing is independent of window control.

Lynn lists window titles locally to match your request. After approval she checks the process and window again. Cua Driver receives permission for that window ID and reads its accessibility tree without a screenshot. If a click was sent and the effect is uncertain, Lynn reports it as unverified.

## Verification

The general window test uses two Qt windows in one process. It verifies that Cua Driver refuses the sibling window, that preparing an approval leaves the **Apply** button untouched, and that executing the approved action clicks it. With PyQt5 installed, open the fixture in one terminal in your desktop session. Choose a path for the click marker that does not exist yet.

```sh
python3 scripts/native-window-smoke.py /tmp/lynn-smoke-clicked
```

In a second terminal, point the test at Cua Driver and the same marker path.

```sh
export LYNN_TEST_CUA_DRIVER=/path/to/cua-driver
export LYNN_TEST_NATIVE_EFFECT=/tmp/lynn-smoke-clicked
cargo test --locked --manifest-path src-tauri/Cargo.toml real_driver_inspects_and_clicks_an_approved_window -- --ignored
```

For VLC, set `LYNN_TEST_VLC` to the VLC executable and start a clip playing before running `cargo test --locked --manifest-path src-tauri/Cargo.toml real_cua_driver_pauses_vlc -- --ignored`. This checks pause, the already-paused response, and disconnect.

Live Qt and VLC tests passed on Linux X11 and Sway XWayland. The Windows preview compiled and still needs a live desktop run.
