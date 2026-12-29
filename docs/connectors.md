# Connectors

One MCPJungle gateway serves the Chief and every deployed agent. `crates/mh-connectors` runs it
and decides which tools exist.

```
agents ──> http://127.0.0.1:8080/mcp ──> mcpjungle (private port) ──> MCP servers
           served by the daemon          enterprise mode, SQLite
```

## How the gateway runs

- `scripts/fetch-mcpjungle.sh [dir] [platform]` downloads the pinned release and checks its
  SHA-256. The default directory is `target/debug`. The bundle ships `mcpjungle` next to
  `mango-harnessd`.
- The daemon serves `gateway_url` from the start. It launches `mcpjungle` the first time something
  needs it: a connected server at startup, a `Connect` or `AddServer` command, or an agent request.
- `mcpjungle` listens on a random loopback port. The daemon checks `/health` every 10 s, restarts it
  after a crash or three missed checks (backoff from 500 ms to 32 s), and stops a process left
  behind by a killed daemon. `Domain::stop` ends it gracefully before the daemon exits or updates.
  Requests in progress at the endpoint get half a second to finish and are then cut.
- `connectors::Event::Gateway` carries the URL and status. `Ready` also covers a gateway that is
  idle and will start on demand.

| Variable | Default | Purpose |
|---|---|---|
| `MANGO_HARNESS_GATEWAY_ADDR` | `127.0.0.1:8080` | Endpoint for agents, loopback only. Tests use `127.0.0.1:0` |
| `MANGO_HARNESS_MCPJUNGLE` | `mcpjungle` next to the daemon | Path of the binary |

Files live in `<data dir>/connectors/` (mode 0700):

