# File ownership

Each area has exactly one owner branch. A worker edits only the files its area owns. To change a
file owned by another area, report the exact change to the orchestrator, who relays it.

| Area (branch) | Owns |
|---|---|
| orchestrator (`main`) | `Cargo.toml`, `Cargo.lock` merges, `rust-toolchain.toml`, `.gitignore`, `README.md`, `CLAUDE.md`, `docs/architecture.md`, `docs/ownership.md`, `crates/mh-protocol/src/lib.rs` |
| daemon (`feat/daemon`) | `crates/mh-daemon`, `crates/mh-core` (keep the `Domain`/`Hub`/`Ctx` seams; extend only), `crates/mh-store`, `crates/mh-update`, `crates/mh-client`, `crates/mh-protocol/src/{envelope,state,settings}.rs`, `crates/mh-protocol/Cargo.toml`, `packaging/`, `docs/daemon.md` |
| runtime (`feat/runtime`) | `crates/mh-runtime`, `crates/mh-curator`, `crates/mh-cli`, `skill/`, `crates/mh-protocol/src/{chat,agents,providers,learning}.rs`, `docs/runtime.md` |
| connectors (`feat/connectors`) | `crates/mh-connectors`, `crates/mh-protocol/src/connectors.rs`, `scripts/fetch-mcpjungle.sh`, `docs/connectors.md` |
| browser (`feat/browser`) | `crates/mh-browser`, `crates/mh-h264`, `apps/desktop/src/live/` (live view widget: native H.264 to wgpu texture), `crates/mh-protocol/src/browser.rs`, `scripts/build-voxl.sh`, `docs/browser.md` |
| desktop shell (`feat/desktop-shell`) | `apps/desktop/Cargo.toml`, `apps/desktop/src/{main,app,theme,scenes}.rs`, `apps/desktop/src/theme/`, `apps/desktop/src/shell/`, `apps/desktop/src/ui/` (shared native primitives), `apps/desktop/assets/`, `docs/third-party.md`, `crates/mh-fixtures/src/{lib,chat,providers,learning}.rs`, `crates/mh-fixtures/Cargo.toml`, `docs/desktop.md` |
| desktop panel (`feat/desktop-panel`) | `apps/desktop/src/panel/`, `apps/desktop/src/journeys/`, `crates/mh-fixtures/src/{agents,browser,journeys}.rs`, `crates/mh-journeys`, `crates/mh-protocol/src/journeys.rs`, `docs/journeys.md` |
| desktop settings (`feat/desktop-settings`) | `apps/desktop/src/settings/`, `apps/desktop/src/avatar/`, `crates/mh-fixtures/src/{settings,connectors}.rs`, `crates/mh-i18n` |
| mobile (`feat/ios`) | `apps/ios/`, `crates/mh-push`, `crates/mh-push-relay`, `crates/mh-protocol/src/push.rs`, `docs/ios.md`, `docs/push.md`, `docs/testflight.md` |
| integration (`feat/integration`) | `tests/`, `.github/`, `scripts/check.sh`, `docs/testing.md` |

## Seams that must stay stable

- `mh_core::Domain` (`handle`, `start`, `routes`), `mh_core::Hub` (`emit`, `snapshot`,
  `subscribe`) and `mh_core::Ctx`. Add methods only with default bodies.
- `mh_protocol::{Command, Event}` wrap one enum per domain; `WorkspaceState::apply` routes events
  to each domain reducer. A domain owner may add variants and fields to its own module.
- `crate::live::view(s, agent, w, h, cx)` is the only way desktop code shows a live browser.
- `crate::avatar::chief(&Avatar, size)` renders the Chief's 3D avatar everywhere.
- Desktop modules expose `view(s: &AppState, cx: &mut Cx<AppState>) -> El` style functions and
  scene presets named in `apps/desktop/src/scenes.rs` (one per Journey #6 screen).
- `mh_client::Client` exposes `state()`, `send(Command)` and `poll()`; `Client::offline(state)`
  backs headless scenes with `mh_fixtures::demo()`.
- `Cargo.lock` conflicts are expected; the orchestrator regenerates it on merge.
- New dependencies go in the crate's own `Cargo.toml` with an explicit version.
