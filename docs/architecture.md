# Mango Harness architecture

Mango Harness is a single workspace where the owner talks to one main agent (the Chief) and the
Chief routes work to deployed agents per project folder (`#folder`). Every device (desktop,
mobile, CLI) sees the same state.

## Processes

| Process | Crate / app | Role |
|---|---|---|
| `mango-harnessd` | `crates/mh-daemon` | Thin daemon: communication and session persistence only |
| `mango-harness` | `apps/desktop` | Native desktop client (Rune, Rust + wgpu + Taffy) |
| mobile companion | `apps/ios` | Native iOS app (Swift, SwiftUI) |
| `mh-push-relay` | `crates/mh-push-relay` | Stateless APNs relay on the VPS; holds the Apple key so daemons do not |
| `mh` | `crates/mh-cli` | CLI the Chief skill uses to dispatch and report |
| `voxl` | bundled child of the daemon | Browser display streaming (H.264 over one WebSocket) |
| `mcpjungle` | bundled child of the daemon | Global MCP gateway shared by the Chief and every agent |

## State and sync

- One event-sourced workspace state (`mh_protocol::WorkspaceState`), persisted by the daemon in
  SQLite. Clients get a `Snapshot` then ordered `Event { seq }` deltas over one WebSocket and
  apply them with the same reducers (`WorkspaceState::apply`). Reconnects resume from `last_seq`.
- No machine separation: devices are clients of one workspace, never namespaces.
- Commands from clients are `Command { id, command }`; the daemon routes each domain command to
  its `mh_core::Domain` service, and services emit events through `mh_core::Hub`.

## Domains

| Domain | Protocol module | Service crate |
|---|---|---|
| chat, agents, providers | `chat.rs`, `agents.rs`, `providers.rs` | `mh-runtime` |
| learning (Autoaprendizaje) | `learning.rs` | `mh-curator` |
| connectors (MCPJungle) | `connectors.rs` | `mh-connectors` |
| browser (voxl) | `browser.rs` | `mh-browser` |
| settings | `settings.rs` | `mh-store` |
| journeys | `journeys.rs` | `mh-journeys` |

## Invariants

1. The daemon only communicates and persists sessions. It never modifies a provider's harness,
   never injects prompts or hooks, and ships nothing like `mango-tools`. The only context passed
   to the Chief is what the owner writes in Settings > `Reglas y skill` (rules + one skill) and
   the Chief and project instructions.
2. Providers run through their own CLIs over the Agent Client Protocol; sessions persist and
   resume. Auto-compaction (Settings > Reglas y skill, 70-90 %, default 80 %) is preserved from
   Mango ADE.
3. Silent lockstep auto-update: client, daemon and bundled `voxl` (and `mcpjungle`) update
   together from one signed bundle, with zero notifications and no version mismatch. A client
   whose build differs from the daemon's is updated before it may sync.
   The iOS app cannot replace its own binary, and already-running agent shells may invoke an older
   `mh` CLI during a daemon update, so for mobile and CLI only `PROTOCOL_VERSION` must match; it
   is bumped for breaking wire changes only.
4. Browser: `voxl` streams each active agent display; native H.264 decode into a wgpu texture on
   desktop, VideoToolbox on iOS. `Take control` is gated in the daemon's WebSocket proxy (input
   frames dropped unless the owner holds control). One shared persistent browser profile.
   Never name the automation library in the UI and never claim anti-bot evasion.
5. Connectors: one global self-hosted MCPJungle endpoint for the Chief and every agent, with
   per-tool access control. Slack exposes `slack_send_message_draft` only; `slack_send_message`
   and `slack_schedule_message` are blocked in the gateway. Every server is added the same way, with
   a URL or a command and optional credentials typed in Settings. Catalog rows are data only: no
   code path for one vendor, except the Slack policy.
6. Chief self-learning: a configurable lightweight provider/model reviews each finished task in
   the background and enriches `Memorias` and `Wiki` without blocking the chat.
