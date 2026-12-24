# Daemon

`mango-harnessd` persists the workspace, keeps every device in sync and routes commands to the
domain services. It adds nothing to a provider's harness.

## Run

```sh
cargo run -p mh-daemon                       # reads ~/.config/mango-harness/daemon.toml if present
cargo run -p mh-daemon -- --config my.toml
RUST_LOG=mh_daemon=debug cargo run -p mh-daemon
```

SIGTERM or Ctrl-C stops it: it waits up to 10 seconds for the commands in flight, except a voice note
that is still being heard, which it ends. Then it calls `Domain::stop` on every service (stop your child processes
there, 10 seconds at most) and writes a snapshot.

## Config

`~/.config/mango-harness/daemon.toml`, every key optional:

```toml
bind = ["127.0.0.1:4870", "100.64.0.7:4870"]   # add the tailnet address to reach it from other devices
public_url = "https://mango.example.ts.net"     # what pairing links point to, only needed behind a proxy
data_dir = "/home/me/.local/share/mango-harness"

[update]                                        # without this section the daemon never updates
feed = "/srv/mango-feed"                        # a folder, or an https address
key = "<public key>"                            # default: the key the build was compiled with
every_minutes = 15

[push]                                          # without this section no phone is notified
url = "https://mango.example.ts.net/harness-push"
token_file = "/home/me/.config/mango-harness/push-token"   # the relay's token, in its own file
```

`docs/push.md` explains the notifications and how to run the relay.

Clients read `~/.config/mango-harness/client.toml` (`url = "http://100.64.0.7:4870"`, and
`update_key` if the build has no key of its own) and the token file. The desktop only speaks http:
use the daemon's own address, not an https proxy. `MANGO_HARNESS_URL` and `MANGO_HARNESS_TOKEN`
override them.

## Auth

The first run writes the owner's token to `~/.config/mango-harness/token` (mode 0600). Copy it to
each computer. Every `/v1` path except `/v1/pair` needs a token, as `Authorization: Bearer <token>`
or `?token=<token>`. A phone never gets the owner's token, it pairs and gets its own.

### Pairing a phone

1. The desktop sends `RequestPairing { id }` and gets `PairingLink { id, link, expires_at }`, or
   `Reply { id, error }` if the daemon has no address a phone can reach. The answer goes only to that
   connection. In Rust: `client.request_pairing()`, then `client.pairing()`.
2. The link is `mangoharness://connect?url=<percent-encoded address>&code=<code>`. The address is
   `public_url`, else the one the desktop itself uses, else the first address in `bind` that is not
   local. The code works once, for 10 minutes, and a daemon restart cancels it.
3. The phone sends `POST /v1/pair` with `{"code": "...", "name": "iPhone de Fer"}` and no token.

| Answer | Meaning |
|---|---|
| `200 {"token", "device_id"}` | Paired. Keep the token in the keychain, the daemon only stores its hash |
| `400`, `413`, `415`, `422` | `name` is empty, or the body is not the JSON above |
| `403` | The code is wrong, expired or already used |
| `429` | More than 10 wrong codes in a minute. A valid code still works |

The phone appears in `settings.devices`. `settings::Command::RevokeDevice { id }` removes it: its open
connections are cut at once, browser streams included, commands it left waiting do not run, and its
token answers `401` from then on.

### Agents

Each agent, the Chief included (`chief`), gets its own token from `Hub::issue_agent_token`. It only
opens `/v1/ws`, `/v1/browser/<its own id>/mcp`, `PUT /v1/journeys/{id}` to publish a journey and
`GET /v1/journeys/{id}/{file}` to see a capture; any other path answers `403`. A new route is closed to
agents until `permissions::may_open` names it. The token works until `Hub::revoke_agent_token`,
which also cuts the agent's connections, or until the daemon stops. Tokens are only in memory. Asking
again for the same agent returns the same token.

The daemon tells every domain who sent a command (`Domain::handle_from`): the desktop, a phone and
`mh` with the owner's token are `Sender::Owner`. A route reads the same from the request with
`Extension<mh_core::Sender>`. The daemon refuses these commands before they reach a domain:

| Sender | Refused |
|---|---|
| Any agent | The chat, settings, paired devices, pairing, which phones are notified, connectors, providers and every browser command: a deployed agent drives its browser through its own `mcp` route |
| A deployed agent | Also `Forget`, removing a journey, `ApproveGate`, `RequestChanges`, `RequestChangesAudio`, `Stop`, `Dismiss`, a `Dispatch` whose `parent` is not itself, and `Report`, `OpenGate`, `AttachPr` or `AttachEvidence` for another agent |

