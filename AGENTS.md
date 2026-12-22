# Lynn desktop

Lynn is a desktop companion with one character, one local conversation and a tray-first interface. Her presence comes from movement, short text replies and small entertainment actions. Her name and manner stay consistent across the avatar, wizard, tray and chat.

## Read before changing behavior

| File | Decisions it holds |
| --- | --- |
| [Product](docs/product.md) | First release scope, user flows and product boundaries |
| [Design and character](docs/design.md) | How Lynn moves, speaks and looks |
| [Architecture](docs/architecture.md) | Native windows, Sign in with ChatGPT, local data and tool authorization |
| [Development plan](docs/development.md) | Build order and evidence for each milestone |
| [0.2.x agent harness roadmap](docs/harness-0.2.md) | Current agent runtime, planning, Chibi Lynn sub-agents, permissions, and release milestones |

## Working rules

- Start from the current milestone or the user’s request. Inspect existing code, tests and assets before introducing new structure. Keep implementation and the relevant source of truth in sync when behavior changes.
- Keep the app self-contained. Use the local Rust runtime for credentials, storage, OS integration and action execution. React owns the visible UI and avatar presentation.
- Use Lynn’s own identity, app assets and infrastructure. Farra Desktop can inform how the overlay and motion work. Verify the rights for any reused code or asset before placing it in a public release.
- Prefer a small, complete interaction over new frameworks or general-purpose integrations. Every visible element should help the user interact with Lynn, understand her state or change a setting.
- Use mocked authentication and service responses for routine tests. Verify native overlay changes on Windows and record the observed behavior. Treat a browser preview as evidence for rendering and UI only. Keep private chat and captures, credentials and live account identifiers out of version control and shared test artifacts.
- End work with the checks actually run and any remaining verification. Mark a milestone complete only when its exit evidence exists.
