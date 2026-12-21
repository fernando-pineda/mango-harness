# iOS app

Native companion for iPhone (`apps/ios`, Swift 6, iOS 26 or later). It is one more client of the
daemon: same state, same commands, no data of its own beyond a cache and the messages in its queue.

## Layout

| Path | Role |
|---|---|
| `apps/ios/HarnessKit` | Swift package without UI imports |
| `HarnessKit/Sources/HarnessProtocol` | One file per module of `crates/mh-protocol`: models, commands, events, reducers. `Workspace` is the observable state |
| `HarnessKit/Sources/HarnessSync` | Socket, reconnection, message queue, cache, pairing link, Keychain |
| `apps/ios/contract` | Rust program that writes the contract JSON from the real serde types |

No third-party dependencies.

## Test

On a Mac with Xcode 27:

```sh
cd apps/ios/HarnessKit && swift test
swift format lint -r --configuration ../.swift-format Sources Tests Package.swift
```

`LiveDaemonTests` runs against a real daemon when `MANGO_HARNESS_URL` and `MANGO_HARNESS_TOKEN` are
set, and also pairs and revokes a phone when `MANGO_HARNESS_LINK` holds a fresh pairing link. It adds
and removes a project, so point it at a throwaway daemon.

## Contract with Rust

`HarnessProtocolTests/Contract` holds `messages.json` (every client and server message) and
`reducers.json` (every event with the state of its domain after it). The tests replay the events and
compare each state with the one Rust reached. After a change in `crates/mh-protocol`:

```sh
apps/ios/contract/generate.sh
```

An app and a daemon of different builds talk to each other, so the wire has these rules:

- A new field needs `#[serde(default)]` in Rust and `@Default` or an optional in Swift. Swift ignores
  fields it does not know.
- A new event is fine: an app that does not know it asks for a whole snapshot.
- A new server message is fine: an app that does not know it ignores it.
- `set_general`, `set_chief`, `set_rules` and `upsert_project` replace the whole struct, but the daemon
  keeps the stored value of any field the app did not send. An older app never resets a field it does
  not know. An explicit `null` does replace the value, so the app must not send one for a field it
  cannot show.
- A new value in an existing enum (`Status`, `Inspector`, `Theme`...) breaks the snapshot of an older
  app. That needs a new `PROTOCOL_VERSION`.

## Sync

- `Hello` carries a `client_id` kept for the life of the installation and the last `seq` applied.
  `seq` can jump; any larger value is the next event.
- Command ids are saved before they are used and never repeat, because the daemon answers a repeated
  id with the outcome it recorded.
- Chat messages, typed or recorded, go through a queue saved on the phone. They go out in order when
  the link is up. If the reply is lost the same id goes out again, so a message runs once.
- Every other command needs a live link. Offline it fails at once, and if the link drops before the
  reply it ends as `unconfirmed` and is never repeated. An approval always names its gate.
- A dropped link shows as `offline` only after 3 seconds. Coming back to the foreground probes the
  link for 1.5 seconds and reconnects if it is dead.
- The app says `set_active` after every `Welcome` and when it enters or leaves the foreground. A new
  connection counts as inactive until then.
- The heartbeat waits 30 seconds for a pong, because a pong queues behind the message being sent. The
  daemon also drops a client after 30 seconds without a complete message, which limits one recording
  to what the network can send in that time.
- If the daemon speaks another `protocol`, the app keeps the last state, read only.
- The app is paired with `mangoharness://connect?url=...&code=...`: `POST /v1/pair` trades the code for
  this phone's own token, which lives in the Keychain. A 401 stops the client; the app then forgets
  the token, the cache and the queue, and has to be paired again.
- The cache and the queue are left out of backups, so a restored phone never repeats a command id.