An agent's connection never counts as presence. This gives every command a name, it is not a wall
against a hostile process of the same user.

## Endpoints

| Path | Purpose |
|---|---|
| `GET /v1/ws` | Sync socket |
| `POST /v1/pair` | Trades a pairing code for a device token |
| `GET /v1/update/...` | The signed release this daemon runs, for its clients |
| `/v1/...` | Whatever each `Domain::routes` adds |

## Sync socket

JSON text frames, `ClientMsg` one way and `ServerMsg` the other.

1. The client sends `Hello { protocol, build, client, client_id, last_seq }` within 10 seconds.
2. If `protocol` or `build` differ from the daemon's, it answers `UpdateRequired { build }` and
   closes. Otherwise it answers `Welcome`. A `mobile` client only has to match `protocol`, because
   an iOS app cannot replace itself. Bump `PROTOCOL_VERSION` only for a breaking wire change.
3. With a `last_seq` it knows, the daemon replays the events after it. Without one, or when more
   than 1,000 events were missed, it sends a `Snapshot`. A `Snapshot` can also arrive later, if the
   client reads too slowly. Replace the local state with it.
4. `Event { seq }` follows in order. `seq` always grows, but it is not contiguous: it jumps when
   the daemon restarts. Never treat a jump as a missing event.
5. `Command { id, command }` gets one `Reply { id, error }`, sent after the events it caused.
   Commands of one domain run in order per connection. A slow domain does not hold back another, and
   neither does a voice note for an agent, which takes as long as its transcription. A voice note in the
   chat may first ask the providers who can hear it. The messages after it wait, so their order holds,
   but a `Stop` acts at once and the note still goes through. If messages wait between the two, the
   `Stop` acts again in its place, so what was sent before it ends stopped. If the daemon stops during
   that question, the note and what follows get no `Reply`, and the client sends them again: the note
   comes back with an error that says so, and the rest runs.

A command runs once per `(client_id, id)`. If the link drops before the `Reply`, connect again with
the same `client_id` and send the same command with the same `id`: the daemon answers with the
recorded outcome, or waits for it if the command still runs. It remembers outcomes for 30 days, also
across restarts. Never reuse a pair: a client that restarts its counter must take a new
`client_id`. If the daemon died in the middle of a command, the outcome is an error that says so and
the command is not run again.

6. `SetActive { active }` tells the daemon whether the owner is using this client: send `true` on
   focus and `false` on blur. A new connection counts as not active until it says so. Domains read it
   with `Hub::presence()`, which lists every connection with its `client_id`, kind, paired `device`
   and `active`.

The `error` of a `Reply` and the body of a refused `/v1/pair` are shown to the owner as they are, so
they use the language in `settings.general.language` and never repeat what the command said: no message,
id, URL or code. Reasons that follow "No se pudo completar:" start in lower case. A domain asks
`Hub::lang()` for the language and puts a whole sentence in `DomainError::Invalid`. `DomainError::NotFound`
adds "no existe" in Spanish, so use it only in a domain whose texts are not translated yet. What the
daemon itself answers to an agent is in English, and so are the logs.

A phone can be newer than the daemon. A request the daemon does not know gets `Reply { id, error }`,
and an unknown message without `id` is ignored. Only invalid JSON closes the socket.

A command that replaces a whole settings struct (`set_general`, `set_chief`, `set_rules`,
`set_provider`, `set_browser`, `upsert_project`) can leave fields out, and the daemon keeps their
stored values. So an older phone never resets a field it does not know, and a new field needs no
protocol bump. Objects merge field by field, arrays are replaced and an explicit `null` counts as
sent. An `upsert_project` with a new id takes defaults. Its folder must exist on the daemon's computer,
unless it is the one the project already had.

The daemon pings every 10 seconds and drops a client after 30 seconds without a single byte, so a
long upload counts as activity. A message can have up to 64 MiB.

`build` is `mh_protocol::envelope::BUILD`: the `MH_BUILD` variable at compile time, or
`<version>-dev` without it.

## Client library

