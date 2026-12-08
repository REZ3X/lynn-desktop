# Lynn

**Lynn is an Entertainment Harness Research Project by [REZ3X](https://github.com/REZ3X).** It explores how an animated Windows desktop companion can join you while you watch, listen, or work. Lynn moves around your desktop, chats through Sign in with ChatGPT, and can take small entertainment actions when you ask.

[Download for Windows](https://github.com/REZ3X/lynn-desktop/releases) · [Guide and releases](https://lynn.rejaka.id/) · [Development](docs/development.md)

## Install and meet Lynn

Download the Windows x64 setup from Releases and run it. Setup installs for the current Windows user and offers to install Microsoft Edge WebView2 if needed. Open **Lynn** from Start. The current preview is unsigned.

Choose **Preview Lynn on desktop** to see her move, perch, and react to your taps without an account. The signed-out avatar stays quiet and its drawer stays closed. Use the tray icon to reopen the wizard and connect ChatGPT.

Lynn's AI features use an eligible ChatGPT Plus or Pro account and that plan’s allowance. Available models determine support for images, PDFs, and shared screen views. Playback and tab controls run on Windows after sign-in, with support depending on your player and browser. [OpenAI sign-in eligibility](https://developers.openai.com/siwc/quickstart)

## What you can do

- **Move with Lynn.** Click her to open chat, right-click to open Options, or drag and release her. Lynn can wander, climb and perch on windows, recover when a perch disappears, and react to your replies. The tray offers **Quiet mode**, **Pause roaming**, visibility, and **Quit**.
- **Chat and attach files.** Lynn can start a conversation herself. Click her speech bubble to open the drawer and reply. Attach PNG, JPEG, WebP, PDF, UTF-8 text, or subtitle files. Short MP4 and WebM clips are read as sampled still frames. You can edit a saved note for Lynn and clear the local conversation from Options.
- **Share what you’re watching.** Under **Options → Screen sharing**, choose a window or an entire display. Then ask “What is this video?” or select the screen icon to include a current still. Quiet mode pauses sharing. Stop sharing whenever you want from chat or the tray.
- **Control entertainment.** Ask “What’s playing?”, “Pause Spotify”, “List entertainment tabs”, or “Switch to my YouTube tab”. If several tabs or players match, Lynn asks you to choose. You can also open or search YouTube, Netflix, Spotify, and Twitch in your browser. Page opening and playback are reported separately.

Chat and saved notes live on your device. ChatGPT processes the text and attachments you send, including screen snapshots from a sharing session you start. Lynn keeps those snapshots out of local chat storage. [Data and tools](docs/architecture.md)

## Build from source

On Windows, install Node.js 24, Rust, the MSVC C++ build tools, and WebView2. Run:

```sh
npm ci
npm run tauri dev
```

Run `npm test` for movement tests and `cargo test --locked --manifest-path src-tauri/Cargo.toml` for Rust tests on Windows. Run `npm run tauri build -- --bundles nsis` for a setup executable under `src-tauri/target/release/bundle/nsis/`. [Tauri Windows prerequisites](https://v2.tauri.app/start/prerequisites/#windows)

For the browser-only avatar preview, run `npm run dev`. For local MCP clients, launch the installed `lynn-desktop.exe` with `--entertainment-mcp` over stdio. The optional `--chrome-research-port <port>` connects the MCP tab tools to an explicitly enabled local Chrome research session. The desktop chat can use the Windows controls directly. [Development and acceptance checks](docs/development.md)

## License

Lynn’s source code is available under the [MIT License](LICENSE). The bundled avatar is available under CC0. [Avatar credits](src/assets/README.md)
