# Testing

Three commands. The first two are gates, the last one is evidence.

| Command | Answers |
|---|---|
| `scripts/check.sh` | Can this change land? |
| `scripts/journey.sh` | Does a task still get from the chat to its approval? |
| `scripts/screens.sh` | What does this change do to each desktop screen? |

## check.sh

Runs every gate check and prints the timing of each step:

1. `cargo fmt --all --check`.
2. `scripts/check_tools_test.py` (check-runner unit tests).
3. `apps/ios/release` Python tests (`scripts/run-py-tests.py`, running all 35 tests in parallel across
   worker processes).
4. `cargo clippy --locked --workspace --all-targets -- -D warnings` (in its own `target/clippy` dir
   during parallel runs so it never contends with test builds on `.cargo-lock`).
5. Every workspace Rust test (`scripts/run-rust-tests.py`: compiles once via
   `cargo test --locked --workspace --no-run`, pre-fetches MCPJungle once, runs all compiled test
   binaries including `mh-checks` concurrently, and runs workspace doctests).
6. The iPhone contract (`apps/ios/contract` built in `target/ios-contract` and diffed against
   `apps/ios/HarnessKit/Tests/HarnessProtocolTests/Contract`). To update the contract, run
   `apps/ios/contract/generate.sh`.

Independent steps run in parallel by default on machines with 4+ CPUs, with temporary test files
placed in RAM-backed `/dev/shm` when at least 1 GiB is available.

```bash
scripts/check.sh                 # full local gate (all checks, parallel)
scripts/check.sh --serial        # full local gate sequentially in one CARGO_TARGET_DIR
scripts/check.sh --changed       # opt-in inner loop: fmt + full clippy + mh-checks + affected crate tests
scripts/check.sh --daytona       # warm incremental full gate on Daytona (alias for scripts/check-daytona.sh)
```

