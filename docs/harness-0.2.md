# Lynn 0.2.x — agent harness roadmap

Status — [v0.2.0 is published](https://github.com/REZ3X/lynn-desktop/releases/tag/v0.2.0) with the core task harness, character-based app and website icon, and AppImage metadata. The next implementation milestone is v0.2.1, which expands desktop and browser capabilities and adds in-app issue reporting through Lynn Grow. See the [app icon and catalog plan](branding-0.2.md) and [release evidence](harness-0.2-validation.md#evidence-record).

This is the implementation plan. See [reference implementations](harness-0.2-references.md) for the upstream source review and [verification plan](harness-0.2-validation.md) for release evidence. The [0.1.x harness guide](harness-implementation.md) documents the shipped integrations that form the starting point.

## 1. Product outcome

The user can give Lynn a goal in ordinary language. Lynn can break it into steps, choose tools, observe their results, revise her approach, ask for missing information, and keep working until the goal is achieved or a concrete blocker remains. Lynn reports what she actually accomplished, including partial results.

Example request — “Find a good beginner Blender tutorial, play it, and open Blender.”

1. Lynn identifies the desired outcome and checks the available browser and desktop tools.
2. She searches for candidates, examines results, and selects a suitable tutorial.
3. She opens the video and checks that playback has begun.
4. She looks for Blender, requests approval of the target and proposed launch if needed, opens it, and verifies the result.
5. She reports the video title, playback state, and application state. If Blender is missing or autoplay is blocked, she explains the remaining step.

The same harness should handle new combinations of these actions without a dedicated parser for each request. Existing direct media commands, chat, signed-out movement, and avatar controls remain available. Routine movement and attention cues remain local.

## 2. Starting point

| Existing component | Role in 0.2.x |
| --- | --- |
| [harness.rs](../src-tauri/src/harness.rs) | Shared intent types and action validation. Replace the one-action model path incrementally with a tool registry and agent loop. |
| [connection.rs](../src-tauri/src/connection.rs), [gemini.rs](../src-tauri/src/gemini.rs), [response_stream.rs](../src-tauri/src/response_stream.rs) | Existing authentication, provider configuration, streaming, and usage-limit behavior. Extract provider-neutral agent-step responses while preserving provider-specific wire formats. |
| [conversation.rs](../src-tauri/src/conversation.rs) | Account-scoped storage, attachment lifecycle, and action claims. Extend it with agent run and step records. |
| [native_app_driver.rs](../src-tauri/src/native_app_driver.rs) | Bundled Cua Driver, window discovery, process/window revalidation, approval, accessibility inspection, and named clicks. Expand through the same window authority. |
| [mcp_client.rs](../src-tauri/src/mcp_client.rs), [mcp_browser.rs](../src-tauri/src/mcp_browser.rs) | Local MCP transport, deadlines, connector lifecycle, and Playwright browser pilot. Extend tool discovery, cancellation, and browser actions. |
| [entertainment.rs](../src-tauri/src/entertainment.rs), [browser_action.rs](../src-tauri/src/browser_action.rs), [native_entertainment.rs](../src-tauri/src/native_entertainment.rs) | Validated local entertainment, media, browser, and tab operations. Register these as reusable capabilities. |
| [window_sharing.rs](../src-tauri/src/window_sharing.rs), [screen_capture.rs](../src-tauri/src/screen_capture.rs) | Existing source selection, sharing consent, capture policy, and masking. Reuse for authorized visual observations. |
| [main.tsx](../src/main.tsx) and [main.rs](../src-tauri/src/main.rs) | Existing chat, confirmation controls, tray, and Tauri commands. Add task progress, cancellation, and approval handling. |

The 0.1.x lifecycle permits one action per chat turn. Rust already owns target checks and execution, and the provider can receive a result for a final reply. The main change is to let subsequent model steps consume tool results while preserving local authority and durable action claims.

## 3. Runtime architecture

Keep the harness local in Rust. The model makes planning and tool-selection decisions. The runtime owns control flow, permissions, task state, deadlines, connector execution, and the evidence used to verify completion. React renders chat, approval prompts, and progress events without running the agent.

```mermaid
flowchart TD
    U["User goal in chat"] --> S["Lynn task supervisor"]
    S <--> J["Local run journal and task state"]
    S <--> P["ChatGPT or Gemini adapter"]
    S <--> G["Tool registry and permission checks"]
    G --> X["Desktop execution coordinator"]
    X --> C["Cua Driver"]
    X --> B["Playwright MCP"]
    X --> L["Local desktop and media tools"]
    G --> M["Approved MCP connectors"]
    C --> O["Observed results"]
    B --> O
    L --> O
    M --> O
    O --> S
    S <--> H["Chibi Lynn sub-agents"]
    H --> G
    S --> V["Progress, approval, final outcome"]
```

### Agent loop

Each user-directed task creates a run with an objective, explicit completion criteria where available, a user/account binding, an authorization scope, and a resource budget. The initial model step can answer directly, propose a plan, request clarification, or request a tool.

1. Load the task state, relevant conversation, allowed tool definitions, and recent verified observations.
2. Request a model step through the selected provider. Parse complete tool calls and decisions before acting.
3. Validate each call's schema, arguments, target identity, permissions, and remaining budget. Resolve ambiguity with the user.
4. Record the step and reserve its execution before invoking the connector. Execute, observe, and record the actual outcome.
5. Feed the observation into the next model step. Let Lynn revise the plan and choose subsequent actions dynamically.
6. Finish when the goal's required outcomes are supported by evidence. Otherwise ask for approval, clarify, pause on a recoverable issue, or report the concrete blocker.

Simple direct commands can use existing fast paths. Multi-step tasks use the same validated operations through the loop. A terminal model answer alone is insufficient evidence of a desktop action. Each relevant result carries a verification status and an observation or reason.

The runtime tracks model invocations, tool calls, elapsed active time, cancellation, and repeated failures. Start with conservative configurable limits of 20 model calls, 30 tool calls, and 10 minutes of active execution per task. Shared budgets include child agents. Limit approval wait time separately. These are initial engineering defaults to validate with fixtures and real tasks. Extend a budget through an explicit user action and preserve the task's prior evidence. Stop repeating an identical action against unchanged state and offer recovery or a narrower next step.

### Task planning and breakdown

Lynn can create and update a short plan of actionable steps when the objective needs several operations. Store a structured list with stable step IDs, dependencies, expected result, status, owner, and evidence references. Independent steps may run concurrently when their tools and resources allow it. Dependent steps wait for their prerequisites.

Keep the plan editable within the original objective. A new observation can replace, add, or skip steps. The journal records the change and its reason. Simple tasks can finish without a formal plan. The model receives the current plan and task status on each relevant step. The runtime verifies transitions and maintains the source of truth.

| Task state | Meaning |
| --- | --- |
| Queued | Created and waiting for an execution slot. |
| Running | Lynn is reasoning, invoking tools, or verifying outcomes. |
| Waiting for approval | A specific requested capability or action awaits consent. |
| Waiting for input | The user must resolve missing information or ambiguity. |
| Paused | The user stopped progress or a recoverable condition interrupted it. |
| Succeeded | Required outcomes have supporting evidence. |
| Partial | Some requested outcomes succeeded and others remain unavailable. |
| Failed | The run encountered a terminal failure. |
| Cancelled | The user or lifecycle event stopped the run. |
| Interrupted | The desktop app or connector ended unexpectedly. The user can inspect and resume the recorded run. |

Cancellation propagates to inference, connector calls, child agents, and pending approvals. A connector may already have delivered an action when cancellation arrives. Record that uncertainty and inspect current state before proposing another attempt.

### Tool registry and observations

Each capability has a stable local ID, input/output schema, availability probe, scope and risk category, target resolver, execution method, deadline, and possible verification method. Rust translates the provider's tool call into that capability. The registry publishes eligible tools for the active task and supports discovering permitted tools as the objective evolves.

Keep the provider-neutral action/result types independent of individual MCP servers. Each connector reports structured outcomes such as succeeded, sent but unverified, target missing, denied, invalid arguments, timeout, disconnected, or unsupported. Include compact observations and actionable error details. Browser content, accessibility text, tool descriptions, and child-agent reports enter the model as data with provenance. A tool result cannot authorize a subsequent action.

| Capability group | Planned expansion |
| --- | --- |
| Native desktop | Enumerate and identify windows, observe approved accessibility content, focus and launch applications, click controls, type, use supported keys, and scroll. Verify each primitive against the pinned Cua Driver and supported platform before exposing it. |
| Browser | List and inspect shared tabs, navigate, search, extract readable content, click, fill, scroll, and wait for meaningful state. Use Playwright's actual profile/tab approval and local target validation. |
| Local media | Keep current player discovery, target selection, playback controls, and verified outcomes. Add capabilities only when a supported adapter can report meaningful state. |
| Visual observations | Request a source-scoped screenshot when accessibility or browser observations are insufficient, using the existing explicit sharing consent. Respect provider and platform support. |
| Local application and file tasks | Launch a verified application, select user-approved documents, read or write within selected directories, and verify outputs. Introduce these through explicit capabilities in later milestones. |
| MCP extensions | Discover and configure user-approved connectors, expose supported schemas, handle tools changing or disappearing, and enforce the same execution policy. Start with existing built-in connectors and a controlled test server. |

MCP discovery uses tools/list and tools/call through the existing local transport. Add pagination, schema limits, structured errors, cancellation where supported, and tool-list refresh. MCP metadata can describe a tool, while Lynn's policies determine access. An external connector installation requires the user to identify and approve its executable or endpoint. Keep credentials restricted to the connector and allow revocation from Lynn's UI. [MCP tools specification](https://modelcontextprotocol.io/specification/2025-11-25/server/tools)

### Permissions and desktop coordination

A task's authorization derives from the user's request and explicit approvals. Every scope records the account, task, connector, allowed operations, exact target identities, restrictions, and expiry. For ordinary entertainment actions, preserve the existing intent validation and target-selection rules.

The current Cua approval covers one action in an identified native window. Preserve this behavior during initial integration. A later task-scoped approval can cover a visible list of specific operations against a fixed window or tab. The runtime must enforce its exact scope, show the intended effects, and ask again whenever the target or effect expands. Validate this model before making it available. Revalidate process, window, accessibility element, and browser page identity immediately before each action. Approval of a window's inspection does not itself grant typing or clicking. Approval of one browser tab does not grant another.

- Local navigation or focus caused by approved steps may continue within the granted task scope. Crossing into new tabs, domains, windows, files, or connector privileges prompts when the existing grant does not cover the new target.
- Actions involving external communication, submission, purchases, credential entry, destructive effects, or permission changes require specific confirmation. User-entered secrets stay in the application or credential UI.
- Sharing or reading a target and sending its data to the model are distinct permissions. Use existing source consent, minimize observations, and exclude secret or unrelated fields. Observations remain within the originating account and task.
- Account or provider changes, sign-out, app quit, connector disconnect, and explicit cancellation revoke related task authority. A resumed task revalidates stale targets and approvals.

The desktop execution coordinator serializes actions involving the mouse, keyboard, window focus, or the same browser/connector target. Read-only work on independent verified resources may run concurrently. Release locks before asking the user or waiting for a model. If the user changes focus or a target disappears during a sensitive step, pause and re-observe before acting.

### Durable records and recovery

Use the existing SQLite database with additive migrations. Maintain a run linked to its originating chat turn and records for plan steps, tool attempts, outcomes, child tasks, and relevant authorization decisions. Keep compact evidence such as titles, URLs, timestamps, verification states, and file references. Reuse account ownership and chat deletion behavior. Keep screenshots, credentials, and unrelated raw accessibility content out of persistent journals. Raw tool result context is ephemeral by default.

Before a state-changing call, atomically claim its stable attempt ID and record the intended effect. After execution, record its result. A crash between those writes leaves an uncertain attempt. Resume by observing current state, reconciling what happened, and continuing from the remaining objective. A completed action should retain its original result when inference fails. Retry uses the existing run and claims rather than opening a second task.

Context management is part of the harness. Preserve the objective, current plan, remaining budget, active grants, last verified observations, and tool-call/result identifiers when old context is compacted. Keep relevant raw results available within the active run under bounded size limits. Feed only necessary context to the provider, and use concise local summaries for long histories. A summary is descriptive and cannot grant permissions or change recorded evidence.

## 4. Chibi Lynn — sub-agents

Chibi Lynn is the working label for local specialist agents managed by Lynn's supervisor. The user continues speaking to Lynn. Child agents have separate task context, focused objectives, their own progress status, and a common tool interface. Lynn decides when delegation helps, coordinates dependencies, and validates the final combined outcome.

Start with general-purpose workers assigned a narrow role for each task. Useful first roles include a browser researcher, desktop observer, and result verifier. A child can receive a specific question, gather evidence with approved read tools, or independently inspect a result. It returns a structured report with findings, evidence references, uncertainty, and status.

```mermaid
flowchart TD
    L["Lynn — parent goal"] --> A["Chibi Lynn: find candidate tutorials"]
    L --> B["Chibi Lynn: locate Blender"]
    A --> R["Lynn evaluates results and coordinates next steps"]
    B --> R
    R --> D["Approved desktop and browser actions"]
    D --> V["Verify playback and Blender window"]
    V --> F["Report the completed goal"]
```

### Coordination contract

- Model-visible controls create a child task, inspect its status, wait for completion, send bounded follow-up instructions, and cancel it. The runtime assigns unique child and parent run IDs and returns lifecycle events rather than forcing repeated model polling.
- The parent supplies the objective, relevant context, allowed tools and targets, expected return value, and its share of the remaining budget. Child data stays inside that scope. Child grants are the intersection of parent grants and the child's capability restrictions.
- Start with two concurrent child agents, one delegation level, and no child-initiated delegation. Allocate the shared run budget atomically to avoid runaway calls. Begin with read-only children, including read-only browser work only where the browser target can be accessed safely.
- Parent and children may reason in parallel. A desktop action always passes through the same execution coordinator and approval checks. The parent performs state-changing operations in the first Chibi release and can request new approvals on behalf of a child.
- When a child finishes, notify the supervisor and release its resources. Keep completed children available for a focused follow-up within the active run. A parent can continue independent work while waiting. A failed child can be replaced or its remaining work can return to Lynn.
- Cancellation, budget exhaustion, account changes, and connector revocation propagate to descendants. Late responses are ignored for execution. The supervisor records and independently verifies significant child claims before completion.

The task panel shows a Chibi label, its assigned step, progress and outcome, and an option to stop the child. A dedicated animated child character is a later presentation decision.

## 5. Provider integration

Use one provider-neutral interface for model steps and tool results. The current ChatGPT and Gemini implementations continue to own authentication and their own message formats, streaming and error handling. Select a provider and model with verified tool support at run creation. Preserve the provider across the run, including children, unless the user deliberately resumes under a new connection after reauthorization.

- **Sign in with ChatGPT.** Keep streaming HTTP Responses with store disabled and reconstruct the required input context for each invocation. Use supported function/custom tools grouped in namespaces. The runtime performs task continuation, local MCP execution, and Chibi delegation. Hosted MCP, hosted computer use, server-side tool search, and the Responses multi-agent parameter are unavailable in this sign-in route. Confirm the current integration and terms during each milestone. [Sign in with ChatGPT preview limitations](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations)
- **Gemini.** Use the existing API-key connection and supported model. Preserve complete emitted call parts, thought signatures when present, call identifiers, and matching function responses across successive steps. Handle quota and provider policy results consistently with chat. Validate the actual selected model before exposing multi-step tools. [Gemini function calling](https://ai.google.dev/gemini-api/docs/function-calling)

Account and usage limits apply to the parent and its children. Keep the actual request counter in the runtime. Closing chat can leave the user-authorized run active, with a visible task indicator and Stop control. Autonomous scheduled inference or unattended background work beyond a user-started task requires a dedicated opt-in and current provider eligibility review.

## 6. User experience

Regular chat remains the default conversational entry point. For a task, show an expandable card with the objective, live plan steps, short activity messages, pending approvals, and a Stop control. Keep the input available for clarification, steering, or pause. The tray can open the active task or stop it when chat is hidden.

The user should see which window, browser tab, or connector Lynn is using before an action needs approval. A confirmation names the requested action, exact target, and effects. While a task is paused or waiting, show why and give the appropriate resume or cancel control. On completion, distinguish observed outcomes, partial completion, and unverified effects. Keep task journals inspectable without exposing hidden model reasoning or secrets.

Quiet mode continues to suppress unsolicited bubbles and attention gestures. Lynn can show a small, neutral task indicator and use the existing chat for detailed progress. A long task should survive closing the drawer, and reopening chat should show the same live state. Signed-out preview, roaming, saved local history, and browsing existing logs remain available offline. Provider-dependent work pauses when offline, and explicit retry reuses its existing task state. Provider outages remain distinct from local connectivity failures.

### In-app issue reporting (v0.2.1)

Add **Report an issue** to the tray. Open a dedicated report window with a title, steps to reproduce, observed and expected behavior, the installed Lynn version, platform, and AI provider if relevant. The user can report an issue while signed out and without a GitHub account. Match the fields in the existing [GitHub bug report form](../.github/ISSUE_TEMPLATE/bug-report.yml) and improve its attachment field so both reporting paths accept screenshots, screen recordings, and relevant log excerpts.

Let users select or drag and drop PNG, JPEG, GIF, MP4, MOV, and WebM files, preview or remove attachments, and explicitly review what will be sent. Show that the issue and attachments will be public. Keep diagnostics optional and exclude credentials, private chat, and captures unless the user deliberately selects a file. Do not collect or record the screen automatically. Ask for confirmation before submitting and show upload progress, submission errors, and the returned GitHub issue number and link. Preserve the report as a local draft on a failed submission so the user can retry or open the existing GitHub issue form manually.

Extend [Lynn Grow](https://github.com/REZ3X/lynn-grow) with a dedicated HTTPS report endpoint. Grow validates the submission, forwards the report and attachments to `REZ3X/lynn-desktop`, and returns the created issue number and URL. GitHub Issues remains the maintainer's inbox. Use GitHub-hosted attachments if the supported upload mechanism works with the chosen server-side credentials. Verify this directly before implementing uploads and keep a browser-based attachment fallback available if necessary. Keep credentials out of the desktop app and keep report handling independent of AI providers, the task harness, and update delivery. No separate report dashboard or permanent duplicate report archive is planned. [GitHub attachment documentation](https://docs.github.com/en/github-cli/github-cli/attaching-files-with-github-cli)

## 7. Delivery roadmap

Versions are proposed release targets. Each milestone advances only after the matching [verification gates](harness-0.2-validation.md) pass. Land small independently tested changes on dev, then publish the verified milestone through the existing signed release workflow.

| Target | Scope | Exit outcome |
| --- | --- | --- |
| v0.2.0 — core harness | Agent loop, typed registry, task breakdown, persistent state, permissions, task UI, initial Cua/Playwright integration, character-based app and website icon, and AppImage metadata. | The same provider-neutral loop handles distinct multi-step requests and verifies outcomes across connectors. All packages and the public website carry Lynn’s new identity, with catalog refresh verified after publication. |
| v0.2.1 — desktop and browser expansion | Richer native and browser primitives, visual fallback, application launch/management, error recovery, tray-based issue reporting through Grow, and an updated AppImage catalog screenshot. | Lynn completes broader application tasks on Windows and supported Linux desktops with target-specific authorization. Users can submit bug reports with media and receive a GitHub issue link from the app. The catalog shows Lynn in her desktop environment. |
| v0.2.2 — Chibi Lynn | Local sub-agent coordinator, isolated context, shared budgets, parallel read-only tasks, evidence-based aggregation, and live task-tree controls. | Lynn delegates at least two independent subtasks, consumes their results, and completes a run with observable child cancellation and failure recovery. |
| v0.2.3 — extensibility | User-approved MCP connector configuration, scoped filesystem and document tools, capability discovery improvements, and connector lifecycle UI. | A fixture and at least one independently configured MCP connector can be used in a real multi-step task. |
| Later 0.2.x — sustained tasks | Reusable routines, task restart/resume, richer monitoring, and opt-in scheduled or unattended work subject to provider limits. | Long tasks and routines can recover safely, retain state, and report outcomes without repeated actions or unapproved effects. |

### Engineering task breakdown

**H0 — Baseline and provider spike (v0.2.0)**

- [x] H0.1 Record current 0.1.25 behavior and test results. Build representative examples for ordinary conversation, direct commands, native approval, browser sharing, offline retry, and provider limits.
- [ ] H0.2 In isolated fixtures, demonstrate successive function-call/result exchanges with each supported provider. Verify complete-call assembly, model identity, cancellation, and usage errors. Record results and provider limitations.
- [ ] H0.3 Inspect the pinned Cua Driver and actual Playwright connector schemas on Windows and Linux. Map available tools, target handles, and verification observations.

**H1 — Runtime and tool contracts (v0.2.0)**

- [x] H1.1 Introduce run, plan, step, capability, call, outcome, and cancellation types. Add a tool catalog with runtime availability and schema checks.
- [x] H1.2 Extract model-step adapters for ChatGPT and Gemini. Keep current chat paths working during migration and test multi-call result correlation.
- [x] H1.3 Build the observe–act loop with budgets, structured planning, progress checks, and terminal-state logic. Exercise it with a scripted model and fake connectors.
- [x] H1.4 Register existing entertainment, browser, native observation, and Cua action capabilities. Reuse target validation and approval.
- [x] H1.5 Implement desktop coordination and the recoverable-error policy. Demonstrate branching based on an unexpected connector outcome.

**H2 — Authorization, persistence, UI, and release identity (v0.2.0)**

- [x] H2.1 Bind each run to its account, originating turn, capability scopes, and connector targets. Integrate approvals, cancellation, and revocation.
- [x] H2.2 Add SQLite migrations and durable action claims. Test crash windows and restart reconciliation, including uncertain effects.
- [x] H2.3 Add the task card, live plan, approval controls, steering, pause/resume, and tray Stop action. Preserve existing chat, memory, overlay, and updater behavior.
- [ ] H2.4 Add a real cross-connector end-to-end scenario on both supported desktop platforms and both eligible providers.
- [ ] H2.5 Render the bundled Lynn character as the new icon, export Windows and Linux sizes, and apply the artwork to the app, tray, installers, uninstaller, shortcuts, and AppImage. Verify packaged resources and native appearance. Export the matching website wordmark icon and browser favicon.
- [x] H2.6 Add desktop Comment, application category, AppStream description and screenshot to the Linux package. Validate the metadata and extracted icon in CI. See the [app icon and catalog plan](branding-0.2.md).
- [ ] H2.7 Complete the pre-release v0.2.0 gates and publish. Deploy and verify the website’s header icon and favicon. Request an upstream catalog retest, track its resulting PR, and verify the refreshed public listing has the new icon and description.

**H3 — Broader capabilities (v0.2.1)**

- [ ] H3.1 Expand Cua accessibility observation and validated keyboard, text, scroll, focus, and app-management primitives where the pinned driver/platform supports them.
- [ ] H3.2 Generalize approved Playwright tab navigation, content extraction, interaction, and outcome verification.
- [ ] H3.3 Integrate existing source-scoped visual capture as a distinct capability. Add missing-target and ambiguous-control recovery.
- [ ] H3.4 Evaluate scoped task approvals with target/action boundaries, expiry, and visible revocation. Run real native and browser scenarios.
- [ ] H3.5 Add the tray report window, template-aligned fields, optional diagnostics, image and video selection, review, upload progress, retry and the issue receipt. Keep reporting available while signed out.
- [ ] H3.6 Extend Grow with a report submission endpoint, limits, abuse prevention, idempotent retries, and a dedicated GitHub credential. Verify the actual media-upload mechanism and preserve the signed update API.
- [ ] H3.7 Update the GitHub bug report form with an explicit attachment input and verify the complete desktop-to-Grow-to-GitHub flow on both platforms.
- [ ] H3.8 Capture a representative Linux desktop screenshot with Lynn and her task interface, publish it on the website, update the default AppStream screenshot, and request a catalog refresh after release. Follow the [screenshot refresh plan](branding-0.2.md#catalog-screenshot-refresh-for-v021) and complete the v0.2.1 verification gates.

**H4 — Sub-agent orchestration (v0.2.2)**

- [ ] H4.1 Implement a local parent/child task registry, isolated context, scoped tools, shared budget reservation, and state notifications.
- [ ] H4.2 Expose spawn, status/wait, follow-up, and cancel as typed local capabilities. Add completion delivery and prevent duplicate child creation on retry.
- [ ] H4.3 Run independent children concurrently, serialize desktop interactions, combine evidence, and handle child failure or cancellation.
- [ ] H4.4 Display Chibi Lynn tasks and stop controls. Verify context isolation, task ownership, privilege intersection, and the cross-tool delegated workflow. Complete the v0.2.2 gates.

**H5 — Extension support and ongoing tasks (v0.2.3+)**

- [ ] H5.1 Extend MCP discovery and lifecycle management with connection configuration, schema validation, tool changes, revocation, and fixture tests.
- [ ] H5.2 Add user-selected filesystem scope and verified document outputs. Validate custom MCP connector isolation and expose capability settings.
- [ ] H5.3 Explore longer-running routines, monitoring, and resumption. Gate scheduled inference on user consent and provider support.

## 8. Reference design rule

Use the open-source references to resolve difficult implementation questions. Codex provides the closest Rust architecture for a task supervisor and child-agent lifecycle. OpenCode provides event-driven child coordination. Deep Agents provides task planning, bounded context, and delegation patterns. The OpenAI Agents SDK provides a compact reference for a bounded model/tool loop. Lynn's existing Rust integrations remain the execution layer, and the project retains its own implementation and product identity. Record source revisions and licensing decisions before incorporating code. [Detailed source review](harness-0.2-references.md)
