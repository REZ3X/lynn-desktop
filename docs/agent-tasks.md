# Task mode

Lynn can work through user-directed goals with multiple actions. Open chat and enable **Task** before sending your objective. For example, ask her to search for a beginner tutorial, select and play a result, then open a named installed application.

The task card shows the objective, plan, activity and results. Approve browser and desktop requests when they appear. For repeated reads of exactly the same window or tab, you can choose **Allow reads for 5 min**. A task can still request approval for other targets or input actions. **Revoke and pause** ends the active grants. A denied action cannot become permission for another tool. For tasks that need an application or page Lynn cannot locate, she may ask for additional information. You can pause or stop a task from chat. **Stop active task** is also available in the tray while a task is running.

## Available tools

- Search YouTube through the optional Playwright connection, select an observed result, and check playback.
- Find native windows, inspect named accessible controls, click, enter ordinary text, send keyboard shortcuts, scroll, focus and move or resize a specifically approved window through the bundled Cua Driver.
- Discover shared browser tabs, navigate to a requested web address, read accessible page content, click or fill named controls, and scroll through the optional Playwright connection. Each tab has its own target identity. A changed or ambiguous tab requires fresh observation.
- Launch an installed application by name, and check whether its window appears.
- On Windows, read media session status and request supported playback controls or tab switches. If you have shared a display or window and your active model supports images, Lynn can request a one-use visual observation when needed. Results indicate whether the effect can be verified.

[Connect Playwright](playwright-browser.md) · [Native app control](native-app-control.md)

## Chibi Lynn assignments

Lynn can delegate independent work to two Chibis at a time. Each gets a specific assignment and uses the selected AI connection. Chibis can analyze observations Lynn already collected with your approval or check for a named installed application after you approve that lookup. They share the task's model and tool budget.

Look under **Chibi Lynn** in the task card for each assignment, its progress, and its finding. Choose **Stop** on a Chibi to end just that assignment. Lynn can take over or delegate a different approach. She checks important findings herself and asks for approval before acting on your desktop or browser.

## Custom connectors and folders

Open **Chat Options → Task access**. Changes apply to Task mode. Start a new task to use capabilities added during an existing run.

- Under **Connectors**, add a local MCP server. Enter its absolute executable path and one argument per line. For a Node-based server, enter the full path to the Node executable and add the server’s entry script as an argument. **Connect** checks the tool list. **Refresh tools** checks it again. **Disconnect** revokes calls and stops any request Lynn is waiting on. Lynn remembers the configuration and waits for you to reconnect it after a restart.
- Under **Folders**, choose a folder using the native picker. To let Lynn create or replace documents, select **Allow writing** first. Folder grants end when Lynn quits. Choose **Revoke access** to end one sooner. Lynn lists directories and reads or writes UTF-8 text documents up to 8 KiB inside the selected folder.
- During a task, Lynn shows the exact connector tool and arguments before calling it. She also asks before sending file contents or directory names to the selected AI, or writing a document. Replacing an existing document requires its own approval. Lynn reads back saved documents to verify the result.

Only connect software you trust. It runs under your user account and can have access outside the folders you give Lynn. Use the server’s own credential setup and keep secrets out of arguments and task prompts. Lynn starts the connector when it needs to discover or call a tool and closes that process afterward. Independent calls can use server state stored outside that process.

For a first task, choose a folder with **Allow writing** enabled, then ask Lynn to save an approved connector’s result as `notes.md`. Review the connector call and the proposed file contents in the task card. If Lynn needs to read a file or list a folder, the approval explains what will go to the selected AI.

## Task state and recovery

A task uses your currently selected ChatGPT or Gemini connection. Local task state and action observations are stored with its conversation. Closing chat leaves an active task visible when you reopen it. Switch providers, disconnect a tool, sign out, or stop the task to revoke active requests.

When a connection fails or a task reaches its execution budget, Lynn saves its progress. Select **Resume task** and optionally enter clarification. If the app stopped during an action and its effect is uncertain, review its actual result before continuing. Lynn keeps completed effects in the task record to avoid repeating them.

The AI provider receives the objective, selected context, and authorized tool observations. The application keeps credentials in the existing local credential store. Shared-source images are sent for one approved model step and remain outside the task journal. The user can end sharing or revoke task grants at any time. Signing in, AI inference, and online browser tasks require an internet connection. Signed-out preview and local history remain available offline.

[Project architecture](architecture.md) · [0.2.x roadmap](harness-0.2.md)