`--changed [base-ref]` is strictly opt-in (default `origin/main`, fallback `HEAD`). It preserves
Cargo's unified `--workspace` feature graph so switching between `--changed` and full checks never
invalidates build caches, defers workspace doctests to full mode, and automatically falls back to
the full workspace when `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, or `scripts/` change.

### Running on Daytona (`scripts/check-daytona.sh`)

To keep local or VPS CPU/RAM free while iterating rapidly, run the gate on Daytona:

```bash
scripts/check-daytona.sh                 # default: warm persistent sandbox, incremental sync, FULL gate
scripts/check-daytona.sh --changed       # warm sandbox + opt-in affected-crate inner loop (~4 s end-to-end)
scripts/check-daytona.sh --full          # clean-room release gate in an ephemeral sandbox (auto-deleted)
scripts/check-daytona.sh --bootstrap     # one-time build of base image + warm sandbox caches
scripts/check-daytona.sh --status        # show warm sandbox state, base image, and disk usage
scripts/check-daytona.sh --pause         # pause the warm sandbox immediately
scripts/check-daytona.sh --reset         # recreate the warm sandbox cleanly
scripts/check-daytona.sh --clean         # delete the warm sandbox (add --clean-image for base image)
```

How the warm Daytona runner works:

- **Pre-baked base image** (`scripts/daytona/Dockerfile`): built once per `rust-toolchain.toml` +
  Dockerfile hash (`mh-check-base-<hash>`), containing Debian 13, `poppler-utils`, `ffmpeg`,
  GStreamer plugins, Vulkan/Wayland dev libs, `mold` linker, non-root `runner` user, and the pinned
  Rust toolchain with `rustfmt` and `clippy`. Falls back to runtime provisioning on `daytona-base`
  if image builds are unavailable (`--no-image`).
- **Persistent warm sandbox** (`mh-check-<user>`, configurable via `--sandbox` /
  `MH_DAYTONA_SANDBOX`): 16 cores / 32 GiB RAM / 32 GiB disk by default (`MH_DAYTONA_CPU`,
  `MH_DAYTONA_MEMORY`, `MH_DAYTONA_DISK`), auto-pausing after 15 m idle (`--on-idle-timeout pause`)
  and auto-resuming on the next invocation.
- **Incremental sync**: tracks files via `git ls-files -co --exclude-standard` (no `.git` or
  `target/` upload) and streams only changed/deleted files over stdin in a single
  `daytona sandbox exec`, preserving untouched file mtimes so Cargo incremental caches stay hot.
  Concurrent runs serialize safely on `/home/runner/.mh-check.lock`, and fresh machines connecting
  to an existing warm sandbox probe the remote manifest first (0-byte tar) and resync only the delta.
- **Release gate**: use `scripts/check-daytona.sh --full` (alias `--release`) before cutting a
  release to verify from a clean ephemeral sandbox with zero warm build artifacts; the ephemeral
  sandbox is always deleted on exit.

The connector tests download the pinned MCPJungle binary once into `target/debug` and need `python3`.

### Rules on the source

| Rule | Where it looks | If it fails |
|---|---|---|
| The protocol behind the providers has no name in the app | Every string in the Rust and Swift sources. A desktop test also looks at every scene as it is drawn, in both languages | Say Provider or Proveedor |
| A translated area keeps its texts in `texts.rs` | Strings that read as text in any folder of `apps/desktop/src` that has a `texts.rs`, so an area is covered from the day it gets one | Move the text, see `docs/i18n.md` |
| No connector tool is marked blocked in fixtures | The demo state in `mh-fixtures` | Set `blocked: false` in `mh-fixtures` |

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

Measured on 2026-12-29 on Daytona (Debian 13 x86_64, commit `v0.0.30`: 1,380 Rust tests + 35 iOS
release Python tests + `scripts-tests` + `fmt` + `clippy` + `ios_contract`):

| Mode | Inside sandbox (`check.sh`) | End-to-end (with Daytona sync) | Notes |
|---|---|---|---|
| Baseline cold Daytona (`4c / 8 GiB`, original `check.sh`) | 265.0 s | 319.0 s | Cold apt + rustup + sequential build & tests |
| Clean-room `--full` (`16c / 32 GiB`, pre-baked image) | 166.7 s | 202.0 s | Zero warm `target/`; ephemeral sandbox auto-deleted |
| One-time warm `--bootstrap` | — | 216.7 s | +93 s once ever to build `mh-check-base-*` image |
| Warm full check — 0 changed files | **8.30 s** | **11.72 s** | All checks, 1,380 Rust + 35 Python tests (27x end-to-end) |
| Warm full check — 1-file leaf edit (`mh-cli`) | **7.70 s** | **11.14 s** | 2.1 KiB delta, 1 ms remote apply (29x end-to-end) |
| Warm full check — 1-file core edit (`mh-protocol`) | **12.13 s** | **15.38 s** | Rebuilds downstream crates + iOS contract (21x end-to-end) |
| Warm `--changed` — 1-file leaf edit (opt-in) | **1.07 s** | **4.17 s** | `fmt` + full `clippy` + `mh-checks` + affected tests (76x end-to-end, 248x in-sandbox) |
| Auto-resume from paused warm sandbox + full check | 17.06 s | 33.64 s | Automatic resume after idle pause |
| Warm full check on `v0.1.0` (`ece09ef`, 1,467 Rust tests) | **20.92 s** | **24.20 s** | Full parallel gate across expanded desktop test suite |

Warm full check step breakdown (1-file leaf edit): `fmt` 1.80 s, `scripts-tests` 0.21 s,
`ios-release` 0.73 s (down from 19 s), `clippy` 0.69 s, `rust-tests` 7.62 s (build 0.76 s with
`mold` + parallel run 6.83 s across 55 binaries), `ios-contract` 0.04 s.

The journey takes 6 to 8 s once built, and up to 42 s while other builds fill the machine.
`screens.sh` took 71 to 170 s for two revisions, which is two builds and 104 images.

## What is missing

- The journey covers no voice message, pull request or visual evidence. Their own crates test them.
- No test talks to a real provider. `docs/runtime.md` has the live check to repeat after a CLI update.
