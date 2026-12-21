# Desktop client

Native Rune client (`apps/desktop`, binary `mango-harness`). No webview.

## Run

```sh
cargo run -p mango-harness-desktop            # connects to the daemon, see docs/daemon.md
cargo run -p mango-harness-desktop -- --demo  # prototype data, no daemon
cargo run -p mango-harness-desktop -- --list-scenes
cargo run -p mango-harness-desktop -- --snap main-chat.png --scene main-chat --settle
cargo run -p mango-harness-desktop -- --snap main-chat-light.png --scene main-chat-light --settle
```

Every scene in `src/scenes.rs` exists twice: `<name>` renders dark and `<name>-light` renders light.
Both start from `mh_fixtures::demo()` with the clock fixed at `mh_fixtures::NOW_MS` (UTC), so a
snapshot is the same on every machine that has the same fonts. Snapshots are 1440x900 at 2x.

## Structure

| Path | Role |
|---|---|
| `src/app.rs` | `AppState`, root view, overlay order, toast, time, images, polling |
| `src/theme.rs` | Color tokens for dark and light |
| `src/ui/` | Shared primitives, see below |
| `src/shell/` | Topbar, chat, composer, learning popover |

The root paints, from back to front: chat and panel, `panel::overlays`, `journeys::view`,
`settings::view`, topbar, toast. The topbar stays above every scrim. An overlay module positions
itself with `pin` relative to the window.

## State helpers

- `s.tokens()` and `s.dark()` follow `settings.general.theme`; `System` follows the OS.
- `s.notify("Copiado", tx)` shows a toast for 2.4 s. A command the daemon rejects shows one too.
- `s.ready` is false until a live client has the first snapshot. Do not draw an empty state before it.
- `s.now_ms(cx)` is the time to use for ages and countdowns, and `s.local_time(ms)` its local date.
  Scenes freeze both at `mh_fixtures::NOW_MS` in UTC. With a live client the view rebuilds every
  minute; a view that shows seconds also calls `cx.wake_at_unix(next_second)`.
- `s.images` is the shared `rune::ImageCache`. Its images repaint the window when they finish loading.

## Primitives (`crate::ui`)

Each returns an `El`; add `.on_press(...)` and layout at the call site. Every interactive element
takes a unique `key`.

| Function | Use |
|---|---|
| `Button::new(key, label).kind(..).small().icon(..).build(&t)` | Primary, Success, Outline and Ghost buttons |
| `icon_button`, `text_button` | Icon only (with tooltip) and plain text actions |
| `switch`, `tab`, `Select` | Toggles, flat underline tabs, dropdown with its menu |
| `text_field`, `text_area`, `search_field` | Inputs bound to a `rune::TextEdit` |
| `popover_surface` + `dismissable` | Floating surface that closes on Esc and outside press, and returns focus to its trigger. Attach it with `trigger.portal(ui::POPOVERS, surface.anchored(..))` so no scroll area clips it |
| `menu_item`, `menu_label` | Rows inside a popover |
| `toast`, `scrim`, `hairline`, `vline`, `dot`, `usage_ring` | Surfaces and marks |
| `sans`, `mono` | `TextStyle` from size, weight, line height and tracking in em |
| `icons::*` | Icon set, used with `rune::icon(&icons::NAME, size).color(..)` |

Tooltips use `El::help("text")`; the root sets their look.