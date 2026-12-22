# Desktop client

Native Rune client (`apps/desktop`, binary `mango-harness`). No webview.

## Run

```sh
cargo run -p mango-harness-desktop            # connects to the daemon, see docs/daemon.md
cargo run -p mango-harness-desktop -- --demo  # prototype data, no daemon
cargo run -p mango-harness-desktop -- --list-scenes
cargo run -p mango-harness-desktop -- --demo --snap main-chat.png --scene main-chat --settle
cargo run -p mango-harness-desktop -- --demo --lang es --snap chat-es.png --scene main-chat-light --settle
```

Every scene in `src/scenes.rs` exists twice: `<name>` renders dark and `<name>-light` renders light.
Both start from `mh_fixtures::demo_in(lang)` with the clock fixed at `mh_fixtures::NOW_MS` (UTC), so a
snapshot is the same on every machine: the text fonts are bundled, and only emoji come from the
system. Snapshots are 1440x900 at 2x.

Scenes are in English. `--lang es` shows them in Spanish, as in the prototype, and needs `--demo`.
Texts and their translation: `docs/i18n.md`.

## Structure

| Path | Role |
|---|---|
| `src/app.rs` | `AppState`, root view, overlay order, toast, time, images, polling |
| `src/theme.rs` | `Tokens`: colors of the app surfaces (canvas, panel, drawer, bubble), from the prototype |
| `src/theme/board.rs` | `Tokens::board`: BoardUI's tokens for every control, see below |
| `src/ui/` | Shared primitives, see below |
| `src/shell/` | Topbar, chat, composer, learning popover |

The root paints, from back to front: chat and panel, `panel::overlays`, `journeys::view`,
`settings::view`, topbar, toast. The topbar stays above every scrim. An overlay module positions
itself with `pin` relative to the window.

## State helpers

- `s.tokens()` and `s.dark()` follow `settings.general.theme`; `System` follows the OS. Before the first
  snapshot they, and `s.lang()`, use the copy in `look.json`, next to the client's outbox. `shell/look.rs`
  writes it when the synced language or theme changes. A value it cannot read is the default.
- `s.notify(texts::COPIED.get(s.lang()), tx)` shows a toast for 2.4 s. A command the daemon rejects shows one too.
- `s.ready` is false until a live client has the first snapshot. Do not draw an empty state before it.
- `s.now_ms(cx)` is the time to use for ages and countdowns, and `s.local_time(ms)` its local date.
  Scenes freeze both at `mh_fixtures::NOW_MS` in UTC. With a live client the view rebuilds every
  minute; a view that shows seconds also calls `cx.wake_at_unix(next_second)`.
- The composer draft (text and reply target), the open message edit and the notes of "Request changes",
  each with the gate it answers, are in `draft.json`, next to the client's outbox, mode 0600.
  `shell/draft.rs` writes them at most once per second and on quit. What is sent, and a
  cancelled reply or edit, leaves the file at once, and an empty file is removed. A cancelled note
  stays. An edit whose message no longer exists, or a note whose agent no longer exists, is dropped
  after the first snapshot. A silent update replaces the program without a quit, so up to one second
  of typing can be lost.
  While the client configuration cannot be read there is no data folder, and nothing is saved.
- `s.client.queued()` has the messages the daemon has not answered. The chat draws them last and faded,
  with "Waiting" while there is no connection.
- `s.images` is the shared `rune::ImageCache`. Its images repaint the window when they finish loading.

## Primitives (`crate::ui`)

Each returns an `El`; add `.on_press(...)` and layout at the call site. Every interactive element
takes a unique `key`.

| Function | Use |
|---|---|
| `Button::new(key, label).kind(..).size(..).leading_icon(..).build(&t)` | `ButtonKind` Primary, Secondary, Ghost, Danger in `ButtonSize` Medium, Small, Xs. `Button::icon_only(key, label, icon)` for a square one |
| `LinkButton::new(key, label).kind(..).size(..).build(&t)` | Text action without a box, underlined on hover |
| `close_button(&t, key, label, CloseSize::Xs)` | Round dismiss button, `Xxs` to `Md` |
| `icon_button` | Quiet icon with a tooltip, no box until hover |
| `switch`, `tab`, `Select` | Toggles, flat underline tabs, dropdown with its menu |
| `text_field`, `text_area`, `search_field` | Inputs bound to a `rune::TextEdit`. The search has a clear button, and Esc empties it |
| `secret_field` | Masked input bound to a `rune::SecretInput`: no copy, no undo, wiped from memory when it is dropped |
| `field_label`, `input`, `field_box`, `area_box` | Parts of a field: label, styled text, and the box with its hover and focus borders. A new kind of field uses the same box |
| `chip(&t, label, ChipColor::Lime)`, `chip_button` | Small label, and one that can be pressed |
| `composer_card`, `composer_add`, `composer_mic`, `composer_send`, `with_tokens` | Box of a message field, its round buttons, and its `#folder` tokens |
| `popover_surface` + `dismissable` | Floating surface that closes on Esc and outside press, and returns focus to its trigger. Attach it with `trigger.portal(ui::POPOVERS, surface.anchored(..))` so no scroll area clips it |
| `menu_item`, `menu_label` | Rows inside a popover |
| `toast`, `scrim`, `hairline`, `vline`, `dot`, `usage_ring(&t, id, pct, RingSize::Md)` | Surfaces and marks |
| `body_medium()`, `caption_1_semibold()`, ... | BoardUI's type scale, for controls |
| `sans`, `mono` | `TextStyle` from size, weight, line height and tracking in em, for prototype text |
| `shadowed(el, &t.board.shadow_xs)` | BoardUI's elevation shadows |
| `icons::*` | Remix Icon set, used with `rune::icon(&icons::NAME, size).color(..)` |

