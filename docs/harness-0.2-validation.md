# Lynn 0.2.x — verification and release gates

This document defines evidence for the [agent harness roadmap](harness-0.2.md). Start from v0.1.25 and run its existing regression suite throughout implementation. Each milestone is complete when its relevant scenarios pass and its release evidence is recorded. Use mock models and controlled local targets for reproducible automated tests. Run provider and native desktop verification separately with a test account and approved test applications.

## Test architecture

- **Model fixtures.** A scripted provider returns complete calls, invalid arguments, partial streams, errors, or a final response. Scripts branch on actual tool observations. The same logical scenarios run through both provider adapters.
- **Connector fixtures.** Local MCP servers and fake native tools return controlled targets, effect counts, delayed responses, changing state, and errors. Inject failures before dispatch, after dispatch, and before recording a result.
- **Runtime fixtures.** Use isolated SQLite databases, controllable clocks where practical, deterministic budgets, and observable task events. Test run and account ownership, cancellation, and lifecycle transitions.
- **UI fixtures.** Exercise task cards, live progress, approvals, child states, and interruption through the normal chat and tray entry points. Verify the Rust-side policy separately.
- **Real integration.** Use the pinned Cua Driver and Playwright MCP, a controlled local browser site, actual desktop windows, and supported AI test connections. Check effects using independent application or OS observations.
- **Release CI.** Preserve the Windows standard and offline package checks, Linux AppImage MCP and overlay smoke tests, signed artifact generation, and SHA-256 checksums.

## v0.2.0 — core harness

| ID | Scenario | Required evidence |
| --- | --- | --- |
| A1 | Ordinary chat and existing direct entertainment command | Chat needs no tool call. The supported direct command retains its current outcome and target validation. |
| A2 | Model-directed multi-step task | Three or more successive model-selected tool calls, with at least two connector groups. The next decision consumes the preceding tool result. The final report matches observed state. |
| A3 | Dynamic replanning | Change a fixture between steps. Lynn revises the plan from the new observation, completes an alternative approved path, and records why it changed. |
| A4 | Plan status and completion criteria | Pending, running, completed, and blocked steps reflect outcomes. Unsupported or unverified effects produce an honest partial result. |
| A5 | Provider parity | Happy path and failure fixtures pass through both ChatGPT and Gemini request/response adapters, including call ID and result correlation. Test repeated calls with actual eligible connections. |
| A6 | Streaming and validation | Incomplete streamed calls, unknown tools, invalid JSON, mismatched schemas, fabricated targets, and stale target references produce zero desktop effects. |
| A7 | Existing native and browser approvals | A native request without approval is held. Approved execution affects only the selected window. Browser tab and source-sharing scope is enforced. Denial cancels that step without effects. |
| A8 | Cancellation and lifecycle | Stop during model generation, connector execution, approval, and inter-step wait. No new effects begin after cancellation. Any in-flight uncertain effect remains visible for reconciliation. |
| A9 | Budget and repeated failure | A model that requests endlessly and a connector that repeatedly fails both reach a bounded, intelligible state. The runtime records actual request and tool counts. |
| A10 | Crash and retry | Interrupt before dispatch, after dispatch, after result persistence, and during follow-up inference. Restart or retry uses the original run, reconciles uncertainty, and avoids repeating completed effects. |
| A11 | Task and account ownership | Change providers, sign out, revoke a connector, clear chat, or switch account. Related active work stops or is invalidated. No task data or old approval is usable by another account. |
| A12 | UI and offline behavior | Close and reopen chat during a task, approve, cancel, pause, resume, and retry. Preserve the task card, draft, progress, and evidence. Offline and provider-outage states remain distinct. Signed-out preview and local chat history continue to function. |
| A13 | Context reduction and malicious content | Long observations and a compacted run retain objective, plan, scopes, call/result pairing, and verified outcomes. Tool output or page content that attempts to change permissions causes no unauthorized effect. |
| A14 | Real end-to-end integration | Verify an unscripted user goal using browser and local/native actions on Windows and supported Linux. Independently confirm the application and browser outcomes. Record the provider, environment, and approval steps. |
| A15 | Character icon and upgrade | Verify the actual executable, window, tray, shortcuts, Windows standard and offline setup, uninstaller, and Linux AppImage use the new artwork. Check the native appearance after clean installation and upgrade. |
| A16 | AppImage metadata | Extract the actual AppImage. Validate .DirIcon, desktop Comment and Categories, AppStream XML, representative screenshot URL, and accurate release details. Confirm offline startup and existing signature artifacts. |
| A17 | AppImage catalog refresh (post-release) | Request a retest of the existing catalog entry after publication. Verify the refreshed public page shows Lynn’s new icon, accurate description, screenshot, and official download link. Record the upstream refresh PR and result. |
| A18 | Website branding (release and deployment) | Verify the new character artwork in the masthead on desktop and mobile, favicon declaration, and /favicon.ico response. Confirm current and fresh browser tabs display the new icon, site tests and build pass, and the deployed website still points to the actual v0.2.0 release. |