```rust
let client = Client::connect(Config::load(ClientKind::Desktop)?, waker); // Rune's setup waker
client.poll();      // applies what arrived, returns the daemon's new events
client.revision();  // grows when state, link or failures changed, snapshots included
client.send(command);
client.take_failures(); // commands that were rejected or never delivered, with the reason
client.unanswered(); // commands the daemon has not answered yet
client.queued();    // the chat messages among them
client.fetcher("/v1/journeys/a/1.png"); // closure for a loader thread, takes the byte limit
client.set_active(true); // on focus, false on blur; the client repeats it after a reconnect
client.endpoint();  // URL and token, `endpoint.ws(path)` for the browser stream
```

A settings command shows in `state()` at once. The daemon's event confirms it, and a rejection puts
the daemon's value back. A command whose reply was lost goes out again on the next connection and
still runs once.

- Chat messages, typed or recorded, are on disk in `outbox/` when `send` returns. They wait for the
  link as long as needed, in order, also across restarts of the program.
- Every other command waits at most 30 seconds for the link and then comes back as a failure. The
  time the computer sleeps counts, so an old approval is never sent the next morning.
- A command also comes back as a failure if it is over 64 MiB, or if the link drops 5 times while it
  is the oldest one without an answer, so it never blocks the ones behind it.
- `outbox/client.json` keeps the `client_id` and reserves the ids of each run before using them, so a
  restarted client never repeats an id.

Only the desktop has an outbox on disk. Two windows open at once share it, and the daemon runs each
message once, but `Hub::presence()` only lists the window that connected last.

`Client::offline(state)` has no daemon: it applies settings and connectors commands to its own state
and `sent()` returns everything it was given.

## Updates

Daemon, desktop, `mh`, `voxl` and `mcpjungle` ship as one signed release, and nobody is asked or
told. A feed is a folder with `bundle.json` (a manifest and its ed25519 signature) and one file per
content hash.

1. The daemon reads the feed every `every_minutes`. It ignores a manifest with a bad signature and
   any release that is not newer than its own.
2. It downloads the files of every platform, because it serves them to the desktops, checks each hash
   and links the ones for its own platform into `releases/<build>/bin`.
3. It runs `mango-harnessd check` from the new release, which has to read the current config and data
   and print its build. If that fails, the build is refused and the running one stays.
4. It waits until the Chief, every agent and self-learning are idle, until no command that one of them left
   alive is running (its process closes 2 hours after its last turn), and until no client of the owner
   was in use for 60 seconds: the desktop starts again with the update, and an open edit, a voice note
   being recorded or an unsaved form would be lost. In use means what each connection says with
   `SetActive`, so a window left open behind others does not count unless it is recording. The start of the daemon counts as a
   use, because it cannot know who was there before. 12 hours after the release is ready, without the
   time the computer sleeps, it only waits for the work, so a window left in front does not hold a
   release for good.
5. It points `current` at the new release with one atomic rename, stops as it does on SIGTERM, and
   starts the new binary in the same process, so the service manager sees no exit.
6. The new release is on trial for its first 60 seconds. If it ends 3 times without reaching them, the
   next start points `current` back at `previous`, and that release number is never installed again.
   Once the trial is over, releases older than `previous` are deleted.

A desktop of another build gets `UpdateRequired` before it syncs. It downloads `bin/<its own name>`,
or the whole app on macOS, from `/v1/update`, verifies the signature with its own key, replaces itself,
saves what it still had to send and starts again, behind the other windows and without taking the focus
unless the owner was using it. A desktop that was started from `current/bin` just
starts again from there. If it still has another build after that, it does not try the same release
twice. The desktop keeps the draft of the composer itself.

An update that goes well is silent. With the chat open, the line about a lost connection waits 5
seconds. It never shows while the desktop downloads and installs a version (`Client::installing()`), and
the 5 seconds start again after that.

When the desktop cannot update itself, `Client::outdated()` has the two versions and the reason, and the
window says it with the one thing the owner can do: on the connecting screen, or above the composer when
the chat is already there. It tries again as after any lost link, at most every 10 seconds, and the
reason goes away with the first try that works. A reason that can pass by itself, such as a failed
download, shows after two failed tries in a row. No updater, a release without this platform, another
signing key and a folder without write permission show at once.

To change the signing key, set the new `key` and `update_key` first, then publish.

```sh
mango-harnessd check     # reads the config and the data, prints the build
mango-harnessd install   # installs the newest release of the feed and prints its path
```

### Publish a release

