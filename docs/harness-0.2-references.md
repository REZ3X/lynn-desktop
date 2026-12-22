# Agent harness reference implementations

This review records concrete open-source source files and the patterns selected for Lynn's [0.2.x harness](harness-0.2.md). The commit links below identify the reviewed revisions, so later upstream changes can be examined separately. Each upstream license permits learning from its design. Review the actual file's license and any third-party notices before reusing code.

## 1. OpenAI Codex — primary Rust reference

Repository [openai/codex](https://github.com/openai/codex). Apache-2.0 license. Reviewed commit `260a94b3609ae191c34b30b38e1132f6b4a22937`.

| Source | Observed implementation | Application to Lynn |
| --- | --- | --- |
| [session/turn.rs](https://github.com/openai/codex/blob/260a94b3609ae191c34b30b38e1132f6b4a22937/codex-rs/core/src/session/turn.rs) | The turn repeatedly samples the model, processes tool outputs, and determines whether another step is needed. It includes cancellation and budget handling. | Build a provider-neutral run loop whose next step depends on runtime observations. |
| [agent/control.rs](https://github.com/openai/codex/blob/260a94b3609ae191c34b30b38e1132f6b4a22937/codex-rs/core/src/agent/control.rs) | A per-session controller coordinates a local agent tree, spawning, delivery, interruption, and completion. | Implement a supervisor with separate child IDs, state, and lifecycle controls. |
| [agent/control/spawn.rs](https://github.com/openai/codex/blob/260a94b3609ae191c34b30b38e1132f6b4a22937/codex-rs/core/src/agent/control/spawn.rs) | Child creation accounts for parent context, tool inheritance, descendants, and available execution slots. | Allocate child capacity before starting a worker. Restrict inherited context and tools to the task. |
| [agent/control/budget.rs](https://github.com/openai/codex/blob/260a94b3609ae191c34b30b38e1132f6b4a22937/codex-rs/core/src/agent/control/budget.rs) and [watch.rs](https://github.com/openai/codex/blob/260a94b3609ae191c34b30b38e1132f6b4a22937/codex-rs/core/src/agent/control/watch.rs) | Shared budget accounting and subscriptions to agent status. | Count parent and child work together, notify the supervisor when a child changes state. |

Codex is the primary architectural model because Lynn already uses Rust and local tools. Its agent runtime has broader coding and session orchestration needs. Start with the smallest supervisor that can handle Lynn's desktop tasks. Codex's shell, filesystem, and repository permissions do not establish authorization for GUI inputs against Lynn's desktop.

## 2. OpenCode — event-driven child sessions

Repository [anomalyco/opencode](https://github.com/anomalyco/opencode). MIT license. Reviewed commit `cbb2af0d02a7cffc29e4e43e4e5903e13d4eb249`.

| Source | Observed implementation | Application to Lynn |
| --- | --- | --- |
| [subagent.ts](https://github.com/anomalyco/opencode/blob/cbb2af0d02a7cffc29e4e43e4e5903e13d4eb249/packages/core/src/tool/plugin/subagent.ts) | Spawns a background child session with its own session ID. Subsequent instructions can address that child, and completion is sent to the parent. It checks delegation depth and permissions. | Give every Chibi an independent context, unique handle, and event-based lifecycle. |
| [tools documentation](https://github.com/anomalyco/opencode/blob/cbb2af0d02a7cffc29e4e43e4e5903e13d4eb249/services/site/src/docs/content/tools.mdx) | Describes asynchronous subagent communication and task tools. | Expose a small local spawn, wait, message, and cancel interface. Keep the parent working on independent steps. |
| [permissions documentation](https://github.com/anomalyco/opencode/blob/cbb2af0d02a7cffc29e4e43e4e5903e13d4eb249/services/site/src/docs/content/permissions.mdx) | Tool access has explicit action and resource rules. Custom child agents may have their own permission configurations. | Lynn must intersect child capabilities with the parent's task authorization. The shared physical desktop requires stricter target and input coordination. |

The key lesson is that completion notifications avoid repeated inference requests devoted to waiting. The child reports an outcome; the parent decides what work remains.

## 3. LangChain Deep Agents — planning and delegation

Repository [langchain-ai/deepagents](https://github.com/langchain-ai/deepagents). MIT license. Reviewed commit `639b7b690237d628ceab2fbcb0598295af11f377`.

| Source | Observed implementation | Application to Lynn |
| --- | --- | --- |
| [graph.py](https://github.com/langchain-ai/deepagents/blob/639b7b690237d628ceab2fbcb0598295af11f377/libs/deepagents/deepagents/graph.py) | Composes the model, tools, permissions, subagent middleware, and summarization into a harness. | Keep planning, provider adapters, tools, and permissions composable within Lynn's runtime. |
| [subagents.py](https://github.com/langchain-ai/deepagents/blob/639b7b690237d628ceab2fbcb0598295af11f377/libs/deepagents/deepagents/middleware/subagents.py) | Implements a delegated task interface, with isolated context by default and explicit handling of forked context and delegation limits. | Give a child the minimum objective and evidence needed. Return a compact report to the parent. |
| [async_subagents.py](https://github.com/langchain-ai/deepagents/blob/639b7b690237d628ceab2fbcb0598295af11f377/libs/deepagents/deepagents/middleware/async_subagents.py) | Provides asynchronous child launch, monitoring, and updates for remote runs. | Apply the lifecycle concept to local Rust workers, avoiding a new hosted orchestration dependency. |
| [summarization.py](https://github.com/langchain-ai/deepagents/blob/639b7b690237d628ceab2fbcb0598295af11f377/libs/deepagents/deepagents/middleware/summarization.py) and [test_subagents.py](https://github.com/langchain-ai/deepagents/blob/639b7b690237d628ceab2fbcb0598295af11f377/libs/deepagents/tests/unit_tests/test_subagents.py) | Context reduction and focused delegation tests. | Preserve the current goal, plan, evidence, and permission bindings during context reduction. Test child isolation before expanding access. |

The [Deep Agents overview](https://github.com/langchain-ai/docs/blob/main/src/oss/deepagents/overview.mdx) also describes structured to-do state, used for task breakdown and progress. Lynn's task list should carry executable states and evidence, with the model able to update its plan when the environment changes.

## 4. OpenAI Agents SDK — bounded loop and agent composition

Repository [openai/openai-agents-python](https://github.com/openai/openai-agents-python). MIT license. Reviewed commit `48b36fdcb390ad987e63d5084b73e45d2baef90f`.

| Source | Observed implementation | Application to Lynn |
| --- | --- | --- |
| [run.py](https://github.com/openai/openai-agents-python/blob/48b36fdcb390ad987e63d5084b73e45d2baef90f/src/agents/run.py) | The runner repeats model invocations after tool results or handoffs and enforces an iteration limit. It exposes interruption and lifecycle handling. | Keep the loop bounded and return an explicit terminal state. Test it independently from the desktop. |
| [agent.py](https://github.com/openai/openai-agents-python/blob/48b36fdcb390ad987e63d5084b73e45d2baef90f/src/agents/agent.py) | An agent can be called as a tool with its own execution configuration and turn limit. | Use typed delegation calls and allocate child budgets from the parent. Keep Lynn in charge of the final task. |

The SDK's loop is a smaller reference than a complete coding application. Use it to reason about termination, error propagation, and model-independent composition.

## 5. Protocol and provider constraints

- [MCP tool protocol](https://modelcontextprotocol.io/specification/2025-11-25/server/tools) specifies discovery, invocation, result structures, and tool-list change notifications. Lynn adds connector-level and target-specific authorization.
- [Sign in with ChatGPT preview limitations](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations) allow custom local function tools in supported requests. Hosted MCP, native computer-use tools, server-side tool search, and the Responses multi-agent field are unavailable through this route. Lynn should coordinate local connectors and local child runs through its own Rust supervisor.
- [Gemini function calling](https://ai.google.dev/gemini-api/docs/function-calling) describes structured calls, responses, and function-call continuation. Validate the actual configured model and preserve its complete call metadata through the agent loop.
- [Current Lynn Cua Driver setup](native-app-control.md) and [Playwright setup](playwright-browser.md) define the integration versions and existing authorization boundaries. Their current installed tool schemas and real application behavior determine which primitives Lynn can safely expose.

Reference integration checklist for each engineering milestone:

1. Identify the upstream file and behavior relevant to the task.
2. Reproduce the pattern with a small local fixture. Verify provider and operating-system compatibility.
3. Adapt it to Lynn's existing interfaces and desktop target policies.
4. Record the chosen design and any code reuse, including license and attribution.
5. Add the corresponding acceptance evidence to the [verification plan](harness-0.2-validation.md).

## 6. Issues to avoid from the start

| Failure mode | Design decision |
| --- | --- |
| Endless model/tool loop | Track actual progress, limit retries, and enforce shared run and child budgets. |
| Repeated click after timeout or app crash | Claim attempts before dispatch and reconcile uncertain outcomes with a fresh observation. |
| Duplicate or recursively spawned workers | Stable child IDs, atomic capacity reservation, depth limit, and idempotent creation. |
| Permission inherited beyond the parent's task | Scope intersection, target revalidation, and explicit approval for expansion. |
| Workers fighting over the mouse or window focus | Shared coordinator with exclusive desktop interaction and independent read-only work. |
| Stale plan after new observations | Keep mutable plan state with evidence-backed transitions. |
| Context compaction loses task intent or authority | Preserve the objective, grants, outstanding calls, evidence, and budgets outside model-generated summaries. |
| Repeated polling or unnecessary provider cost | Subscribe to status events, let the parent do independent work, and track total provider requests. |
| Unsupported model/provider feature | Verify the real provider exchange and expose capabilities only when supported. |
| Unverifiable claims from tools or workers | Track provenance and effect status, recheck state, and require evidence for completion. |