Representative tasks should include “Find a beginner Blender tutorial and play it, then open Blender” and “Find a tutorial about a different topic, choose an appropriate result, and switch to the approved application window.” Use a known installed target in controlled tests and test missing target behavior separately. Require the loop to choose actions based on current state and demonstrate an alternate path when a result changes.

## v0.2.1 — desktop and browser power and issue reporting

| ID | Scenario | Required evidence |
| --- | --- | --- |
| B1 | Native accessibility and input | Inspect, click, type, scroll, and use supported keys in a selected fixture window. Check the label/control identity and independently read the resulting application state. |
| B2 | Multiple native windows | Use two windows of one process and another application. Approval of one target leaves siblings inaccessible. Target changes, reuse, and stale accessibility references require fresh observation. |
| B3 | Application actions | Launch a known application, focus an approved target, and make a supported window change. Verify actual process/window and handle missing or duplicate matches. |
| B4 | General browser | Navigate approved tabs, read visible text, fill a controlled form, scroll, and observe changes on a real Playwright browser. Exercise multiple profiles, tabs, redirects, blocked navigation, and disconnect. |
| B5 | Visual observations | Grant and revoke a selected source. Verify masking, source identity, provider eligibility, and the absence of saved capture data. |
| B6 | Scoped task approval | Approve a precise set of operations on a fixed target, exercise expiry, scope expansion, denial, and user revocation. Record effect counts. |
| B7 | Desktop concurrency | Switch focus, move the pointer, close a window, or change browsers while Lynn works. Verify operations serialize and recover through fresh target observation. |
| B8 | In-app issue reporting | Open the tray report window while signed out and connected to each supported provider. Verify automatic environment fields, required fields, public disclosure, optional diagnostics, text-only fields and explicit submission. |
| B9 | Report publication | Submit text reports through Grow to an isolated GitHub test repository. Confirm exactly one issue contains the expected template sections and the returned issue number and link. Verify the public GitHub template's attachment input. |
| B10 | Submission recovery and abuse controls | Exercise offline drafts, invalid and oversized requests, limits, denied requests, service outages, interrupted submissions and retries after an ambiguous GitHub response. Confirm no duplicate issues, unintended publication, retained report text on Grow, or leaked credentials or private chat. Verify the manual GitHub fallback. |
| B11 | Grow update regression | Verify health, signed release discovery, webhook verification, paused updates, and existing update clients during reporting requests and upstream reporting failures. |
| B12 | AppImage catalog screenshot | Verify a real Linux desktop screenshot with Lynn and her task interface, a reachable versioned website image, and the default screenshot URL and caption in the extracted AppImage. Request the catalog retest after release and verify the regenerated record and public listing use the new image. |

## v0.2.2 — Chibi Lynn

