# Development plan

The prototype implements a Windows overlay with the supplied VRM and a Sign in with ChatGPT connection check that can restore a saved session. Use the [prototype instructions](../README.md) to exercise both dependencies on the target platform. The milestone stays open until the native and live-account evidence below is available.

## 1. Prove the two dependencies

- Render the intended VRM in a transparent Tauri window on Windows. Walk and perch using a real application window, and recover when it moves, closes or switches displays. Confirm ordinary clicks reach the app below and the tray can restore interaction.
- Use the documented local sign-in flow with an eligible test account and stream a text reply. Verify reopening, sign-out and one failed or declined connection. Record the observed plan and tooling limits without collecting credentials or private chat contents.

**Exit evidence.** A native recording of the overlay behavior and a brief, redacted report of the sign-in and inference results. Mark any behavior tested with mocks separately.

**Current evidence.** The first Windows laptop run showed the overlay and exposed taskbar overlap. The updated preview keeps rest and throw positions in the monitor work area and adds drag and release momentum. Chromium renders the supplied VRM, and movement fixtures cover taskbar bounds, negative monitor coordinates, foreground-window changes and reduced motion. The Windows x64 preview and the credential-store test binary link on Linux. A Windows retest of positioning, click-through and drag, the Windows credential-store test, and an eligible account’s live sign-in, reply and recovery checks are pending.

## 2. Build the first end-to-end experience

- Connect the wizard to the tray and overlay. Add the window perch, movement controls and quiet mode. Keep the avatar usable through network failures after a successful setup.
- Connect one local conversation to streamed text, the avatar bubble and persisted history. Add memory controls and recovery for interrupted replies.
- Add user-requested browser opening through the native action registry. Test rejected destinations, duplicate tool events and browser launch errors.

**In progress.** First launch opens sign-in. A saved connection opens Lynn directly on the desktop, and the tray exposes Chat, Quiet mode, Pause roaming, visibility and Quit. Quiet mode keeps Lynn in place while direct interactions remain available. The two movement settings persist independently. The preview also streams chat replies, shows a short completed reply above Lynn, and saves turns and user-written memory by account. Direct requests can open supported YouTube and Netflix links through the native action registry. Tests cover preference persistence, memory and chat isolation, rejected URLs and duplicate browser requests. Startup, tray behavior, browser handoff and live replies still need a Windows run.

**Exit evidence.** From a clean install, a new user can connect, see Lynn, chat, open a supported site, quit and reopen into the same local conversation. The native overlay stays usable over a document or video.

## 3. Prepare the first public build

- Keep asset origins and license terms current. Lynn’s source code uses the [MIT License](../LICENSE).
- Exercise fresh and existing installs, keyboard navigation, display scaling changes, sleep and resume, full-screen apps and the normal hide and quit paths on Windows. Observe idle resource use and fix regressions that interfere with everyday use.
- Test the installer on a clean Windows environment and record which scenarios still need real-device or live-account verification.

The display preview yields to fullscreen and restores the tray-selected visibility afterward. Movement fixtures cover off-screen recovery after a monitor or scaling change, including while roaming is paused. The browser can verify render suspension while the overlay is hidden. Native fullscreen detection, sleep/resume and resource use still need measurements on Windows.

The Windows setup preview uses Tauri’s per-user installer. The package can be checked for the exact current app, Windows x64 WebView2 loader, bundled avatar and avatar credits. Its generated setup includes Start menu integration and an uninstaller with optional app-data deletion. A Windows run still needs to verify clean install, reinstall with retained data, uninstall and any missing WebView2 setup. The installer is an unsigned preview.

The 0.1.3 preview adds a side-mounted conversation and reply, a climb to raised window perches, alternate seats on wide windows, and clearance for the expanded Windows tray. Desktop geometry fixtures and a Chromium run with mock chat exercise the flow. Layering and the movement onto real application windows still need a Windows retest. The installers use the same app identifier for in-place upgrades.

The 0.1.4 preview gives Lynn a ground approach before the climb and ties her steps to travel distance. The overlay restores its topmost order after the Windows tray flyout closes. The movement fixtures cover the approach, ascent, descent and behavior when a movement frame stalls.

The 0.1.5 preview shrinks the floating chat when a small work area or the expanded tray leaves too little room for its normal size. Geometry fixtures cover both that case and recovery to the regular size at higher display scaling.

The 0.1.6 preview restores connection and conversation commands in the floating chat. The transcript and composer stay in the chat view during sign-in or reconnect. The avatar now rests between routes, follows a nearby pointer with her head, and can approach and climb a display edge. A hold changes her pose before release, and a drop or throw can land on a visible window or catch a display edge. The browser and movement fixtures do not replace a Windows check of the real hit targets, window visibility and motion timing.

The 0.1.7 preview separates each walking step into planted contact and a lifted swing. A movement fixture reconstructs the ankle position from the leg angles and confirms that horizontal travel cancels foot motion during contact in both directions.

The 0.1.8 preview anchors the held pose to the point on Lynn picked up by the pointer. Her sway follows the drag while the grip stays in place.

The 0.1.9 preview uses separate stair poses for going up and down. A missing perch triggers a brief startled pose and a drop onto a lower exposed window or the desktop. The clickable reply bubble prefers a position above Lynn. Local app-aware remarks and model-selected expressions share the bubble and avatar. Scheduled window-image analysis still needs a consented capture session.

The 0.1.10 preview adds an account-bound window sharing session and image attachments in chat. The chat shows direct YouTube and Netflix actions. Browser checks can exercise attachment removal and sending, explicit window selection and stopping. On Windows, verify a real capture with an eligible account, switching away from the selected app, closing it and stopping during an in-flight request.

After the first release, prototype one explicitly shared screenshot turn before considering background watch sessions or browser playback controls.
