# Lynn

**Lynn is an Entertainment Harness Research Project by [REZ3X](https://github.com/REZ3X).** It explores how an animated desktop companion can join you while you watch, listen, or work. Lynn moves around your desktop, chats through ChatGPT or Gemini, and can take small entertainment actions when you ask.

[Download Lynn](https://github.com/REZ3X/lynn-desktop/releases) · [Guide and releases](https://lynn.rejaka.id/) · [Development](docs/development.md) · [0.2.x agent harness roadmap](docs/harness-0.2.md)

## Install and meet Lynn

Download the Windows x64 setup from Releases and run it. Setup installs for the current Windows user and downloads Microsoft Edge WebView2 if needed. Choose the larger Windows offline setup to install without an internet connection. Open **Lynn** from Start. Windows may show a publisher warning during setup.

Starting with v0.1.24, Lynn can check for and install signed updates through **Check for updates** in the tray. She also checks on startup and every six hours while running. Install v0.1.24 manually if you are using an earlier version. [Desktop updates](docs/updates.md)

Choose **Preview Lynn on desktop** to see her move and react to your taps without an account. The signed-out avatar stays quiet and its drawer stays closed. Use the tray menu’s **Connect AI** item to reopen the wizard.

Choose an eligible ChatGPT Plus or Pro account, or create a Gemini authorization key in Google AI Studio. Gemini can also use standard keys restricted to the Gemini API while Google accepts them. Add a second connection and switch under **Options → Active AI**. Each connection has its own local chat and saved note.

If you hit the active provider’s usage limit while sending a message or attachment, Lynn explains it in chat. Gemini uses the quota and billing tied to your key. Google may use unpaid API inputs to improve its products. [OpenAI sign-in eligibility](https://developers.openai.com/siwc/quickstart) · [Gemini API keys](https://ai.google.dev/gemini-api/docs/api-key) · [Gemini API terms](https://ai.google.dev/gemini-api/terms)

The Linux x64 AppImage preview needs an X11-capable desktop with standard OpenGL, EGL and Wayland client libraries. Mark it executable and run it. If FUSE is unavailable, run the AppImage with `--appimage-extract-and-run`. Install `libsecret-tools` and use a desktop with an unlocked Secret Service keyring to save AI credentials. Windows provides native window perching, media controls, and live screen sharing.

On Linux, Lynn avoids DMA-BUF imports for the transparent avatar window. It uses WebKitGTK’s shared-memory compositor on 2.54 and newer and disables the DMA-BUF renderer on earlier versions. Explicit WebKitGTK renderer settings and the NVIDIA explicit-sync override take precedence. [Tauri Linux graphics guidance](https://tauri.app/develop/debug/linux-graphics/)

## What you can do

- **Move with Lynn.** Click her to open chat, right-click to open Options, or drag and release her. If held too long, Lynn squirms and slips free. She can wander, climb and perch on windows, recover when a perch disappears, and react to your replies. Choose **Come here, Lynn** in the tray and move your pointer to call her nearby. The tray also offers **Quiet mode**, **Pause roaming**, visibility, and **Quit**.
- **Give Lynn a task.** Choose **Task** in chat to ask her to plan and work through a goal. Follow her progress, approve individual actions, pause, resume or stop the task. [Task mode](docs/agent-tasks.md)
- **Connect tools and folders.** Open **Chat Options → Task access** to connect a local MCP server or choose a folder. Review each connector call and approve file reads or writes as needed. [Set up Task access](docs/agent-tasks.md#custom-connectors-and-folders)
- **Report an issue.** Open the tray reporter, review a text report and submit it to GitHub. Use the GitHub form for screenshots or recordings. [Issue reporting](docs/report-issues.md)
- **Chat and attach files.** Lynn can start a conversation herself. Click her speech bubble to open the drawer and reply. Attach PNG, JPEG, WebP, PDF, UTF-8 text, or subtitle files. Short MP4 and WebM clips are read as sampled still frames. You can edit a saved note for Lynn and clear the local conversation from Options.
- **Share what you’re watching on Windows.** Under **Options → Screen sharing**, choose a window or a display. Pick a display when you want to move between apps. Ask “What is this video?” and then “What about now?” to get a fresh view. Quiet mode pauses sharing. Stop sharing from chat or the tray.
- **Control entertainment.** Ask “What’s playing?”, “Pause Spotify”, “List entertainment tabs”, or “Switch to my YouTube tab”. If several tabs or players match, Lynn asks you to choose. You can also open or search YouTube, Netflix, Spotify, and Twitch in your browser. Page opening and playback are reported separately.

Chat and saved notes live on your device. The selected provider processes recent text context and the attachments you send. Windows display snapshots sent to the AI mask Lynn and her visible controls. Ordinary screenshots can still show them. Lynn keeps sharing snapshots out of local chat storage. [Data and tools](docs/architecture.md)

The optional browser pilot lets Lynn find and play YouTube videos in approved tabs in your Chrome or Edge profile, or in a dedicated Chromium profile. [Browser setup](docs/playwright-browser.md)

The optional native app driver lets Lynn inspect and click accessible controls in a window you approve. [Native app setup](docs/native-app-control.md)

## Lynn in action

![Lynn sits on the title bar of a Notes window](docs/previews/lynn-perches.png)

*Staged preview of Lynn perching on a window. Her positioning is still being refined in the desktop app.*

![A cursor lifts Lynn to the right edge of the screen, where she climbs up and back down](docs/previews/lynn-screen-edge-loop.gif)

*Choreographed preview of a pickup and screen-edge climb. The loop shows the motion we’re aiming for as we refine the app’s movement.*

![Lynn stands beside her chat drawer with a short example conversation](docs/previews/lynn-chats.png)

*Staged preview of Lynn’s chat drawer with a sample conversation. The layout may differ in the current build.*

## Report a problem or ask a question

Lynn is an open-source research project. The maintainers handle development, and the project is keeping pull requests to invited collaborators for now. Bug reports, questions, and feedback are welcome. [Report a bug](https://github.com/REZ3X/lynn-desktop/issues/new/choose) · [Discussions](https://github.com/REZ3X/lynn-desktop/discussions) · [Contribution policy](CONTRIBUTING.md)

## Build from source

On Windows, install Node.js 24, Rust, the MSVC C++ build tools, and WebView2. Run:

```sh
npm ci
npm run tauri dev
```

Run `npm test` for movement tests and `cargo test --locked --manifest-path src-tauri/Cargo.toml` for Rust tests on Windows. Run `npm run tauri build -- --bundles nsis` for a setup executable under `src-tauri/target/release/bundle/nsis/`. [Tauri Windows prerequisites](https://v2.tauri.app/start/prerequisites/#windows)

On Linux, install the Tauri Linux prerequisites and run `npm run tauri build -- --bundles appimage`. GitHub Actions builds the x64 AppImage and both Windows installers with Cua Driver. To reproduce those packages, run `python scripts/stage-cua-driver.py windows` or `python3 scripts/stage-cua-driver.py linux`, then add `--config src-tauri/tauri.distribution.conf.json` to the Tauri build command. For the offline Windows installer, also add `--config src-tauri/tauri.windows-offline.conf.json`. [Tauri Linux prerequisites](https://v2.tauri.app/start/prerequisites/#linux) · [AppImage packaging](https://v2.tauri.app/distribute/appimage/)

For the browser-only avatar preview, run `npm run dev`. For local MCP clients, launch the installed `lynn-desktop.exe` with `--entertainment-mcp` over stdio. The optional `--chrome-research-port <port>` connects the MCP tab tools to an explicitly enabled local Chrome research session. The desktop chat can use the Windows controls directly. [Development and acceptance checks](docs/development.md)

## License

Lynn’s source code is available under the [MIT License](LICENSE). The bundled avatar is available under CC0. [Avatar credits](src/assets/README.md)