Tooltips use `El::help("text")`; the root sets their look.

## BoardUI port

The prototype decides layout, content and copy. BoardUI decides how every control looks and behaves,
and its values are ported to Rust. Screens never draw their own control: they call `crate::ui`.

- `board.rs` holds each token on one line, `name = light, dark`, with BoardUI's name in snake case.
  It has the tokens of every component in the table below, ported or pending. `color-mix` is computed,
  not copied as a hex value.
- Text is Geist and code is Geist Mono, in place of BoardUI's Inter and JetBrains Mono. Sizes, line
  heights, weights and letter spacing are BoardUI's. Regular, medium and semibold are bundled in
  `apps/desktop/assets/fonts`, so do not ask for bold. Rune takes emoji, Japanese and any other
  character that Geist lacks from the system fonts, so `FAMILIES` needs no fallback names.
- `--scene ui-gallery` and `--scene ui-gallery-fields` draw every ported control, and `-light` draws them
  in light. A new family adds its section or its page in `ui/gallery.rs`.
- Icons are drawn on a 24 px grid with padding, so use BoardUI's sizes: 20, 18, 16 or 14.
- Sources and licenses: `docs/third-party.md`.

| Screen element | BoardUI component | Rune function | State |
|---|---|---|---|
| Dialog and form buttons, Open PR, Take control | Button | `Button` | ported |
| Copy, Edit, Reply, Regenerate, Manage | Link Button | `LinkButton` | ported |
| Close of the learning popover and of the reply | Close Button | `close_button` | ported |
| Topbar and "More actions" icons | Action button of Agent Chat | `icon_button` | ported, except its disabled look |
| Composer box and its add, voice and send buttons | Composer Panel | `composer_card`, `composer_add`, `composer_mic`, `composer_send` | ported |
| Text fields, edit box, project search | Input, Textarea, Search Field | `text_field`, `text_area`, `search_field` | ported |
| `#` project picker | Token Input | `with_tokens`, `shell/picker.rs` | ported, its menu is pending |
| Folder and routing chips | Chip | `chip`, `chip_button` | ported |
| Working and thinking states | Spinner, Agent Thinking | | waits for the owner |
| Usage rings and popover | Progress ring, Agent Limits Card | `usage_ring` | ported |
| Popovers, menus, drawer, toast | Popover, Dropdown, Context Menu, Drawer, Toast | `popover_surface`, `menu_item`, `toast` | pending |
| Status dots, nested agents, loading, theme choice | Status Dot, Tree View, Skeleton, Segmented Control | `dot` | pending |
| Settings window | Modal | `scrim` | pending |
| Toggles, dropdowns, tabs, tooltips, lines | Switch, Select, Tabs, Tooltip, Divider | `switch`, `Select`, `tab`, `tooltip_look`, `hairline` | pending |

`ButtonKind::Outline`, `ButtonKind::Success`, `Button::small`, `large`, `padding` and `icon`,
`text_button` and the repeated icon names at the end of `icons.rs` only keep old calls working. Each
area moves to the names above, and then they go. Two of them changed their look:

- `Success` is now `Primary`, because BoardUI has no success button.
- `Ghost` is now a tinted blue button. For a quiet action use `Secondary` or `LinkButton`.

Differences from BoardUI:

- The underline of a link is a drawn line, so it does not skip descenders.
- The label of a pressed button sits half a point higher, because Rune places text on whole pixels.
- The focus ring of a `Button` appears at once. BoardUI fades it in over 150 ms.
- With reduced motion BoardUI drops the color fades of a `Button`. Rune keeps them short.
- The clear button of a search and the arc of a usage ring change at once. BoardUI fades and moves them.
- The icon of a `#folder` token is 13 pt with a gap of 3, because Rune sizes it from the text. BoardUI
  uses 14 and 4.
- The `#` menu keeps the prototype's place above the composer and its search. BoardUI opens it at the caret.
- The usage popover keeps the prototype's rings in place of the bars of Agent Limits Card.

No screen shows a count, a key hint or an attachment, so Counter, Kbd and Composer Attachments are not
ported.