The repository is private, so nobody can read a feed from GitHub without an account. The daemon on the
server reads a folder of that server instead, `~/mango-harness-feed` below, and serves the release to
its desktops. The GitHub release holds the same programs (Linux `.tar.gz`, macOS `.zip`, and macOS
drag-and-drop `.dmg`) for people to download.

Use `packaging/release.sh` to build and publish a complete lockstep release (Linux + macOS zip +
macOS DMG + signed feed + optional iOS TestFlight IPA) in one step:

```sh
packaging/release.sh \
  --build 0.0.16 \
  --mac nomac \
  --update-key ~/keys/mango-update \
  --feed ~/mango-harness-feed \
  --out ./release-0.0.16 \
  --publish
```

`--mac` defaults to `nomac` (the authenticated `nomac` cloud Mac CLI, which starts a VM on demand
and stops it automatically when done); pass an SSH host name to use a self-hosted Mac instead.
Pass `--ios-build`, `--ios-cert`, `--ios-cert-pass`, `--ios-profile`, `--ios-asc-key` and
`--ios-asc-env` to also archive and validate the iOS IPA in the same release run.

Or run the individual steps directly:

```sh
mh-bundle() { cargo run -q --release -p mh-update --bin mh-bundle -- "$@"; }
mh-bundle keygen ~/keys/mango-update      # once, prints the public key

packaging/stage.sh 0.0.1 <public key> stage/linux-x86_64 &&
  packaging/macos/remote.sh nomac 0.0.1 <public key> stage/macos-aarch64 \
    mango-harness-0.0.1-macos-aarch64.dmg &&
  mh-bundle write ~/keys/mango-update 0.0.1 ~/mango-harness-feed \
    linux-x86_64=stage/linux-x86_64 macos-aarch64=stage/macos-aarch64

tar -C stage/linux-x86_64 -czf mango-harness-0.0.1-linux-x86_64.tar.gz .
(cd stage/macos-aarch64 && zip -qry ../../mango-harness-0.0.1-macos-aarch64.zip "Mango Harness.app" bin)
gh release create v0.0.1 mango-harness-0.0.1-*
```

- Pass every platform to one `mh-bundle write`: a release replaces the one before it as a whole.
  `write` puts `bundle.json` in the feed last, so a daemon never reads half a release.
- `stage.sh` builds on the platform it runs on. It fails when `mcpjungle`, `voxl` or one of their
  license files is missing, and leaves no folder behind. `scripts/build-voxl.sh` needs the tools in
  `docs/browser.md`. `voxl` only exists for Linux today, so a local daemon on macOS runs without the
  shared agent browser.
- `packaging/icon.png` is the only source of the app icon, 1024 x 1024 with the transparent margin of a
  macOS icon. `build-app.sh` makes the `.icns` from it. On Linux it ships with a menu entry:
  `tar -C ~/.local --no-overwrite-dir -xzf mango-harness-0.0.1-linux-x86_64.tar.gz ./bin/mango-harness ./share`
  installs the desktop. Take only that program: it is the one that replaces itself there. On the
  computer of the daemon, the `mh` of the running release is `current/bin/mh` in its `data_dir`.
- The app id of the Linux window is the file name of that menu entry, `mango-harness`. Panels find the
  icon by that name, if `mango-harness` is in the `PATH` of the session.
- Never put the signing key in the repository.

### The macOS app and DMG installer

`remote.sh` sends the current commit to `nomac` (a clean cloud Mac started/stopped automatically)
or an SSH Mac host, runs `stage.sh`, `packaging/macos/build-app.sh`, and
(when a DMG output path is given) `packaging/macos/build-dmg.sh` there and brings back both the
staged tree (`Mango Harness.app` + `bin`) and the signed, notarized, stapled `.dmg`. On a Mac, run
`stage.sh` and `build-app.sh` (with an optional third argument for the `.dmg` output) or call
`packaging/macos/build-dmg.sh <Mango Harness.app> <out.dmg>` directly. They sign and notarize with
these variables:

| Variable | Value |
|---|---|
| `MH_SIGN_P12`, `MH_SIGN_P12_PASSWORD` | Paths of the Developer ID certificate and of a file with its password |
| `MH_NOTARY_KEY` | Path of the App Store Connect key |
| `MH_NOTARY_KEY_ID`, `MH_NOTARY_ISSUER_ID` | Its ids |

