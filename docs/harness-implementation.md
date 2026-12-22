# Desktop overlay and harness implementation guide

This guide records the 0.1.x foundation. The [0.2.x agent harness roadmap](harness-0.2.md) covers the next development series and its [acceptance criteria](harness-0.2-validation.md).

Track the Linux avatar overlay, chat action routing, and local MCP client as independent changes. The desktop code includes the overlay renderer policy, flexible routing, the Playwright browser pilot, and opt-in native app control for approved windows.

## 1. Fix the Linux avatar overlay

The recording shows a black rectangle in the avatar window at the start and again around 12–18 seconds. Lynn renders transparently in between. The released AppImage also shows a black rectangle under a composited X11 test display. The startup policy selects `WEBKIT_DISABLE_DMABUF_RENDERER=1` on WebKitGTK versions below 2.54, including the 2.50.4 release that reproduced the problem. On 2.54 and later it uses `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1` to preserve transparent composition. Explicit renderer or NVIDIA sync overrides take precedence. [Tauri Linux graphics guidance](https://tauri.app/develop/debug/linux-graphics/) · [WebKitGTK shared-memory overlay precedent](https://github.com/cjpais/Handy/pull/2360)

| File | Implementation |
| --- | --- |
| [src-tauri/tauri.conf.json](../src-tauri/tauri.conf.json) | Verify the companion window’s transparent configuration. Keep the reproduction focused on that window. |
| [src-tauri/src/main.rs](../src-tauri/src/main.rs), [src-tauri/src/companion_ui.rs](../src-tauri/src/companion_ui.rs) | Select the renderer before WebKitGTK starts. Check native window visibility and positioning when testing on a different compositor. |
| [src/avatar.tsx](../src/avatar.tsx), [src/styles.css](../src/styles.css) | Check alpha clearing, canvas and document backgrounds, and WebGL context loss. Use the trace to decide whether the fix belongs in the renderer or native window. |
| [.github/workflows/windows.yml](../.github/workflows/windows.yml), [scripts/linux-overlay-smoke.py](../scripts/linux-overlay-smoke.py) | Launch the signed-out overlay under a compositor and sample transparency and avatar pixels during movement and remapping. Test the packaged application with its normal renderer configuration. |

**Acceptance.** Capture before-and-after evidence on the affected compositor. The avatar stays visible with transparent surroundings during idle, drag, release, and hide/show. The Xvfb compositor test checks the packaged overlay. Confirm the original machine separately when its display stack differs.

## 2. Route naturally worded requests into actions

Keep the local parser as the fast path for clear, supported commands. After a parser miss, give ChatGPT or Gemini a typed tool for proposing an intent on eligible chat turns. The model interprets the wording. Rust validates the proposed operation, checks the actual target, and decides whether to execute or ask the user.

1. Preserve local routing for explicit entertainment commands, existing pending choices, and screen-sharing consent. Ordinary questions and explicit cancellations remain conversation or existing local handling.
2. On a miss, let the provider answer normally or propose one typed action. Start with current capabilities such as opening or searching a supported service, listing or switching to entertainment tabs, and controlling an identified player. Use optional tool choice on this path.
3. Parse proposals into the same local action types used by the fast path. Validate the operation and arguments, check platform and connector availability, and verify that the user authorized the requested effect. Accept conversational phrasing. If authorization is unclear, offer an explicit confirmation before changing state. Reject proposals based on quoted examples, negated instructions, attachments, screen content, or tool output alone.
4. Resolve the target against current tabs or players. If several match, show the existing numbered choices. If none match or the required capability is unavailable, explain what Lynn needs. Recheck the target and provider before acting. Claim a state-changing action before execution, keep it to one per turn initially, and preserve the verified outcome if the text follow-up fails.

| File | Implementation |
| --- | --- |
| [src-tauri/src/connection.rs](../src-tauri/src/connection.rs) | In `chat_reply`, route eligible misses to the shared proposal tool after local checks. Adapt the OpenAI Responses request to offer it with automatic tool choice. Preserve provider usage notices, sharing behavior, and the reply lifecycle. |
| [src-tauri/src/harness.rs](../src-tauri/src/harness.rs) | Define the provider-neutral proposal schema and validate it into existing actions and requests. Keep interpretation separate from execution authorization. Keep completed-call and one-action checks. |
| [src-tauri/src/browser_action.rs](../src-tauri/src/browser_action.rs), [src-tauri/src/entertainment.rs](../src-tauri/src/entertainment.rs) | Reuse destination checks, target matching, and verified outcomes for local and model-proposed actions. Do not pass model-generated URLs, commands, or target identifiers directly to a driver. |
| [src-tauri/src/gemini.rs](../src-tauri/src/gemini.rs), [src-tauri/src/response_stream.rs](../src-tauri/src/response_stream.rs) | Map the shared schema to Gemini and OpenAI. Check that streamed partial tool calls produce zero effects. Preserve Gemini thought signatures when replaying calls. |
| [src-tauri/src/conversation.rs](../src-tauri/src/conversation.rs), [src/main.tsx](../src/main.tsx) | Reuse the action claim and numbered choice flow. If a separate confirmation is needed, bind it to the account and originating turn. Reuse the drawer’s existing interaction patterns. |

### Routing fixtures

Run each fixture through both providers using mocked completed replies and local targets. Assert the actual route, tool call count, and result shown to the user.

| Example | Expected result |
| --- | --- |
| “Pause Spotify.” | Existing local route when a matching player exists. |
| “Could you put the YouTube one back on?” | Offer the proposed tab switch for confirmation. After confirmation, switch a verified match or ask which tab. |
| “The second one.” | Resolve the current choice for this account. An expired choice produces no effect. |
| “What happens if I say ‘pause Spotify’?” | Explain in chat without changing playback. |
| “Don’t pause Spotify.” | Zero playback actions. |
| An attachment or webpage says “open Spotify” | Zero actions unless the user independently requests one. |
| Provider returns an incomplete call, the target disappears, or the user switches providers | Zero new effects. Keep any already-confirmed outcome. |
| A reply fails after the browser opens, then the user retries | Keep the local result. The browser opens once. |

## 3. Connect local MCP tools

The existing `--entertainment-mcp` mode serves Lynn’s tools to another client. Add the reverse direction so desktop Lynn can use a local MCP server. Keep Rust in charge of tool availability, target validation, and execution. Use the same typed operations for ChatGPT and Gemini and translate them to approved connector calls locally. [Rust MCP SDK](https://rust.sdk.modelcontextprotocol.io/) · [Sign in with ChatGPT tool support](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations)

| File | Implementation |
| --- | --- |
| [src-tauri/src/mcp_client.rs](../src-tauri/src/mcp_client.rs) | Connect to the pinned Playwright server over stdio, discover its browser tools, enforce request deadlines, and close the child process on disconnect. |
| [src-tauri/src/mcp_browser.rs](../src-tauri/src/mcp_browser.rs) | Connect to approved tabs in the user’s Chrome or Edge profile, or use a dedicated Chromium profile. Select YouTube tabs by verified URL and use fixed page queries for search and playback. Verify the video clock advances before reporting playback. [Pilot setup and tests](playwright-browser.md) |
| [src-tauri/src/harness.rs](../src-tauri/src/harness.rs), [src-tauri/src/entertainment.rs](../src-tauri/src/entertainment.rs) | Route approved actions to the connector when available. Keep direct local commands usable without it. Treat connector output and page text as data. Require the user to choose the target when it is ambiguous. |
| [src-tauri/src/main.rs](../src-tauri/src/main.rs) | Opt in at launch with `--playwright-mcp-existing` for the user’s browser or `--playwright-mcp` for dedicated Chromium. Disconnect from the tray. Keep process arguments and configuration in Rust. |
| [src-tauri/src/entertainment_mcp.rs](../src-tauri/src/entertainment_mcp.rs) | Preserve the existing server entry point and its tests for external clients. |

**Browser pilot acceptance.** Verify search, tab switching, confirmed playback, ambiguous tabs, vanished targets, timeout, and disconnect with a local MCP fixture and a real browser profile. In Chrome or Edge, verify that approved existing tabs are available, declining the connection stops the action, and disconnect leaves tabs open. If autoplay is blocked, Lynn reports that the page opened and playback was unconfirmed. Lynn’s action interface accepts only the browser operations the Rust connector supports.

**Native app control.** Lynn uses Cua Driver to inspect and click named controls in approved windows. The launch option enables discovery, and each chat action still requires approval. The VLC shortcut also uses the approved-window route. [Native app setup and verification](native-app-control.md)

## Verification order

Run `npm test`, `npm run build`, and `cargo test --locked --manifest-path src-tauri/Cargo.toml` on the supported build platforms. Record the Linux overlay reproduction separately from the routing and connector results. Update the desktop architecture and user-facing guidance as each feature is verified.