| File | Content |
|---|---|
| `connectors.json` | Servers with their full URL or command, exposure, tool toggles and relay keys. This is the source of truth |
| `credentials/` | What the owner typed and the login of each server (mode 0600). See [Where credentials live](#where-credentials-live) |
| `gateway-token` | MCPJungle admin token |
| `mcpjungle.db`, `mcpjungle.log`, `mcpjungle.pid` | MCPJungle state. It has the relay keys and no secret of a vendor |

The folder appears on first use, readable only by its owner.

On every start the daemon applies the exposure and toggles of `connectors.json` to MCPJungle before
any agent gets access. If `mcpjungle.db` is lost, the daemon registers the servers again. One that fails is
tried again on every start. One that needs OAuth waits for the owner to connect it, and so does one
that never answers, because a hung registration restarts the gateway.

## Tool toggles (no tool blocking)

Mango Harness does **not** block any tool from any MCP server by name or pattern (owner decision).
Every discovered tool is available by default (`enabled: true`, `blocked: false`) and can be
enabled or disabled freely with the normal per-tool toggles in Settings > Connectors or via
`mh connector tools|enable-tool|disable-tool`.

Any legacy `connectors.json` entries saved with `blocked: true` are automatically unlocked and
migrated to `blocked: false, enabled: true` on load, while explicit manual toggles set by the owner
(`enabled: false`) are preserved. Tool descriptions come from the server itself. A catalog row has
no tools until its first connection.

MCPJungle's own toggles are not enough. In 0.4.7, `POST /api/v0/tools/invoke` runs disabled tools,
development mode has no authentication, and registering a server enables all its tools. The daemon
closes those gaps:

1. `mcpjungle` runs in enterprise mode and only the daemon holds its tokens.
2. The agents' endpoint serves `/mcp` but not MCPJungle's admin API, and rejects requests from
   non-local web pages.
3. A new server stays outside the agents' allow-list until its configured toggles are applied.
4. The endpoint reads every request and only lets through calls to tools that are enabled in
   `connectors.json`, whatever MCPJungle's state is. It also refuses batches and ambiguous messages.

Hiding a server (`SetExposed`) also hides its prompts and resources. If a change cannot be applied or
saved, it is undone and the command fails.

A process running as the same user can still read the files above. Per-tool toggles control what
agents can invoke through the gateway, not a hostile local process.

## Add a server

Every server is added the same way, with a URL or a command and an optional name:

```
https://mcp.context7.com/mcp
npx -y some-mcp-server --flag
```

The daemon tries to connect, and the row says what comes next:

| The row has | Meaning | The client |
|---|---|---|
| `connected` | It works | Shows its tools |
| `authorization_url` | The server wants a login | Opens that page |
| `missing` | The server needs something first | Asks for exactly that and sends it in `Connect` |

What can be asked for or typed, all optional:

| Field | For | Example |
|---|---|---|
| `token` | Servers that take a bearer token | GitHub's personal access token |
| `headers` | Servers with their own header | `X-Api-Key` |
| `variables` | Commands. A leading `KEY=value` in the command does the same | `DATABASE_URI` |
| `client_id`, `client_secret` | Logins where a client cannot register itself | Slack |
| `scopes` | Logins, to ask for other permissions than the suggested ones | `canvases:write` |

- An omitted field keeps the stored value and an empty one deletes it. A `Connect` with credentials
  signs in again, also when the server is connected.
- A credential that is in `credentials` and in `missing` was refused by the server. A login only shows
  that a client is wrong at its end, so the row asks for the client again when the vendor rejects it.
- Every `Connect` ends by sending the server's row (`ServerUpserted`), also when nothing changed.
  `AddServer` does it too when the server stays in the list.
- A server that connects without a login still gets one when it has a `client_id` and publishes OAuth
  metadata. Google's servers list their tools to anyone and refuse every call.
- `Disconnect` removes an added server with its credentials. Catalog rows stay and keep both their
  toggles and their credentials.
- Commands run from `<data dir>/connectors` with the daemon's `PATH`, so use absolute paths for files.
- Remote servers must use Streamable HTTP. The old SSE transport is not supported.
- Agents see tools as `<server id>__<tool>`. The id is the name in lowercase, with dashes.
- The visible endpoint never shows URL queries, passwords, arguments or long path segments that look
  like tokens. Even so, type secrets as credentials: arguments reach `mcpjungle.db` as they are.

The catalog is data (`src/catalog.json`): a name, a URL or a command, what it needs, suggested scopes
and extra parameters for its login page. An added server with the URL of a row gets the same data, so
a second Slack workspace or Gmail account works like the first.

### Vendors that need a client id once

These vendors do not let a client register itself. Create an OAuth client there with the redirect URL
`http://localhost:8080/oauth/callback`. The others only need `Connect`.

| Vendor | What to create | Notes |
|---|---|---|
| Slack | An [internal app](https://docs.slack.dev/ai/slack-mcp-server/) in each workspace, with MCP turned on and the row's scopes as user scopes | The scopes leave out `chat:write` and `files:write`, so the token itself cannot send messages or upload files |
| Google | A web client in a [Google Cloud project](https://developers.google.com/workspace/gmail/api/guides/configure-mcp-server). One serves Gmail and Calendar | The scopes read mail and create drafts, but cannot send. In a project of type `External` in `Testing` the login ends after 7 days |
| GitHub | Nothing if you use a fine-grained personal access token as `token`. Otherwise a GitHub app | Without `Contents: write` the token cannot merge |

No real account has been connected yet. Slack does not document which scope
`slack_send_message_draft` needs and lists only the tools that the token's scopes allow, so check that
it appears after the first login. If it does not, do not add `chat:write` without the owner's decision.

`postgres-mcp` 0.3.0 pins a dependency that no longer exists on PyPI. This install works:

```sh
echo 'pglast>=7.20,<8' > overrides.txt
uv tool install postgres-mcp==0.3.0 --with 'mcp<2' --overrides overrides.txt
```

### The login

The vendor redirects to `http://localhost:8080/oauth/callback`.

- On the daemon's machine, the endpoint receives the redirect itself.
- On another computer, the desktop client listens on that same port and sends the full URL it
  received in `CompleteAuthorization { callback_url }`, also when the vendor answers with an error.

The `redirect_uri` and `state` stay readable in `authorization_url`. A login that is denied,
rejected by the vendor or older than 10 minutes clears `authorization_url`, and completing it returns
an error. A login ends when `MANGO_HARNESS_GATEWAY_ADDR` changes.

The daemon is the only one that renews a login. MCPJungle would try only when its own clock says so,
and vendors that change the refresh token on each use would end the login of whoever comes second.
The daemon renews when the token expires or a call gets a 401. It renews once at a time per server,
calls that arrive meanwhile wait for the result, and the call that got the 401 is repeated once.

| The vendor | The server | The agent gets |
|---|---|---|
| Refuses the refresh token, or answers 401 and there is nothing to renew with | Stops being connected. The row has a new `authorization_url`, or the refused token or header in `missing` | `its login ended and the owner has to connect it again` |
| Refuses the owner's OAuth client on a renewal | Stops being connected, with the client in `missing` | The same |
| Is down, slow, or answers 429 or 5xx to a renewal | Stays connected | `its login could not be renewed now, try again later` |
| Answers 401 again after a renewal, or to one call of a server that connected without credentials | Stays connected | `the server refused this call` |

The tool toggles stay for when the server comes back. The new login page expires after 10 minutes like
any other, and the row is then disconnected until the owner connects it. If the daemon cannot get that
page, it tries again on the next start. It only notices on a call, so a login that ended while nobody
used it still shows as connected. Stopping the daemon waits up to 8 s
for a renewal in progress.

## Where credentials live

MCPJungle writes what it gets to `mcpjungle.db` in plain text, so it never gets a secret:

- **Remote servers** are registered with the daemon's own address, `/upstream/<server id>`, and a random
  key that only works there. The daemon adds the token and the headers to each request.
- **Logins** pass through the daemon too, from the registration of a client to every renewal. It keeps
  what the vendor issues, tokens and client secret, in `<server id>.login`. At the end of a login
  MCPJungle gets the same relay key, without a refresh token or an expiry, so it never renews.
- **Commands** are started through `sh`, which reads the variables from the server's file. They end up in
  the environment of that server's own process and nowhere else.

The daemon writes each change to a server's file once, with a rename, and a new refresh token is on
disk before it is used. `Disconnect` deletes the login of any server. On every start the daemon deletes
the files of servers that are not in `connectors.json` and the logins of servers that are not connected.
A damaged file counts as empty, so the row asks for its credentials or its login again. A server that redirects to another origin fails to connect, because the
credentials would go with the request; add it with its final URL.

A server can repeat a credential in its answer, for example in the text of a 403. The daemon replaces
every credential of that server with `[redacted]` before MCPJungle and the agent see the answer, also
percent-encoded, escaped in JSON, or as the parts of a `Basic` header, and also when it arrives split.
That covers the user, the password and long path segments of its URL, and in an error the query too.
Some values stay, because they also match ordinary data: under 4 characters, and in a successful answer
numbers and values under 8. The answer of a command server is not checked. A compressed answer cannot
be checked, so the daemon asks for none and refuses one.

Secrets do not go into events, logs, errors, the commands table or the desktop's outbox. The client id
and the scopes are not secret: both are part of the login page's address.

- A desktop that updates itself drops any `Connect` with credentials, `AddServer` or
  `CompleteAuthorization` it had not finished sending, so the owner repeats it.
- Credentials typed on a phone travel over the tailnet link, like everything else.

## Watchers

Event watchers live in `<data dir>/connectors/watchers.json` (mode 0600) with per-watcher polling
cursors in `<data dir>/connectors/watcher-cursors.json` (mode 0600). Per-bot watchers are managed
from each bot's sidebar/options (desktop and iOS); existing global watchers and shared watcher
configuration can be managed with `mh watcher list|show|save|toggle|remove`.

### Active-agent follow-up routing

When `update_active_agents` is enabled (default `true`, configurable via `--update-active-agents`
in `mh watcher save`), triage also inspects currently running top-level deployed agents
(`Planning` or `Running`, excluding bots, subagents, archived agents, finished/failed agents, and
agents waiting on an open approval gate). If the watcher configures `target_project`, candidates are
scoped strictly to that project.

A live note (equivalent to `mh send`) is delivered directly to a running agent only when all safety
checks pass:
- The triage decision picks an exact eligible `target_agent_id` with `confidence: "high"` and
  `ambiguous: false`.
- Any project returned by triage matches the chosen agent's folder.
- Deterministic strong-reference checks (ticket keys like `MED-412`, `PR #42`, Slack `thread_ts`)
  find no conflict with another running agent and no multi-agent mixed batch.
- At delivery time under the agent lock, the agent is still actively running and has no open gate.

When any check fails or the event is new work, the watcher falls back to its normal Chief escalation
or project dispatch flow.

### Slack polling and event selection

A Slack watcher (`--source slack --connector <slack-connector-id>`) polls its connector read-only
over MCPJungle on `poll_secs` (default 30 s, `0` disables polling). It never sends or schedules
Slack messages.

Each watcher selects which events to listen to via `events` (`--events` in `mh watcher save`):

| Source | Event IDs | Default when empty |
|---|---|---|
| `slack` | `dm`, `mention`, `channel_messages` | `dm` + `mention` (plus `channel_messages` if channels are configured) |
| `github` | `pull_request`, `issues`, `check_run`, `push`, `release` (or any event slug) | All events |
| `sentry` | `error`, `issue`, `metric_alert` | All events |
| `webhook` | Optional custom event types | All events |

For Slack:

- `dm` polls direct messages and group DMs (`im,mpim`) from other human users (`event.type: "message"`).
- `mention` polls public and private channel messages mentioning the owner (`<@owner_user_id>`,
  `event.type: "app_mention"`).
- `channel_messages` polls all human messages in channels without requiring an `@mention` and
  **including the owner's own messages**. When `channels` (`--channels`, e.g. `#general`, or Slack
  channel ID `C0123ABC`) or channel selectors in `--filter` are configured, polling is restricted
  to those channels. When `channels` is empty (and `--filter` has no channel selector), polling
  discovers and reads all accessible non-archived public and private channels via
  `slack_list_user_channels` (within existing pagination and per-poll limits). Bot messages are
  always ignored. Only enabled event sources are queried.

Examples:

```sh
# Listen to DMs and all accessible public/private channels (no explicit channel list)
mh watcher save team-slack "Team Slack" \
  --source slack \
  --connector slack \
  --events dm,channel_messages \
  --channels ""

# Listen to DMs, @mentions, AND all human messages in #comsec-shield
mh watcher save comsec-slack "Comsec Slack" \
  --source slack \
  --connector comsec-slack \
  --events dm,mention,channel_messages \
  --channels "#comsec-shield"

# Dedicated watcher for #comsec-shield only (skips DMs and other channels)
mh watcher save comsec-shield "Comsec Shield" \
  --source slack \
  --connector comsec-slack \
  --events channel_messages \
  --channels "#comsec-shield"

# Mentions only (no DMs, no channel feed)
mh watcher save comsec-mentions "Comsec Mentions" \
  --source slack \
  --connector comsec-slack \
  --events mention
```

Filter-based channel selectors (`event.channel:#name`, `event.channel_name:name`,
`event.channel:C...`, `channel:...`, `channel_name:...`) also remain supported for narrowing
events with `--filter`.

When `slack_search_public_and_private` is enabled, explicitly configured channels are queried via
`in:#<name>` / `in:<#<id>>` modifiers (including thread replies). When `channel_messages` monitors
all accessible channels (or when search is disabled), the poller discovers non-archived public and
private channels via `slack_list_user_channels` (up to 20 channels per poll) and reads them with
`slack_read_channel` (falling back to per-channel `slack_search_public_and_private` if
`slack_read_channel` is disabled).

## Tests

`cargo test -p mh-connectors` runs the real `mcpjungle` against a local stdio server and a local
OAuth vendor, and fetches the binary if it is missing. It needs `python3`. No test contacts a real
vendor.
