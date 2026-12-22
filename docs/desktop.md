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
- `s.notify(texts::COPIED.get(s.lang()), tx)` shows a toast for 5 s, and
  `s.notify_error` one that is announced as an alert. A command the daemon rejects uses the second.
  Up to three show at once. Their time stops under the pointer or the focus, and an equal text starts
  its time again instead of stacking. An error takes the place of the neutral ones, because
  they may announce what the daemon has just rejected.
- `s.ready` is false until a live client has the first snapshot. Do not draw an empty state before it.
- `s.now_ms(cx)` is the time to use for ages and countdowns, and `s.local_time(ms)` its local date.
  Scenes freeze both at `mh_fixtures::NOW_MS` in UTC. With a live client the view rebuilds every
  minute; a view that shows seconds also calls `cx.wake_at_unix(next_second)`.
- The composer draft (text and reply target), the open message edit and the notes of "Request changes",
  each with the gate it answers, are in `draft.json`, next to the client's outbox, mode 0600.
  `shell/draft.rs` writes them at most once per second and on quit. A sent message, and a cancelled
  reply or edit, leaves the file at once, and an empty file is removed. A cancelled note stays. A sent
  note stays in the file until the daemon confirms that same note. If the daemon refuses it, 30 s pass
  without a connection or the client closes first, it stays as an unsent note and is not sent again by
  itself, although the daemon may already have it. After a silent update the client repeats what had
  no answer, so that note is still a sent one. An edit whose message no longer exists, or a note whose
  agent no longer exists, is dropped after the first snapshot. A silent update replaces the program
  without a quit, so up to one second of typing can be lost.
  While the client configuration cannot be read there is no data folder, and nothing is saved.
- A recorded change request follows the rule of the note, in its own file `request-voices.json`, mode
  0600, so that typing does not write megabytes. It gets there when the recording ends, and it goes away
  when the daemon confirms it, the owner deletes it, or its gate or its agent no longer exists. A reply
  to an agent with nothing to review has no gate, so it stays when that agent opens one. A refused
  one stays with its reason. Leaving the composer, covering it with Settings, Journeys or an enlarged
  image, or closing the window stops the microphone and keeps what was said.
- `panel::enlargeable` makes a capture open over the window with one image pixel per point. Evidence and
  Journeys use it. It loads the capture without the scaling of `panel::image`.
- A recording in progress, in the chat or in a change request, counts as using the app also behind other
  windows, so a silent update waits for it. It ends after 5 minutes, with or without sound.
- `s.client.queued()` has the messages the daemon has not answered. The chat draws them last and faded,
  with "Waiting" while there is no connection.
- `s.images` is the shared `rune::ImageCache`. Its images repaint the window when they finish loading.
  A view that draws something else until then also needs a poll, as `panel::poll` does.

## Primitives (`crate::ui`)

Each returns an `El`; add `.on_press(...)` and layout at the call site. Every interactive element
takes a unique `key`.