7. UI: no `ACP`/`ACPs`/`acp:` text anywhere visible (say `Provider`/`Proveedor`); no nested
   bordered cards (borders only on real controls and floating containers); no results, diffs,
   screenshots or waiting inside the chat stream; title `Mango Harness` with no extra tag.
8. Push notifications are communication only: the daemon sends them through `mh-push`, never for
   app updates, and never to a device the owner is already using.
9. Never send Slack messages by any means. Drafts only (`slack_send_message_draft`).
   This holds on every path an agent has: the connectors endpoint, the MCP servers and commands of the
   provider's own CLI, and the browser. The runtime starts each provider session with permission
   rules for that session only, which is not a harness change under invariant 1: no prompt, no hook,
   and the owner's files stay untouched. A provider that cannot take those rules does not start.
10. Performance, virtualization and caching: every scrollable chat, log, file view or long list
    must virtualize offscreen items (`virtual_rows` / `LazyVStack`) and memoize unchanged rows
    (`memo`) so frame time stays bounded for 60/120 fps regardless of history length. Derived text
    transforms (Markdown parsing, plain text for accessibility, mention segmentation, syntax
    highlighting) must be cached. Continuous animations (avatars, working indicators, timers) must
    bind through live primitives (`LiveRev`, `LiveText`, `Live<Color>`) without triggering global
    view rebuilds, animate only active elements, and schedule zero ticks while idle.
11. CLI parity: every new user-facing feature or domain command must expose `mh` CLI commands
    (`crates/mh-cli`) over the daemon protocol so the Chief can inspect and manage it without ever
    touching `workspace.sqlite3` or storage files directly (for example `mh watcher`, `mh connector`,
    `mh agent`, `mh group`, `mh project`). Never print secrets in CLI output or logs.

## Language

- English and Spanish. English is the default for new installs and the fallback for an unknown code.
- `settings.general.language` (`en`, `es`) is the only source. It is synced, so every device and the
  daemon use the same language, and a change applies at once without a restart.
- The desktop keeps a copy of the last synced language and theme on the device and uses it only until
  the first snapshot. It is not a setting: only a snapshot or a settings change writes it.
- `crates/mh-i18n` holds `Lang` and `Text { en, es }`. Each area keeps its own texts, both languages
  side by side, so a missing translation does not compile. The iPhone app uses a String Catalog.
- What the workspace state stores is neutral (ids and enums) and each client translates it. What the
  daemon writes for the owner once, such as an error, uses the current language.
- Text that only agents read (`mh` output, the skill, prompts) and logs are English only. What the
  owner or an agent wrote is never translated.

## Endpoints (daemon, default `127.0.0.1:4870`, tailnet bind configurable)

| Path | Owner | Purpose |
|---|---|---|
| `GET /v1/ws` | daemon | Sync socket: `ClientMsg`/`ServerMsg` as JSON text frames |
| `POST /v1/pair` | daemon | Trades a one-time pairing code for a phone's own token; the only path that needs no token |
| `GET /v1/browser/{agent}/stream` | browser | WebSocket proxy to that agent's `voxl` (input gated by `Take control`) |
| `GET /v1/browser/{agent}/screenshot`, `/record`, `/wait?idle=300` | browser | voxl agent endpoints |
| `/v1/journeys/...` | integration | Journey screenshots and assets |
| `GET /v1/update/...` | daemon | Lockstep bundle for clients |

Clients authenticate with `Authorization: Bearer`, or `?token=` on WebSockets. The desktop and the
CLI use the owner's token from `~/.config/mango-harness/token`; each paired phone has its own token,
which the owner revokes from Settings. Data lives in `~/.local/share/mango-harness/`.

Each provider session gets its own token (`Hub::issue_agent_token`), so the daemon knows whether the
owner or an agent sent a command (`mh_core::Sender`, `Domain::handle_from`). Only the owner, or the
Chief on the owner's word, decides a gate. Agents cannot change settings, connectors or devices. This
gives every command a name; it is not a wall against a hostile process of the same user.

An iPhone can run an older build than the daemon, so a command that replaces a whole struct keeps
the stored value of any field the client did not send.
