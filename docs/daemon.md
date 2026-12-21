# Daemon

`mango-harnessd` persists the workspace, keeps every device in sync and routes commands to the
domain services. It adds nothing to a provider's harness.

## Run

```sh
cargo run -p mh-daemon                       # reads ~/.config/mango-harness/daemon.toml if present
cargo run -p mh-daemon -- --config my.toml
RUST_LOG=mh_daemon=debug cargo run -p mh-daemon
```

SIGTERM or Ctrl-C stops it: it waits up to 10 seconds for the commands in flight, calls
`Domain::stop` on every service (stop your child processes there, 10 seconds at most) and writes a
snapshot.

## Config

`~/.config/mango-harness/daemon.toml`, every key optional:

```toml
bind = ["127.0.0.1:4870", "100.64.0.7:4870"]   # add the tailnet address to reach it from other devices
data_dir = "/home/me/.local/share/mango-harness"
```

Clients read `~/.config/mango-harness/client.toml` (`url = "http://100.64.0.7:4870"`) and the
token file. `MANGO_HARNESS_URL` and `MANGO_HARNESS_TOKEN` override them.

## Auth

The first run writes a random device token to `~/.config/mango-harness/token` (mode 0600). Copy it
to each device. Every `/v1` path needs it, as `Authorization: Bearer <token>` or `?token=<token>`.

## Endpoints

| Path | Purpose |
|---|---|
| `GET /v1/ws` | Sync socket |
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
   Commands of one domain run in order per connection. A slow domain does not hold back another.

A command runs once per `(client_id, id)`. If the link drops before the `Reply`, connect again with
the same `client_id` and send the same command with the same `id`: the daemon answers with the
recorded outcome, or waits for it if the command still runs. It remembers outcomes for 30 days, also
across restarts. Never reuse a pair: a client that restarts its counter must take a new
`client_id`. If the daemon died in the middle of a command, the outcome is an error that says so and
the command is not run again.

The daemon pings every 10 seconds and drops a client that stays silent for 30.

`build` is `mh_protocol::envelope::BUILD`: the `MH_BUILD` variable at compile time, or
`<version>-dev` without it.

## Client library

```rust
let client = Client::connect(Config::load(ClientKind::Desktop)?, waker); // Rune's setup waker
client.poll();      // applies what arrived, returns the daemon's new events
client.revision();  // grows when state, link or failures changed, snapshots included
client.send(command);
client.take_failures(); // commands the daemon rejected, with the reason
client.fetcher("/v1/journeys/a/1.png"); // closure for a loader thread, takes the byte limit
client.endpoint();  // URL and token, `endpoint.ws(path)` for the browser stream
```

A settings command shows in `state()` at once. The daemon's event confirms it, and a rejection puts
the daemon's value back. Commands sent while offline, or whose reply was lost, go out again on the
next connection and still run once.

`Client::offline(state)` has no daemon: it applies settings and connectors commands to its own state
and `sent()` returns everything it was given.

## Data

`~/.local/share/mango-harness/`:

| File | Content |
|---|---|
| `workspace.sqlite3` | `events` (the log), `snapshot` (the state every 500 events and on stop), `commands` (outcomes by client) |
| `daemon.lock` | Held while a daemon runs, a second one refuses to start |

The log keeps the last 10,000 events. An event is written to SQLite before any client sees it. If
SQLite cannot write, the command fails, the daemon exits with an error and the service manager
restarts it from the last event on disk. A power cut can lose the last moments of the log. Clients
that saw them get a snapshot when they reconnect.

A newer build reads the snapshot of an older one, so every field added to a persisted protocol type
needs `#[serde(default)]`.
