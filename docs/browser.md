# Agent browser

Each agent gets a real browser that the owner can watch live and take over. The daemon starts it on
the first tool call and stops it when nobody uses it. The desktop app decodes the video natively
into a GPU texture. Nothing here uses a webview.

```
agent session ──MCP over HTTP──▶ mh-browser ──DevTools protocol──▶ Chromium (one shared profile)
                                    │                                   │ draws on
desktop / phone ◀──H.264 socket──── gate ◀──── voxl, one per agent ◀── Xvfb
```

| Path | Role |
|---|---|
| `crates/mh-browser` | The `browser` domain: processes, tools, routes, control gate |
| `crates/mh-browser/patches/voxl` | Our five patches on voxl |
| `crates/mh-h264` | Client of the stream: socket, framing, decoder, input |
| `apps/desktop/src/live` | `live::view(s, agent, w, h, cx)` |
| `scripts/build-voxl.sh` | Builds the `voxl` binary that ships next to the daemon |

## Run

The host must be Linux with these programs:

| Program | Ubuntu package | Why |
|---|---|---|
| `Xvfb` | `xvfb` | The display the browser draws on |
| Google Chrome or Chromium | Google's `.deb` or `chromium` | The browser |
| `flock`, `setsid`, `ipcrm` | `util-linux` | Process guards and shared memory |
| `voxl` | `scripts/build-voxl.sh` | Video, screenshots, recordings and input |

```sh
scripts/build-voxl.sh              # writes target/bundle/voxl and its licenses
MANGO_HARNESS_VOXL=target/bundle/voxl cargo run -p mh-daemon
```

The build needs git, curl, make, gcc, g++, clang, nasm, pkg-config, npm and cargo with rustup. It
pins sources by revision or checksum and esbuild by version, and rebuilds a library when its pin
changes. `VOXL_WORK_DIR` moves the build directory and `JOBS` sets the parallel jobs.

The daemon looks for `voxl` in `MANGO_HARNESS_VOXL`, next to its own executable and in `PATH`, and
for the browser in `MANGO_HARNESS_BROWSER` and then in `PATH`. If one is missing,
`browser::State::mcp` is `None` and sessions get no browser tools.

voxl is MIT, but the binary links x264, so it is distributed under the GPL. Ship
`voxl.LICENSE`, `voxl.x264-COPYING` and a pointer to this script with it.

## One profile for every agent

All agents share one profile, `<data_dir>/browser/profile`, so a site the owner signed in to once is
signed in for all of them.

Chromium locks a profile to one process, and one process cannot open windows on two displays.
Copying cookies between processes breaks sites that rotate their session. So there is one Chromium
on one wide display, and each agent has a slot on it:

- 16 slots, side by side, 1600 px apart. The streamed region is 1440x848.
- The 160 px above each region hold the browser's own toolbar, so the stream is only the page.
- The display ends where the regions end, so menus at the bottom open upwards, inside the region.
- One voxl per agent streams only its slot. That is the `--region` patch.
- The display has one keyboard. Before each press, voxl gives the focus to the window in its own
  region, so the owner's keys never reach another agent's page.
- Chrome reads the keymap again only when another keyboard takes over. voxl makes that happen when
  it maps a letter the layout lacks, such as `ñ`.
- A viewer who joins a still page gets a small keyframe first and a sharp picture right after.

Cookies, session cookies included, and storage survive a restart of the browser. When its last
agent closes, the browser is asked to close and the profile stays locked until its last process is
gone: Chromium writes cookies from a separate process that can outlive the main one, and opening
the profile again too early loses them.

## Lifecycle

- The first tool call of an agent opens its browser, at the address where it was left if the daemon
  has not restarted since.
- A browser nobody used for 5 minutes closes. Watching does not count as use. With none open there
  are no processes and no timers.
- A browser whose voxl dies closes, and the next tool call opens it again.
- An owner who holds control and does nothing for 5 minutes gives it back.
- `Domain::stop` cancels a browser that is still opening and closes the rest within the daemon's
  10 second limit.