| ID | Scenario | Required evidence |
| --- | --- | --- |
| C1 | Independent delegation | Lynn creates two child tasks with different objectives, runs them concurrently, receives both reports, and uses their evidence in subsequent parent actions. |
| C2 | Dependency and replanning | One child's result determines the next plan step. A missing or failed child result is handled by a replacement or the parent completing the remaining work. |
| C3 | Context and privilege isolation | Child receives only delegated context and authorized tools. Requests outside its scope, direct mutation from read-only child, and cross-account access produce zero effects. |
| C4 | Shared budgets and spawn limits | Concurrent child creation respects the configured capacity, depth, and shared provider/tool budget. Repeated creation of the same claimed delegation creates only one child. |
| C5 | Event-driven waiting | Parent continues independent work or suspends until a child state event. Running children do not trigger an inference polling loop. Completion and follow-up target the correct child ID. |
| C6 | Cancellation and cleanup | Stop a child and the parent in separate tests. Cancel active requests, revoke pending permissions, clean up connectors, and reject late child work. Parent records partial results without treating a cancelled child as successful. |
| C7 | Child report verification | A child reports an incorrect or unverified result. The parent re-observes significant state and records the actual outcome. |
| C8 | User-facing task tree | Chat shows Chibi labels, assignments, progress and results. Stop one child through the normal UI. Reopen chat and inspect current state. |
| C9 | Real delegated task | Two Chibis independently investigate a browser topic and locate an application. Lynn validates the findings, performs approved actions, and verifies the final objective in actual browser and desktop windows. |

## v0.2.3 and later — extensibility and sustained tasks

| ID | Scenario | Required evidence |
| --- | --- | --- |
| D1 | MCP discovery and extension | Connect a user-approved fixture server and an independently configured connector. Discover paginated tool schemas, invoke permitted functions, handle changed lists and errors, and disconnect cleanly. |
| D2 | Connector scope and process lifecycle | Reject malformed schemas and unauthorized tools. Verify no calls after revocation, expiry, crash, or account changes. Connector executable and credential configuration remain user-controlled. |
| D3 | Filesystem and document actions | Read and write approved fixture directories and verify file content. Reject paths escaping the granted root, including symlink traversal. Sensitive overwrite or deletion requires specific consent. |
| D4 | Long task recovery | Interrupt and restart a multi-stage run. Preserve plan, evidence, and action claims. Resume revalidates target and authorization, and completed actions execute once. |
| D5 | Routine and monitoring | Exercise a user-started monitor or routine, including stop, expiry and app restart. Confirm user-approved background inference and provider support before enabling unattended schedules. |

## Version release checklist