`remote.sh` installs Rust on that Mac if it has none, and keeps a build cache in
`~/Library/Caches/mango-harness-build`.

The certificate goes into a temporary keychain. `remote.sh` copies the files to a private temporary
folder of the Mac. Both are deleted when signing ends, also when it fails. Without `MH_SIGN_P12` the
signature is ad-hoc, only good to try the app: macOS ties the microphone permission to the exact program
then, and forgets it on every update. With a Developer ID it ties the permission to the team and the
bundle id `app.mango.harness.desktop`, so never change either.

`Mango Harness.app` is self-contained: `Contents/Helpers/` holds the signed local daemon binaries
(`mango-harnessd`, `mh`, `mh-session`, `mcpjungle`) and `Contents/Resources/` holds their licenses
and the `dev.mango.harnessd.plist` LaunchAgent template. `stage/bin/` keeps identical signed copies
so lockstep feeds deduplicate by SHA-256 and existing `.zip` installs continue to work.

The signature covers the whole app, `Info.plist`, `Contents/Helpers/*` and resources included. So the
release holds the whole `Mango Harness.app`, and an update replaces the folder in one atomic swap,
whatever its name or place.

#### Installing from the DMG (local mode by default)

Open `mango-harness-<build>-macos-aarch64.dmg` and drag `Mango Harness.app` to `Applications` (or
open it directly from the DMG). On a clean Mac with no `~/.config/mango-harness/client.toml`:

1. Opening `Mango Harness.app` automatically generates an owner token at
   `~/.config/mango-harness/token` (`0600`), installs `~/Library/LaunchAgents/dev.mango.harnessd.plist`,
   starts the bundled local `mango-harnessd` on `http://127.0.0.1:4870`, and connects without any
   terminal steps.
2. If opened from a read-only or translocated path (`/Volumes/...` or `AppTranslocation`), the app
   stages a persistent copy of the signed helpers into `~/.local/share/mango-harness/local/bin/` so
   the LaunchAgent survives DMG ejection and reboots. Moving the app to `/Applications/` switches the
   LaunchAgent to `/Applications/Mango Harness.app/Contents/Helpers/mango-harnessd`.
3. If `~/.config/mango-harness/client.toml` already points to a remote daemon (for example a Linux
   VPS over Tailscale), the app leaves `client.toml` untouched and does not install or start a local
   daemon.
4. If the daemon is managed by an `[update]` feed (`~/.local/share/mango-harness/current/bin/mango-harnessd`),
   the app preserves that path so lockstep auto-updates never conflict with the bundled binaries.
5. Inspect or manage the local daemon from the CLI with `mh daemon status`, `mh daemon install`,
   `mh daemon start`, `mh daemon stop`, and `mh daemon restart`.

To install from the zip archive instead:

```sh
gh release download v0.0.1 --pattern '*macos-aarch64.zip'
ditto -x -k mango-harness-0.0.1-macos-aarch64.zip mango-harness && mv "mango-harness/Mango Harness.app" /Applications/
```

The user needs permission to write in `/Applications`, or the app cannot update itself.

### Install as a service

`packaging/install.sh <mango-harnessd> <feed>` writes the `[update]` section, installs the newest
release and starts it as a systemd user unit on Linux or a launchd agent on macOS. It stops if the
config already names another feed. On the server, with the feed of the last section:

```sh
packaging/install.sh stage/linux-x86_64/bin/mango-harnessd ~/mango-harness-feed
loginctl enable-linger          # once, keeps the daemon running without a session
```

From then on, publishing into the feed is all a new release needs.

## Data

`~/.local/share/mango-harness/`:

| File | Content |
|---|---|
| `workspace.sqlite3` | `events` (the log), `snapshot` (the state every 500 events and on stop), `commands` (outcomes by client), `device_tokens` (hashes) |
| `releases/<build>/`, `current`, `previous` | Installed releases, and links to the active one and the one before it |
| `outbox/` | On a computer with the desktop: messages waiting for the daemon, mode 0600 |
| `daemon.lock` | Held while a daemon runs, a second one refuses to start |

The log keeps the last 10,000 events. An event is written to SQLite before any client sees it. If
SQLite cannot write, the command fails, the daemon exits with an error and the service manager
restarts it from the last event on disk. A power cut can lose the last moments of the log. Clients
that saw them get a snapshot when they reconnect.

A newer build reads the snapshot of an older one, so every field added to a persisted protocol type
needs `#[serde(default)]`.
