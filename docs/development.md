# Desktop architecture

The [desktop overlay and harness implementation guide](harness-implementation.md) maps the proposed Linux overlay fix, action routing, and local MCP integration to their source files and acceptance checks.

## Process boundaries

Bundle Tauri 2 and Rust with a React UI, Tailwind CSS 4 and Three.js with `three-vrm`. Keep the local backend in the native Tauri process. Use Tauri commands and events for the webview boundary. The overlay renders Lynn. Separate windows anchor the focusable chat and click-through reply beside her. The wizard and chat take focus only when opened. Rust owns OS window interaction, browser launches, the database and authentication. The desktop app talks directly to OpenAI for inference. Browser navigation uses the user’s own browser and connection. [Tauri window API](https://v2.tauri.app/reference/javascript/api/namespacewindow/)

Use normal application rectangles and monitor work areas on Windows. Keep movement within the avatar’s display, with a different display selected when the user drags her there. The desktop chat resolves direct playback and tab requests locally. Windows media sessions supply playback status and targeted controls. Windows UI Automation reads the tab strip and selects a matched tab without interacting with the webpage. The current account can keep one pending choice for two minutes. Ambiguous and unverified matches ask for confirmation, and the selected target is checked again before acting. Local tool results stay in the local chat. They are excluded from later model context. [Windows media sessions](https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssessionmanager) · [Windows UI Automation](https://learn.microsoft.com/en-us/windows/win32/winauto/entry-uiauto-win32)

A local MCP client can start the same executable in stdio mode to use the same controls. The optional Chrome research configuration accepts a numeric loopback port. It lists and selects entertainment tabs in that Chrome session, with redirects disabled and current target identity checked before activation. Windows remains responsible for media commands. [MCP transports](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports) · [Chrome DevTools Protocol](https://chromedevtools.github.io/devtools-protocol/)

Keep window geometry separate from movement decisions so roam and perch logic can run with fixtures. Refresh the topmost layer without taking focus as the foreground changes. Leave clearance for the expanded Windows tray and yield to fullscreen. Paused placement can recover into the nearest remaining work area after display or scaling changes. Hidden overlays release the WebGL renderer after a short grace period. Snipping Tool and transient fullscreen overlays do not trigger the fullscreen hide rule. The chat and reply windows remain visible below the active Snipping Tool overlay, so Windows screenshots can still include them. Transparent space passes clicks to the application below, and the tray remains available. [Win32 window features](https://learn.microsoft.com/en-us/windows/win32/winmsg/window-features)

The floating chat can check and recover a connection. Conversation, memory and replies are scoped to that window. While Lynn is held, falling or standing on a landed ledge, the native side can return visible window bounds in stacking order. The movement simulation uses those bounds to find exposed landing surfaces. Nearby pointer position drives gaze locally while Lynn is visible.

## OpenAI connection

Use the documented open-source Sign in with ChatGPT flow. Open the system browser and use a short-lived loopback callback with PKCE, state and nonce. Persist the installation identifier and issued client registration as documented. Keep credentials in the OS credential store, validate the returned identity and plan-usage permission, and refresh credentials in the native process. React receives status and user-facing errors. The local browser callback confirms the browser step, keeps credentials out of the page and removes the query string from the address bar. Confirm the supported integration against current docs when implementing it. [Registration and sign-in](https://developers.openai.com/siwc/token-sharing-open-source/sign-in) · [Accounts and sessions](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions)

Stream from the documented Responses API with `store: false` and `stream: true` on the HTTP path. Assemble the necessary conversation context from local data. Use model discovery and handle eligible plans, denied permission, revocation, expired sessions, usage limits and transient outages separately. Retry only recoverable operations. Keep routine movement and attention cues local. Any future background inference requires its own express opt-in. [Preview limitations](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations) · [Error handling](https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery) · [SIWC terms](https://openai.com/policies/sign-in-with-chatgpt-terms/)

## Local data

Use SQLite for the conversation, user-approved memory and settings. Put saved media under the app’s data directory. Associate conversation context with the connected account and workspace so switching identities cannot send the previous user’s history to OpenAI. Memory is one note the user writes and saves from chat. A saved note enters later ChatGPT requests as user context. Clearing it removes that context independently of deleting chat history. Keep the wizard and chat able to show progress and recovery states without exposing credentials. On an interrupted stream, identify the turn as interrupted and let retry reuse the existing user message. Apply schema migrations without losing existing chats or memory.

## Actions and screen context

The native entertainment registry exposes a namespaced Responses function for the direct action requested in the latest chat message. The app validates the completed function call, then runs it in Rust. The browser tools use YouTube and Netflix destinations, trusted built-in picks and search phrases drawn from the user’s message. The native playback tools send fixed media keys. Avatar tools request a perch change or a fixed reaction. The registry stays in the desktop process. [Sign in with ChatGPT tools](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations)

SQLite claims a native action before it runs and excludes that turn from later model context. A retry cannot repeat an OS action. The app sends the tool result back to ChatGPT in the same turn with tool calling disabled, with a factual local reply if that follow-up fails. Attachment content and scheduled window remarks carry no action authority.

Keep window geometry on the device. Occasional desktop remarks use an allowlist of app identities for the window supporting Lynn or the active application. They use no window titles, captures or ChatGPT requests. Quiet mode disables these remarks. Chat expressions share the existing reply request and accept a fixed set of cues.

Screen sharing requires selecting a display or window and pressing **Start sharing**. The scheduled sampler can take one Windows Graphics Capture frame when the selected source is active, chat is closed and Lynn is visible. A question that refers to the shared view, or a message sent with the screen icon selected, can take one current frame for that reply. The native process downsizes frames, discards blank captures and checks the session again before sending. Quiet mode pauses sharing. Stop, sign-out, source removal and app quit end the session. Neither scheduled nor on-demand frames are stored. A chat turn records whether it used a shared view, so an interrupted reply tells the user to ask again with a fresh frame. Lynn masks her chat and bubble on the display frames she sends. A visual question without a shared source gets a local reply with instructions to start sharing. [Windows screen capture](https://learn.microsoft.com/en-us/windows/apps/develop/media-authoring-processing/screen-capture) · [Sign in with ChatGPT limits](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations)

A proactive remark can appear in chat as an assistant message for the connected account. Recent remarks enter later chat context alongside user messages. They follow the conversation’s clear action and stay separate from the user’s saved note.

Chat attachments follow the normal Send action. The account’s local turn stores images, PDFs, UTF-8 text, or sampled still frames for retry. The original video stays on the device and only the sampled frames are sent. Old attachments stay out of later context. Clearing chat removes its saved attachments. The app still reads images stored by earlier versions. [Sign in with ChatGPT inputs](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations)

## 0.1.17 clarification choices

The drawer shows selectable options for the active clarification turn. Browser checks cover the selection request with its original turn and option number, disabled choices during the request, and preservation of a draft message. Local checks cover account ownership and reject stale, duplicate and out-of-range choices.

## 0.1.18 signed-out preview and plan eligibility

The wizard lists eligible ChatGPT Plus and Pro accounts and explains model and allowance limits. Browser fixtures verify the optional preview, wizard refresh on reopen, suppression of menu and timed chat while disconnected, and restoration after the connection changes. On Windows, sign out from the drawer, reopen the wizard through the tray, then preview Lynn. Check taps, dragging, and movement without the drawer or unsolicited replies.

## 0.1.19 providers, capture and AppImage

Test text, screenshots, attachments and one entertainment action through each provider. Open Lynn’s chat during a climb and from a perch, then verify she lands and stays on the floor. Share a display, ask what is visible, switch apps and ask “What about now?” Verify Lynn is masked in the AI frame and visible in a normal Windows screenshot. On Linux, launch the AppImage on an X11 desktop with a Secret Service keyring, open and close the drawer, and restart to check the saved connection.

## 0.2.x agent harness

The next major feature series starts at v0.2.0. Follow the [agent harness roadmap](harness-0.2.md) for architecture and the ordered engineering tasks, the [reference implementations](harness-0.2-references.md) for pinned upstream source, and the [verification plan](harness-0.2-validation.md) for milestone and release evidence.

## Future experiment

### Farra and Lynn encounter

Explore a brief, opt-in encounter when both companions are visible on the same Windows monitor. If they roam close enough, Lynn pauses and looks at Farra. Farra looks back, then both resume roaming. Give the encounter a cooldown so it stays occasional.

Keep the apps independent. Each would animate its own avatar and exchange minimal position and availability cues over a local connection. Check that the gaze direction and timing line up across display scaling before considering dialogue or coordinated movement.

### Dedicated update API

The local implementation uses Lynn Grow (`../grow/` in the workspace), with an intended endpoint at `https://growing-lynn.rejaka.id`. Lynn checks on startup, every six hours while running, and from **Check for updates** in the tray. The API selects the published stable release for the installed version and platform. GitHub Releases hosts the downloads, and Tauri verifies the package signature and signed version before installation.

The first release with an updater still needs a manual install for existing users. Before publishing it, deploy the service, configure the signing secrets, and verify an upgrade on Windows and Linux that preserves sign-in, chat history, and settings. A beta channel and staged rollouts remain future work. See [update setup](updates.md).