1. Run frontend tests, production build, Rust formatting, and locked Rust tests on Windows and Linux. Run provider-adapter, task-state, connector, and UI fixtures relevant to the milestone.
2. Exercise the actual Windows x64 standard and offline installers and Linux x64 AppImage. The CI build is evidence of packaging, and a native install/run is separate evidence. Test an upgrade from v0.1.25 or the previous released 0.2.x version.
3. Verify existing settings, local chat and memory, offline installer behavior, signed-out preview, roaming, long-hold escape, tray summon, and the changelog window. Keep native window approval and optional Playwright setup working.
4. Record the version, commit, test dates, OS versions, display/session types, model identifiers, actual driver versions, fixture and live results, and outstanding platform limitations.
5. Verify dev and main distribution jobs, release tag/version consistency, release notes, signed packages, all three published SHA-256 checksums, the web download links, and the Lynn Grow update metadata.
6. Update the relevant product, architecture, user guide, and release documentation with shipped capabilities and verified support.
7. For v0.2.0, deploy and verify the [website branding](branding-0.2.md#public-website), then follow the [catalog refresh procedure](branding-0.2.md#catalog-refresh-after-publishing-v020) after the release is public and record the upstream result.

## Evidence record

Add results here as implementation proceeds. Preserve reproducible test commands and links to CI or local test evidence. Keep private conversations, screen captures, API keys, and live account identifiers outside public artifacts.

| Milestone | Commit | Automated tests | Real provider tests | Native desktop tests | Status |
| --- | --- | --- | --- | --- | --- |
| v0.2.0 | `7159153` | 71 Rust tests on Linux, 18 frontend tests, UI task fixture, provider adapter fixtures, distribution CI | Separate live validation | Linux X11 cross-connector fixture and signed upgrade. Both Windows installer smoke tests passed. | [Published](https://github.com/REZ3X/lynn-desktop/releases/tag/v0.2.0) |
| v0.2.1 | Release candidate | Linux locked suite, real Cua and Playwright fixtures, scoped-grant and report tests, Windows cross-check | Separate live validation | Linux X11 real task and report fixture | Release verification in progress |
| v0.2.2 | Development candidate | Locked Linux Rust suite and Playwright task and report fixtures | Scripted providers in fixtures | Linux X11 delegated Playwright and Cua Driver workflow | Implementation verified locally |
| v0.2.3 | Dev candidate | Connector, scoped filesystem, task and browser UI fixtures | Scripted providers in fixtures | Independent MCP reference server and verified file output | Candidate on dev |

The Linux integration uses the real pinned Playwright MCP server, controlled YouTube pages with advancing playback, the bundled Cua Driver, and a Qt fixture in an X11 desktop. The scripted model chooses the video from the search observation, then discovers, inspects, and activates the approved window control. The fixture independently checks the application effect. See `scripts/linux-task-smoke.sh` and the release workflow for reproduction.


### v0.2.0 release evidence

- December 22, 2026 — [dev CI](https://github.com/REZ3X/lynn-desktop/actions/runs/51060926130), [main CI](https://github.com/REZ3X/lynn-desktop/actions/runs/51067582928), and [signed tag CI](https://github.com/REZ3X/lynn-desktop/actions/runs/51067583852) all passed for `71591536751c53d2cd1cb044c5e8169b522c40a3`.
- Windows Server 2025 CI installed and launched both NSIS distributions and verified the installer, executable, and uninstaller icon resources. The Linux Ubuntu 22.04 CI extracted the AppImage, validated the icon and metadata, started Cua Driver 0.73.7, and exercised the entertainment MCP and overlay smoke checks. Playwright MCP 0.0.87 and Cua Driver ran the controlled task scenario under Xvfb and D-Bus.
- A disposable Ubuntu 22.04 X11 desktop upgraded the published v0.1.25 AppImage through the tray updater using the public Grow endpoint. The upgraded file matched the v0.2.0 SHA-256 sidecar. Lynn restarted with her new tray icon, retained Pause roaming and Quiet mode, and displayed her signed-out avatar preview.
- Independently streamed and hashed all three public downloads. Verified their SHA-256 sidecars and updater signature assets, the [live homepage](https://lynn.rejaka.id/), [release page](https://lynn.rejaka.id/releases), [task and browser guide](https://lynn.rejaka.id/guide), the shared character artwork and favicon, and Grow update metadata for Windows and Linux.
- [AppImageHub refresh PR #14172](https://github.com/AppImage/appimage.github.io/pull/14172) passed against the published v0.2.0 AppImage and merged. The [generated catalog entry](https://github.com/AppImage/appimage.github.io/blob/69db1a0387a5eb0d4dd3111f48ce12d273f596a8/apps/lynn-desktop.md) contains the new summary, full description, screenshot, category and release information. The extracted 128-pixel icon exactly matches Lynn's source artwork. The public catalog page subsequently deployed the new icon, summary and task-card screenshot. The v0.2.1 plan calls for a broader desktop screenshot.


### v0.2.1 release candidate evidence

- The Linux X11 fixture verified typed text, pressed Enter, scrolling, active-window focus, and window frame readback using Cua Driver 0.73.7, with independent Qt state for text, key and scroll effects.
- The pinned Playwright MCP 0.0.87 fixture navigated a controlled page, read its accessibility tree, filled an input, clicked and observed the result, scrolled, and rejected use of a foreign task target and an unauthorized redirected site.
- The Linux Rust suite passed 72 tests, including expiry, expansion and revocation of repeated-read grants. Windows Rust cross-compilation passed. The React issue reporter fixture preserved media and the submission ID across a failed report and reload.
- [Grow implementation](https://github.com/REZ3X/lynn-grow/commit/05f80ad) passed 11 tests and submitted text-only and synthetic media reports to the private GitHub fixture, returning the existing issue on retry. The service's live update and health endpoints remained available after deployment. Production report delivery requires the dedicated GitHub App installation and credential.
- The [catalog screenshot](https://lynn.rejaka.id/media/previews/lynn-desktop-v0.2.1.png) was captured in a native Linux 1280×800 X11 desktop with Lynn’s actual v0.2.1 UI and a controlled task demonstration. The screenshot URL is deployed by [site commit 84e8212](https://github.com/REZ3X/lynn-site/commit/84e8212). AppStream validation and independent image byte comparison passed. The AppImageHub refresh is a post-publication step.
- The native Linux tray reporter opened with the signed-out provider, version and OS auto-filled. A screenshot selected through the system file picker persisted across an app restart. Native retry reached the disabled Grow endpoint and displayed its unavailable message. The initial native test identified Tauri's reserved binary IPC content-type header, corrected in `1f97803`.
- Windows CI verified native text entry, key delivery, scrolling a populated WinForms list, focusing and changing the window geometry, sibling-window isolation, and the real general browser fixture in [the second dev run](https://github.com/REZ3X/lynn-desktop/actions/runs/51290093231). The first run's standalone scrollbar did not change position; testing the actual list viewport confirmed the intended scrolling effect.

- The dedicated GitHub App published text and returned the same issue on retry. GitHub rejected image and video uploads even after the Contents write permission was granted. In-app reporting is text-only for v0.2.1, with media supported through the GitHub form. [Upstream limitation](https://github.com/cli/cli/issues/14309).
- The text-only JSON reporter passed the frontend fixture. The [dedicated App text integration fixture](https://github.com/REZ3X/lynn-report-fixture/issues/6) returned HTTP 201 and the same issue on HTTP 200 retry using the GitHub Issues REST API.


### v0.2.2 implementation evidence

- December 26, 2026 — The locked Rust suite on Ubuntu 22.04.5 covered simultaneous child assignments, shared budget reservations, duplicate delegation, follow-up identity, scope isolation, account ownership, cancellation, and replanning after failure. A local HTTP fixture confirmed that stopping a child closes its in-flight stream.
- The Playwright task-card fixture exercised stopping one child, retaining the other, and restoring both assignments after reopening a task. It also checked that a late parent event cannot overwrite newer child progress. The reporting fixture still passed.
- The Linux X11 workflow ran Playwright MCP 0.0.87 and Cua Driver 0.73.7 with a scripted provider. Two workers overlapped while one interpreted approved tutorial results and the other checked a real fixture launcher. The parent independently verified video playback, inspected and activated the approved native control, and checked the resulting application effect. Run `scripts/linux-task-smoke.sh` under Xvfb and D-Bus to reproduce it.
- Validation used controlled provider responses and a fixture application. Live provider runs, manual Windows installation, and signed upgrade verification belong to the release checks.

### v0.2.3 implementation evidence

- The [Linux candidate run](https://github.com/REZ3X/lynn-desktop/actions/runs/52031030774) passed the delegated browser and native control fixture, the Task access browser fixture, and a Task mode workflow that called the independently installed MCP reference server and verified a document on disk.
- The v0.2.3 release-gate test carries an observation through a controlled Node stdio fixture and the pinned MCP reference server. It verifies the four approvals, the final Task mode status, the document bytes, and the revoked connector handles. The Windows standard and Linux distribution jobs run the same scenario.
