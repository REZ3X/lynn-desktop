# Lynn desktop

**Lynn is an independent research project by [REZ3X](https://github.com/REZ3X).** It explores how an animated desktop companion can feel present while you work or watch something. The Windows prototype combines an on-screen avatar, chat through Sign in with ChatGPT, and optional comments about a window you choose to share.

## Install the Windows preview

Run the x64 setup executable, then open **Lynn** from the Start menu. Setup installs for the current Windows user and offers to install Microsoft Edge WebView2 if it is missing. Quit any portable preview from the tray before starting the installed copy.

Windows **Installed apps** can uninstall Lynn. The uninstaller offers a separate **Delete app data** option. Leave it unchecked when testing a reinstall that keeps your local chat, memory, preferences and connection. For a clean-install check, use a Windows account with no existing Lynn data.

To build the NSIS installer from source on Windows, run `npm ci` and `npm run tauri build -- --bundles nsis` from this directory. The setup executable lands in `src-tauri/target/release/bundle/nsis/`. [Tauri Windows packaging](https://v2.tauri.app/distribute/windows-installer/)

## Run the prototype

On Windows, install Node.js 24, Rust, the MSVC C++ build tools and WebView2. From this directory run `npm ci` followed by `npm run tauri dev`. Connect your ChatGPT account in the first-run wizard, or choose **Preview Lynn on desktop** to check the overlay. Click Lynn or her tray icon to open chat beside her. Press Escape to dismiss chat, or right-click Lynn to open Options and choose **Find another spot**. Grab her body and flick before releasing to throw her. Right-click the tray icon for **Pause roaming**, **Quiet mode**, visibility and **Quit**. [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/#windows)

For a browser preview, run `npm run dev` and open the local URL. The pose buttons show how the bundled model idles, walks, perches, reacts to a tap or poses when held or tossed. Run `npm test` for movement fixtures or `npm run build` for the production frontend build.

## Verify the first milestone

- Open a wide window with its top around mid-screen. Watch Lynn step up and settle, then use **Find another spot** and check that she changes seats. With the desktop clear, check that she pauses between trips and can climb a display edge. Hold her briefly to see the pickup pose. Release above a window, release over the desktop, and flick toward a screen edge to check the three landings.
- Expand the Windows tray’s hidden icons with Lynn nearby. Check that both Lynn and the tray stay usable, then close the flyout and switch foreground apps. Drag across displays with different scaling and release with a flick. While Lynn rests, bring the pointer near her face and move it away to check her gaze.
- Choose **Continue with ChatGPT** and approve access in the system browser using an eligible test account. Click Lynn near both sides of a display and verify chat opens without covering her. Send a message and dismiss chat while Lynn responds. Check that the reply appears beside her, and that it is still in the conversation after quitting and reopening. Turn off the connection during a reply to check that Retry reuses the unanswered message. Try **Disconnect**, then a declined authorization from **Reconnect to ChatGPT**.
- Send **Open YouTube** or **Open Netflix** in chat. Confirm Windows hands off to the default browser and Lynn records the outcome. You can also send **Open** followed by a YouTube video or Netflix title link. Other destinations should never open through the chat.
- Use **Attach image** to send a PNG, JPEG, or WebP image up to 5 MB, with or without a question. The empty conversation offers **Open YouTube** and **Open Netflix** as examples of actions Lynn can take.
- To try screen-aware comments, open **Options**, choose a window, then select **Start sharing**. Return to the selected window and leave Lynn visible. Use **Stop sharing** in chat or the tray to end the session. Try switching to a different window and turning on Quiet mode. Neither condition should send an image from the selected window.
- Use **Edit memory** to add, change or clear a note for Lynn. Saved notes survive restart for the connected account and are included as context on ChatGPT replies. Clearing a note removes it from future requests as memory. Chat history is managed separately.
- In the tray, turn on **Quiet mode** and check that Lynn settles in place and chat remains available. Toggle **Pause roaming** independently. Quit and reopen to check that Lynn appears with a saved connection and both tray settings are restored.
- With Lynn running in the tray, minimize or hide the chat window and open Lynn from the Start menu again. The existing window should come forward, and there should still be only one avatar and one tray icon.
- Enter and exit fullscreen in a browser or video player. Check that Lynn steps away and returns if she was visible before. Hiding Lynn from the tray during fullscreen should keep her hidden afterward. With roaming paused, disconnect a secondary display or change scaling and check that Lynn stays in a usable display area.

Record only the observed behavior and redacted outcomes. The [development plan](docs/development.md) lists the exit evidence. [Avatar credits](src/assets/README.md)

## License

Lynn’s source code is available under the [MIT License](LICENSE). The bundled avatar is available under CC0. See the [avatar credits](src/assets/README.md) for its source and terms.