- If the daemon dies or replaces itself, the guards see their input close and stop the browser, then
  the display. voxl ends with its display. The guards run in their own process group, so Ctrl+C
  reaches only the daemon. Under systemd use `KillMode=process` for the same reason.

## Control

`browser::Command::TakeControl` and `ReleaseControl` decide who drives. Video always flows.

| | The agent has control | The owner has control |
|---|---|---|
| Input on the stream socket | dropped | passed to the page |
| `browser_*` tools that act | run | refused: "the owner has control of this browser, so agent input is refused" |
| `browser_snapshot`, `browser_wait`, `browser_screenshot`, `browser_record`, listing tabs | run | run |
| `Command::Navigate` | refused | run |

Taking control also cuts an agent action that is halfway: no further input is sent, and a press is
always sent together with its release. A script that `browser_evaluate` already started keeps
running in the page. When control returns to the agent, the relay sends voxl's release-all, so a
key or button the owner held does not stay pressed.

## Slack

The shared profile stays signed in to Slack, and an agent may never send a message there
(invariant 9). `src/slack.rs` names the hosts: `slack.com` and its subdomains.

**Tools.** An agent can open and read a page. Hovering and scrolling count as reading. Click, type,
press, select, upload, dialog and evaluate are refused: "only the owner can act on Slack: agents can
open and read its pages, nothing else". The check runs right before the input is sent. It looks at
the address of every frame in the tab and at the true origin of the tab, so a redirect, another
tab, an embedded page or a blank tab opened from Slack does not avoid it. While any tab shows a
Slack frame inside another site's page, input is refused in all of them.

**Requests.** The browser hands every HTTP request to a Slack host to the daemon first, also the
ones from workers, beacons, forms and redirects.

| Request | Passes |
|---|---|
| Sent by a Slack page or its workers | yes, but its forms can post only while the owner has control |
| Opens a page in a tab, with GET, outside Slack's API and webhooks | yes |
| Opens any other page or frame | only from Slack or outside the API, and while the owner has control |
| Anything else from another site | no, also while the owner has control |

**Around it.**

- `browser_navigate` and a new tab open `http`, `https`, `about`, `data` and `blob` only. An address
  cannot be a script, the source of a Slack page or a file of the profile.
- `browser_upload` takes files from the owner's projects, the agents' worktrees and the temporary
  folder, but no hidden files or folders and nothing from the profile.
- The daemon talks to the browser through a pipe. There is no debugging port that a page could
  open.
- Background Fetch and preloading are off, because their requests do not reach the daemon.

What stays open is under Known limits.

## Tools for the agent

The domain serves an MCP server at `POST /v1/browser/{agent}/mcp` (streamable HTTP with JSON
answers). It is our own code on top of the DevTools protocol.

A session gets it as one more standard MCP server and in no other way. `State::mcp_path(agent)`
gives the path. The runtime adds an `http` entry named `browser` to `mcpServers` in `session/new`,
with the daemon's URL and the bearer token as a header. There is no prompt, no hook and no change
in the provider's harness, and the server sends no `instructions` text. Tool descriptions only say
what each tool does.

`browser_navigate`, `browser_history`, `browser_snapshot`, `browser_click`, `browser_hover`,
`browser_type`, `browser_press`, `browser_select`, `browser_upload`, `browser_scroll`,
`browser_evaluate`, `browser_dialog`, `browser_tabs`, `browser_wait`, `browser_screenshot`,
`browser_record` and `browser_close`.

## Routes

Every path needs a token, like the rest of `/v1`. An agent's own token opens only its `mcp` path. A
browser that is not open answers 404.

| Path | Answer |
|---|---|
| `GET /v1/browser/{agent}/stream` | WebSocket, see below |
| `GET /v1/browser/{agent}/screenshot` | PNG of the page view |
| `GET /v1/browser/{agent}/record?seconds=5` | MP4 of the next seconds |
| `POST /v1/browser/{agent}/record/start`, `.../record/stop?id=` | Recording of up to 10 minutes |
| `GET /v1/browser/{agent}/wait?idle=300` | Returns when the picture is still for 300 ms |
| `POST /v1/browser/{agent}/mcp` | Tools |

