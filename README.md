# Mango Harness

One workspace to talk with the Chief and watch the agents it deploys, from desktop or mobile.

- `crates/mh-daemon`: thin daemon (`mango-harnessd`), communication and session persistence.
- `apps/desktop`: native desktop client built with Rune.
- `apps/mobile`: mobile companion served by the daemon.
- `crates/mh-protocol`: wire types shared by every client.

See `docs/architecture.md` and `docs/ownership.md`.

## Develop

```sh
cargo check --workspace
cargo run -p mango-harness-desktop
cargo run -p mango-harness-desktop -- --snap main-chat.png --scene main-chat
```
