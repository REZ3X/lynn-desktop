# Lynn product brief

Lynn is a small, animated companion who lives on the desktop. She wanders, finds a place to sit and occasionally asks for attention. Click her to start a conversation or ask her to open something to watch. Her personality is sweet, observant and gently mischievous. She can be present while the user works without needing their attention.

Lynn is a separate product from Farra, with her own character, identity and local account connection. Farra is a reference for the mechanics of a desktop overlay. Kyndred is a reference for writing a character with a point of view. [Farra Desktop](https://github.com/REZ3X/farra-desktop/blob/main/README.md) · [Kyndred](https://getkyndred.com/)

## First release

- A Windows tray app with a transparent 3D avatar. Lynn can idle, roam, turn, perch on a suitable window and react to a click. The tray provides **Chat**, **Pause roaming**, **Quiet mode**, **Hide Lynn** and **Quit**.
- A first-run sign-in wizard and a compact chat pop-up beside Lynn. When chat is dismissed, a brief reply can appear beside her. Both surfaces reflect the same turn in one local conversation. Output is text, avatar motion and supported desktop actions.
- One fixed character and a local conversation that survives restart. Chat accepts images, PDFs, text, subtitle files and sampled frames from short video clips on compatible ChatGPT models. The user can view and clear the conversation and inspect, edit or clear any saved memory. The app runs from one installation with a local runtime.
- An explicit chat request can call a local entertainment tool. Lynn can open or search YouTube, Netflix, Spotify and Twitch, pick a short to watch, identify or control a Windows media session, and find or switch to an exposed browser tab. If multiple targets match, Lynn asks which one the user means. Suggestions draft a message for the user to send.

## Startup and daily use

1. On first launch, the wizard shows ChatGPT plan eligibility and offers **Continue with ChatGPT** or a signed-out desktop preview. Preview shows movement and tap reactions. It leaves chat and proactive remarks disabled until an eligible account grants plan usage.
2. On return with a usable saved session, show Lynn directly. Keep movement and local chat history available offline. If a send fails while the desktop reports it is offline, show the notice beside the saved message with Retry. A shared-view request needs a fresh capture. Signing in needs internet access, and signed-out preview stays available.
3. Click Lynn to open the existing conversation beside her. Right-click her to open Options, including **Find another spot**. Lynn stops roaming while the chat is open. Escape closes chat while an in-progress reply continues. A short reply or excerpt can appear beside her when chat is closed. Keep the current application focused until the user deliberately opens chat.
4. **Quiet mode** suppresses unsolicited bubbles and attention-seeking motion. The user can still open chat, and the tray stays available when Lynn is hidden or clicks pass through her.

## 0.2.x product direction

Lynn accepts user-directed goals and carries out multi-step tasks through her local agent harness. She can plan, select tools, observe results, recover from failures, and report what she accomplished. Users can follow progress, approve specific desktop actions, and stop a task. Version 0.2.1 expands approved desktop and browser actions and provides public text issue reporting from the tray, with a link to GitHub for screenshots and recordings. Version 0.2.2 adds Chibi Lynn, read-only sub-agents that help with independent work within the same user-approved task. Version 0.2.3 adds Task access for local MCP servers and selected folders. The user reviews each connector call and can grant read-only or read-write folder access. Lynn verifies the text documents she saves. See the [0.2.x roadmap](harness-0.2.md).

## Later additions

The opt-in window sharing preview lets Lynn react to a selected Windows app window. It has a visible sharing state and a stop action in chat and the tray. Browser-specific playback controls, broader platform support and voice are later product decisions. The public site will have its own repository and provide downloads and product information.