## Stream protocol

For a client that is not `mh-h264`, such as the phone.

Connect, send `v,1`, and answer every video message with `a,<frame>`: the server stops sending when
too many are unanswered. Send `v,0` to pause. The server pings every 500 ms, so a socket that is
silent for a few seconds is dead.

A binary message whose first byte is `0x01` is video:

| Bytes | Content |
|---|---|
| 0 | `0x01` |
| 1 | Bit 0: keyframe |
| 2 to 5 | Frame number, big endian |
| 6 to 15 | Timing and stripe data, not needed to play |
| 16 to end | One H.264 picture, Annex B, constrained baseline |

Color is BT.601, limited range, with the sRGB curve. A keyframe carries its SPS and PPS. After a
decode error, or when joining midway, send `kf` to get a keyframe.

Text from the server is JSON with a type in `t`: `hello` (`w`, `h`), `ping` (answer `po,<s>`) and
`close`. Ignore the rest. Input, only with control:

| Text | Meaning |
|---|---|
| `m,<x>,<y>` | Move the pointer, in page pixels |
| `b,<button>,<0 or 1>` | Button: 1 left, 2 middle, 3 right, 8 back, 9 forward |
| `sp,<dx>,<dy>` | Scroll by pixels, positive is down and right |
| `k,<keysym>,<0 or 1>` | Key, as an X11 keysym |
| `c,<text>` | Put text in the page's clipboard, then send Control+V |
| `r` | Release everything held |

## Desktop view

`live::view` returns the picture and nothing else: no bar, no address, no border. The caller adds
those, and can call `.radius()` on it. Below 480 points wide it is a thumbnail: it fills its box and
takes no input. From 480 up it shows the whole page and, while the owner has control, takes
pointer, wheel, keyboard and paste. Both sizes of one agent share one stream, open only while one of
them is on screen. Until the first picture arrives, and in scenes, it draws nothing, so the caller
can put a poster below it.

Linux and Windows decode with OpenH264, macOS with VideoToolbox.

## Tests

```sh
cargo test -p mh-h264 -p mh-browser
export MANGO_HARNESS_VOXL=$PWD/target/bundle/voxl
cargo test -p mh-browser --test live -- --ignored
cargo test -p mh-browser --test slack -- --ignored
```

`live` is the whole journey with the real programs in a temporary profile: tools, stream,
control in both directions, keys with two browsers open, dialogs, tabs, screenshot, recording,
cookies after a restart, and nothing left behind. `MANGO_HARNESS_EVIDENCE=<dir>` keeps its
screenshot, a decoded frame, the page outline and the MP4.

`slack` checks the Slack rule against a local server that answers for every host name, so it cannot
reach the real Slack. Both are `#[ignore]` because they need the programs above.

## Known limits

- Agents run on Linux hosts only, 16 browsers at once.
- The control gate and the Slack rule cover the tools and the stream, not the host. The display
  listens on the machine without a password, and the profile is a folder of the same user. An agent
  that runs commands on the machine can reach the page and its cookies that way. Only a separate
  system user for agents closes this.
- Chrome cannot filter WebSockets, so a script on another site's page can open one to Slack. To send
  a message it would also need the token of the signed-in session, which only Slack's own pages and
  the profile's files hold.
- Reports that a site asks for with a `Reporting-Endpoints` header do not pass through the filter.
  They carry no cookies to another site.
- Input goes out one message after the Slack check. If the tab lands on Slack in that instant, one
  click or key can still reach it.
- A site that posts to Slack from its own servers is not covered by the Slack rule.
- All browsers share one clipboard.
- The VideoToolbox decoder compiles for macOS but has not run on a Mac yet.
- `mh-h264` speaks `ws://` only. Reach another machine through the tailnet, which encrypts it.
- The outline has no content from cross-site iframes. Clicks by coordinates work there, except on
  Slack.
- The owner can paste into the page, but a copy inside the page does not reach the owner's clipboard.
- No sound, no WebGL, no input method composition. Xvfb scrolls by wheel notches.
- After a SIGKILL of the daemon, cookies set in the last 30 seconds can be lost.
