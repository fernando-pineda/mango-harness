# Testing

Three commands. The first two are gates, the last one is evidence.

| Command | Answers |
|---|---|
| `scripts/check.sh` | Can this change land? |
| `scripts/journey.sh` | Does a task still get from the chat to its approval? |
| `scripts/screens.sh` | What does this change do to each desktop screen? |

## check.sh

It stops at the first failure and prints the time of each step:

1. `cargo fmt`.
2. `tests/` (`mh-checks`): rules on the source that no compiler checks.
3. `cargo clippy` with warnings as errors.
4. Every test of the workspace.
5. The iPhone contract. `apps/ios/contract` is a workspace of its own, so nothing else builds it. The
   step builds it against the current protocol, writes its JSON to a temporary folder and compares it
   with the one the Swift tests read. To update that one, run `apps/ios/contract/generate.sh`.

The connector tests download the pinned MCPJungle binary once and need `python3`.

### Rules on the source

| Rule | Where it looks | If it fails |
|---|---|---|
| The protocol behind the providers has no name in the app | Every string in the Rust and Swift sources. A desktop test also looks at every scene as it is drawn, in both languages | Say Provider or Proveedor |
| A translated area keeps its texts in `texts.rs` | Strings that read as text in any folder of `apps/desktop/src` that has a `texts.rs`, so an area is covered from the day it gets one | Move the text, see `docs/i18n.md` |
| No connector tool that the gateway blocks is on, such as a Slack send | The demo state, with the policy of `mh-connectors` | Turn it off in `mh-fixtures` |

An exception is an exact string with its reason, in `tests/src/lib.rs`. A folder or a file cannot be an
exception, and an exception that nothing uses fails too.

The text rule looks for sentences, capitalized words and accents. It cannot tell a single lowercase
word, such as `"ahora"`, from a key, and it skips markup (a string that starts with `<`).

## journey.sh

One end-to-end test, `tests/tests/journey`. It starts the real `mango-harnessd` and `mh`, with
`mh-fake-agent` as the provider, and follows one task the way the owner does:

1. The owner writes in the chat and the Chief assigns the task with `#shield`.
2. The agent opens its browser. The daemon publishes the session that a client needs to draw it, and the
   owner sees the page in the live video.
3. The owner takes control and signs in on the page. The agent's click is refused meanwhile.
4. The owner gives control back, the agent goes on and its gate opens with the diff.
5. The daemon restarts. The chat, the settings and the gate are the same, and no closed browser is left.
6. The owner asks for changes. The agent opens its browser again, still signed in, and asks again.
7. The owner approves, the agent ends and the owner closes its browser.

It needs Linux with Xvfb, Chrome or Chromium, `git`, `curl`, `jq` and `voxl`:

```bash
scripts/build-voxl.sh   # once, see docs/browser.md
scripts/journey.sh
```

`MANGO_HARNESS_VOXL` and `MANGO_HARNESS_BROWSER` point to other copies. The daemon runs with a temporary
`HOME` and data folder, and the agents' `PATH` holds only the build folder and the tools of the test, so
no real provider CLI can start. When a step fails, the message names it and the logs of the daemon and
the agent follow.

It is not part of `check.sh`, because CI has no `voxl`. Run it after a change to the daemon, the store,
the runtime, `mh` or the browser, and at normal priority: under `nice` on a busy machine the browser gets
too little processor time and a step can pass its 20 s limit.

## screens.sh

```bash
scripts/screens.sh                                  # origin/main against this tree
scripts/screens.sh HEAD~1 HEAD                      # two revisions
scripts/screens.sh ~/mango-harness-prototype/shots  # the approved prototype against this tree
```

It draws every scene of `--list-scenes` without a window, dark and light, and writes `before/`,
`after/`, `diff/` and `report.md` to a new folder outside the repository. The report lists the share of
changed pixels per screen, the most changed first. A revision is built from an export inside
`target/`, so your files and branches stay as they are.

- Between revisions one different pixel counts, and the app is in English.
- Against a folder of images the app is in Spanish, like the prototype, and colors may differ by 12 %,
  because a browser and Rune smooth the edges of letters in their own way. A low number means close,
  not equal. Read the diff image before you draw a conclusion.
- It is not a gate: a change of design is supposed to change pixels.

It needs ImageMagick 7 and runs on Linux and macOS.

## Continuous integration

`.github/workflows/ci.yml` runs `check.sh` on Ubuntu 24.04 only by hand, from the Actions tab. Nothing
starts it on its own, because the private repositories of the account share a small number of free
minutes. Run `check.sh` before you open a pull request; bot 45 runs it locally before each merge. The
workflow uses no secrets.

## Times

Measured on 2026-12-22 on the development machine (8 threads) while other builds were running, so a
quiet machine is faster.

| Step | Nothing built yet, 5 threads, clean Ubuntu 24.04 container | After a change |
|---|---|---|
| Format | 2 s | 0 s |
| Rules | 204 s | 2 to 13 s |
| Clippy | 196 s | 14 to 99 s |
| Tests | 760 s | 51 to 182 s |
| iPhone contract | not measured | 14 s |

The first build is slow because it compiles the dependencies. The 525 tests themselves add up to 27 s,
and the rest is compiling. The journey takes 6 to 8 s once built, and up to 42 s while other builds fill
the machine. `screens.sh` took 71 to 170 s for two revisions, which is two builds and 104
images.

## What is missing

- The journey covers no voice message, pull request or visual evidence. Their own crates test them.
- No test talks to a real provider. `docs/runtime.md` has the live check to repeat after a CLI update.
