# Lynn product brief

Lynn is a small, animated companion who lives on the desktop. She wanders, finds a place to sit and occasionally asks for attention. Click her to start a conversation or ask her to open something to watch. Her personality is sweet, observant and gently mischievous. She can be present while the user works without needing their attention.

Lynn is a separate product from Farra, with her own character, identity and local account connection. Farra is a reference for the mechanics of a desktop overlay. Kyndred is a reference for writing a character with a point of view. [Farra Desktop](https://github.com/REZ3X/farra-desktop/blob/main/README.md) · [Kyndred](https://getkyndred.com/)

## First release

- A Windows tray app with a transparent 3D avatar. Lynn can idle, roam, turn, perch on a suitable window and react to a click. The tray provides **Chat**, **Pause roaming**, **Quiet mode**, **Hide Lynn** and **Quit**.
- A first-run sign-in wizard and a compact chat pop-up beside Lynn. When chat is dismissed, a brief reply can appear beside her. Both surfaces reflect the same turn in one local conversation. Output is text, avatar motion and supported desktop actions.
- One fixed character and a local conversation that survives restart. Chat accepts a PNG, JPEG, or WebP image on compatible ChatGPT models. The user can view and clear the conversation and inspect, edit or clear any saved memory. The app runs from one installation with a local runtime.
- A small set of entertainment actions. An explicit request like “Open YouTube” or “Open this Netflix link” can launch the default browser. Lynn can use window position locally to perch or move when the window moves.

## Startup and daily use

1. On first launch, show a small wizard and open the system browser for **Continue with ChatGPT**. After Lynn verifies the connection and required permission, close the wizard and show her on the desktop.
2. On return with a usable saved session, show Lynn directly. If a previously connected installation is offline or reaches a usage limit, keep her local movement available and show the chat state in the pop-up. A revoked session or missing permission gets a reconnect path.
3. Click Lynn to open the existing conversation beside her. Right-click her to open Options, including **Find another spot**. Lynn stops roaming while the chat is open. Escape closes chat while an in-progress reply continues. A short reply or excerpt can appear beside her when chat is closed. Keep the current application focused until the user deliberately opens chat.
4. **Quiet mode** suppresses unsolicited bubbles and attention-seeking motion. The user can still open chat, and the tray stays available when Lynn is hidden or clicks pass through her.

## Later additions

The opt-in window sharing preview lets Lynn react to a selected Windows app window. It has a visible sharing state and a stop action in chat and the tray. Browser playback controls, broader platform support and voice are later product decisions. The public site will have its own repository and provide downloads and product information.