| Function | Use |
|---|---|
| `Button::new(key, label).kind(..).size(..).leading_icon(..).build(&t)` | `ButtonKind` Primary, Secondary, Ghost, Danger in `ButtonSize` Medium, Small, Xs. `Button::icon_only(key, label, icon)` for a square one |
| `LinkButton::new(key, label).kind(..).size(..).build(&t)` | Text action without a box, underlined on hover |
| `close_button(&t, key, label, CloseSize::Xs)` | Round dismiss button, `Xxs` to `Md` |
| `icon_button` | Quiet icon with a tooltip, no box until hover |
| `switch`, `locked_switch` | Toggle, and one that shows its state but cannot change |
| `Select::new(..).open(..).menu_width(..).build(&t)` | Dropdown with its menu. `menu_width` is the least width of the menu: pass the width of the trigger |
| `tab_list(&t, key, label, selected, tabs)`, `underline_tab` | Tabs on a line, with an underline that slides |
| `breadcrumb`, `breadcrumb_link`, `breadcrumb_current` | Way back from a page inside another |
| `modal`, `modal_backdrop`, `modal_rail`, `rail_item`, `modal_header`, `modal_title`, `modal_page` | Window over the app with its sections, title row and scrolling page |
| `kbd(&t, "Esc")` | Key hint |
| `text_field`, `text_area`, `search_field` | Inputs bound to a `rune::TextEdit`. The search has a clear button, and Esc empties it |
| `secret_field` | Masked input bound to a `rune::SecretInput`: no copy, no undo, wiped from memory when it is dropped |
| `field_label`, `input`, `area_box` | Parts of a field: label, styled text, and the box of a long text with its hover and focus borders |
| `chip(&t, label, ChipColor::Lime)`, `chip_button` | Small label, and one that can be pressed |
| `composer_card`, `composer_add`, `composer_mic`, `composer_send`, `with_tokens` | Box of a message field, its round buttons, and its `#folder` tokens |
| `popover`, `menu` | Floating surfaces. Place them with `attach(surface, trigger_key, side, align, POPOVER_GAP or MENU_GAP)`, make them close on Esc and outside press with `dismissable`, and mount them with `trigger.portal(ui::POPOVERS, ..)` so no scroll area clips them. `dismissable` also keeps Tab inside once the focus is there, so move it in when it opens |
| `MenuItem::new(key, label).leading(..).detail(..).checked(..).build(&t)` | Row of a menu. `menu_label` and `menu_divider` group them, and `menu_item` is the bare row for other content. The keys and the pointer share one lit row, the focused one. A `Select` also keeps its chosen row lit. Open a menu with `tx.focus_when_shown(row, tx.by_keys())`, so the keyboard sees its first row lit |
| `drawer`, `drawer_backdrop` | Sheet from the right edge of a layer that stays mounted, so it can slide out |
| `status_dot(&t, DotTone::Green)` | State of something, beside its word |
| `segmented_control`, `segment` | One choice out of a few |
| `tree_group`, `tree_row`, `tree_guides` | Nested rows with their lines |
| `skeleton`, `skeleton_text`, `skeleton_circle` | Shape of what is loading. Draw it only while something is on its way, because it repaints on every frame |
| `scrim`, `hairline`, `dot`, `usage_ring(&t, id, pct, RingSize::Md)` | Surfaces and marks |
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
- `--scene ui-gallery`, `--scene ui-gallery-fields`, `--scene ui-gallery-overlays` and
  `--scene ui-gallery-settings` draw every ported control, and `-light` draws them in light. A new
  family adds its section or its page in `ui/gallery.rs`.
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
| `#` project picker | Token Input, its menu | `with_tokens`, `menu`, `menu_item` | ported |
| Folder and routing chips | Chip | `chip`, `chip_button` | ported |
| The Chief working | | `shell/working.rs` | a line above the composer after 1 s, with no spinner. Nothing waits inside the chat |
| Usage rings and popover | Progress ring, Agent Limits Card | `usage_ring` | ported |
| Agents filter menu | Dropdown (compact), rows of Context Menu | `menu`, `MenuItem`, `menu_label`, `menu_divider` | ported |
| Usage, learning and mobile popovers | Popover | `popover` | ported |
| Message menu, options of a connector | Dropdown (compact) | `menu`, `MenuItem`, `menu_item` | ported |
| Agent drawer | Drawer | `drawer`, `drawer_backdrop` | ported |
| Toast | Toast, Notification | `ui::Toasts` | ported |
| State of agents and journeys | Status Dot | `status_dot` | ported |
| Nested agents | Tree View | `tree_group`, `tree_row`, `tree_guides` | ported |
| Agents, journeys and captures that are loading | Skeleton | `skeleton` | ported |
| Theme of a journey | Segmented Control | `segmented_control` | ported |
| Settings window | Modal, Settings Modal | `modal` and its parts | ported |
| Toggles, dropdowns, tabs, tooltips, lines | Switch, Select, Tabs, Tooltip, Divider | `switch`, `Select`, `tab_list`, `tooltip_look`, `hairline` | ported |
| Tools of a connector, shortcuts | Breadcrumb, Kbd | `breadcrumb`, `kbd` | ported |

BoardUI has no success button, so the main action is `Primary`. `Ghost` is a tinted blue button: for a
quiet action use `Secondary` or `LinkButton`.

Differences from BoardUI:

- The underline of a link is a drawn line, so it does not skip descenders.
- The label of a pressed button sits half a point higher, because Rune places text on whole pixels.
- The focus ring of a `Button` appears at once. BoardUI fades it in over 150 ms.
- With reduced motion BoardUI drops the color fades of a `Button`. Rune keeps them short.
- The clear button of a search and the arc of a usage ring change at once. BoardUI fades and moves them.
- The icon of a `#folder` token is 13 pt with a gap of 3, because Rune sizes it from the text. BoardUI
  uses 14 and 4.
- The `#` menu keeps the prototype's place above the composer and its search. BoardUI opens it at the caret.
- The Chief's name hangs to the left of the text, as in the prototype. When the window is too narrow for
  it, it goes on its own line above the text.
- The usage popover keeps the prototype's rings in place of the bars of Agent Limits Card.
- A popover that flips to the other side of its trigger still grows from the side it was asked for.
- With reduced motion a skeleton stays still. BoardUI makes it pulse.
- The toasts are at the top center and the drawer keeps its width, its colors and the lines of its
  header and footer, as in the prototype. The drawer does not trap the focus, because the agent list
  beside it stays usable. It touches the edges, as in the prototype. `DRAWER_FLOATS` in `ui/drawer.rs`
  switches it to BoardUI's floating shape.
- Status Dot has green, yellow and indigo. A running agent uses the accent blue, a failed one the red
  and a published journey the gray of BoardUI's presence dots.
- The lines of the nested agents start at the avatar and step in 28 px, not 20, because the rows have
  an avatar in place of the arrow. The rows keep the colors of the panel.
- No screen opens a menu with a right click, so only the rows of Context Menu are ported.
- Settings keeps the prototype's size, 1080x700 at most, its subtitles and its `Save` buttons, which sit
  beside the close button. Its rows are flat with a line between them: BoardUI boxes each group.
- The chip in the thumb of a `switch` is 8 pt, not 7.5, because Rune places boxes on whole pixels.
- The arrow of a tooltip has no border, and a tooltip fades and grows but does not blur.
- A long `Select` opens with its choice in view, not centered.
- In the dark theme BoardUI gives the segmented control the same background as the window, so in
  Settings only its thumb shows.

No screen shows a count, an attachment or a checkbox, so Counter, Composer Attachments and Checkbox
are not ported.
