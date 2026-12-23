# Browser control with Playwright MCP

Lynn can open, find, and play YouTube videos in your existing Chrome or Edge profile. In Task mode she can also navigate to approved HTTP or HTTPS pages, read visible accessible content, fill ordinary input fields, click observed controls and scroll a selected tab. Playwright MCP runs locally. On the first browser action, approve the Playwright connection and choose the tabs to share. You can reuse your signed-in profile. Use **Disconnect browser control** in Lynn’s tray menu to end the connection.

## Connect your browser

Install Node.js and npm, then install the official Playwright MCP Bridge extension in the Chrome or Edge profile you want to use. Keep that browser open and quit any running Lynn instance before launching with `--playwright-mcp-existing`. [Playwright browser extension](https://playwright.dev/mcp/configuration/browser-extension)

**Linux**

```bash
npm install --prefix "$HOME/.local/share/lynn-playwright" @playwright/mcp@0.0.87
./Lynn-linux-x64.AppImage --playwright-mcp-existing "$HOME/.local/share/lynn-playwright/node_modules/@playwright/mcp/cli.js" chrome
```

Use the name of your AppImage in the last command.

**Windows PowerShell**

```powershell
$lynnMcp = Join-Path $env:LOCALAPPDATA 'lynn-playwright'
npm install --prefix $lynnMcp @playwright/mcp@0.0.87
& "C:/path/to/lynn-desktop.exe" --playwright-mcp-existing "$lynnMcp/node_modules/@playwright/mcp/cli.js" msedge
```

Replace the executable path with your installed copy of Lynn. Use `chrome` for Chrome or `msedge` for Edge on either platform. If you use multiple profiles, add the profile directory name after the browser name, for example `chrome "Profile 1"`. The browser’s version page shows the profile path. Use the final directory name from that path.

## What to try

- “Play Big Buck Bunny on YouTube.” Lynn searches for a video, opens or selects its tab, and checks whether the video is actually progressing.
- “Switch to my YouTube tab.” If more than one tab matches, give Lynn a title, such as “Switch to my YouTube Big Buck Bunny tab.”
- “Open YouTube and open Blender tutorials.” Lynn can open search results for you to pick from.

If YouTube asks for consent or sign-in, complete that step in the browser. Lynn confirms playback after the requested video’s clock advances outside an ad. Otherwise, she reports what she opened and leaves playback control with you.

In Task mode, ask Lynn to find a page, read a visible article or fill an ordinary form field. She discovers available tabs, verifies their identities before acting, and asks before interacting with your selected target. A new or redirected destination needs a fresh observation and approval. Complete sign-in, credential entry and payment steps yourself. Browser control works with the tabs shared with the Playwright connection.

## Use a dedicated browser

To use a dedicated Chromium profile, install Chromium with `node /path/to/node_modules/playwright/cli.js install chromium`. Launch Lynn with `--playwright-mcp <path-to-mcp-cli.js>` using the same MCP entry point as above. Lynn stores this profile under its local data folder. [Playwright browser installation](https://playwright.dev/docs/browsers)

## Verify the connector

The ignored Rust fixtures use Microsoft’s actual MCP server and Chromium. Set `LYNN_TEST_MCP_CLI` to the installed `cli.js` path, then run:

```sh
cargo test --locked --manifest-path src-tauri/Cargo.toml real_mcp_search_select_and_verify_a_playing_video -- --ignored
cargo test --locked --manifest-path src-tauri/Cargo.toml real_youtube_search_and_playback -- --ignored --nocapture
```

The first test uses a fresh profile, controlled YouTube pages, and Chromium’s real media pipeline. It checks search, tab reuse and selection, advancing playback, the unconfirmed result, and disconnect. The second verifies that a live search reaches the requested YouTube tab and reports either verified playback or YouTube’s sign-in requirement.
