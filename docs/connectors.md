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
- `connectors::Event::Gateway` carries the URL and status. `Ready` also covers a gateway that is
  idle and will start on demand.

| Variable | Default | Purpose |
|---|---|---|
| `MANGO_HARNESS_GATEWAY_ADDR` | `127.0.0.1:8080` | Endpoint for agents, loopback only. Tests use `127.0.0.1:0` |
| `MANGO_HARNESS_MCPJUNGLE` | `mcpjungle` next to the daemon | Path of the binary |

Files live in `<data dir>/connectors/` (mode 0700):

| File | Content |
|---|---|
| `connectors.json` | Servers with their full URL or command and variables, exposure and tool toggles. This is the source of truth |
| `credentials.json` | Optional OAuth clients, tokens and variables, written by the owner |
| `gateway-token` | MCPJungle admin token |
| `mcpjungle.db`, `mcpjungle.log`, `mcpjungle.pid` | MCPJungle state, including the vendors' OAuth tokens |

The folder appears on first use, readable only by its owner. To write `credentials.json` before that,
create it with `mkdir -p`.

On every start the daemon applies the exposure and toggles of `connectors.json` to MCPJungle before
any agent gets access. A changed URL, command or credential takes effect after `Disconnect` and
`Connect`. If `mcpjungle.db` is lost, the daemon registers the servers again. One that fails is
tried again on every start. One that needs OAuth waits for the owner to connect it, and so does one
that never answers, because a hung registration restarts the gateway.

## Policy

`src/policy.rs` puts every tool in one of three groups:

| Group | On any server | Also on Slack servers |
|---|---|---|
| Blocked, cannot be turned on | Send, schedule, post, reply to, forward or publish messages, send an existing draft, merge pull requests | Upload or share files, because Slack can post a message with the file. Also edit messages, comment, and any other tool with a sending verb |
| Off, the owner may turn it on | | Every other tool that changes something (canvases, lists, to-dos, reactions, pins, new channels) and every tool that appears after the first connection |
| On | Everything else, including tools that only create or edit drafts | Tools that read, search, list or get, and `slack_send_message_draft` |

`SetToolEnabled` rejects a blocked tool. Tool descriptions come from the server itself. The state has no
text for the owner: clients write the summary and the reason of a blocked tool in the owner's language.
A catalog row has no tools until its first connection.

A Slack server is one whose URL is on `slack.com`, or that has a tool named `slack_*` or
`chat_postMessage`. Its row name does not matter.

The rules read names. On a server that is not Slack they can miss a tool with an unusual name, such
as `send_file`, `message_user` or `create_email`. Review the tools of a custom server when you add
it.

MCPJungle's own toggles are not enough. In 0.4.7, `POST /api/v0/tools/invoke` runs disabled tools,
development mode has no authentication, and registering a server enables all its tools. The daemon
closes those gaps:

1. `mcpjungle` runs in enterprise mode and only the daemon holds its tokens.
2. The agents' endpoint serves `/mcp` but not MCPJungle's admin API, and rejects requests from
   non-local web pages.
3. A new server stays outside the agents' allow-list until its tools are off. Only then are the
   allowed ones turned on.
4. The endpoint reads every request and only lets through calls to tools that are on in
   `connectors.json`, whatever MCPJungle's state is. It also refuses batches and ambiguous messages.

Hiding a server (`SetExposed`) also hides its prompts and resources. If a change cannot be applied or
saved, it is undone and the command fails.

A process running as the same user can still read the files above. The policy protects against what
agents do through the gateway, not against a hostile local process.

## Adding servers

`+ Agregar servidor` takes a remote URL or a stdio command, and an optional name:

```
https://mcp.context7.com/mcp
API_KEY=value npx -y some-mcp-server --flag
```

- Leading `KEY=value` words become environment variables. The visible endpoint never includes them,
  nor URL queries, passwords or long path segments that look like tokens.
- Stdio commands run from `<data dir>/connectors` with the daemon's `PATH`, so use absolute paths for
  files.
- Remote servers must use Streamable HTTP. The old SSE transport is not supported.
- Agents see tools as `<server id>__<tool>`.
- `Disconnect` removes a custom server. Catalog rows stay and keep their toggles.

## Vendor login

When a server needs OAuth, `Connect` succeeds with `connected: false` and sets
`authorization_url`. The client opens it for the owner, and the vendor redirects to
`http://localhost:8080/oauth/callback`.

- On the daemon's machine, the endpoint receives the redirect itself.
- On another computer, the desktop client listens on that same port and sends the full URL it
  received in `CompleteAuthorization { callback_url }`, also when the vendor answers with an error.

The `redirect_uri` and `state` stay readable in `authorization_url`. A login that is denied,
rejected by the vendor or older than 10 minutes clears `authorization_url`, and completing it returns
an error in Spanish.

MCPJungle 0.4.7 cannot find the OAuth metadata of some vendors, such as Slack and Atlassian
([issue 292](https://github.com/mcpjungle/MCPJungle/issues/292)). The daemon detects this and
registers those servers through `/upstream/<server id>`, which publishes the metadata where MCPJungle
looks for it and forwards everything else unchanged, except calls to tools that are not on. Those
servers need a new login if `MANGO_HARNESS_GATEWAY_ADDR` changes.

| Server | What it needs before `Conectar` works |
|---|---|
| Linear, Atlassian, Notion, Sentry | Nothing |
| Slack | `oauth_client_id`, `oauth_client_secret` and `oauth_scopes` of a Slack app |
| GitHub | `bearer_token`, or `oauth_client_id` and `oauth_client_secret` of a GitHub app |
| Postgres | `env.DATABASE_URI`, and the `postgres-mcp` command in the daemon's `PATH` |
| Google Calendar, Gmail | A `calendar-mcp` or `gmail-mcp` command in the daemon's `PATH` |

```json
{
  "slack": { "oauth_client_id": "...", "oauth_client_secret": "...", "oauth_scopes": ["..."] },
  "github": { "bearer_token": "..." },
  "postgres": { "env": { "DATABASE_URI": "postgresql://..." } }
}
```

The key is the server id. Catalog rows use `slack`, `github`, `linear`, `jira`, `notion`, `gcal`,
`gmail`, `sentry` and `postgres`. The id of an added server is its name in lowercase, with dashes
instead of spaces.

`Connect` and `AddServer` also take these values in an optional `credentials` field, so the owner can
type them in Settings: `client_id`, `client_secret`, `token`, `headers`, `variables` and `scopes`.
The daemon does not use that field yet. Until it does, write the file.

- An omitted field keeps the stored value and an empty one deletes it.
- Values only travel from the client to the daemon. A server shows the names of what it has in
  `credentials` and of what it needs in `missing`, never a value.
- Secrets do not go into events, logs, errors, the commands table or the desktop's outbox. The client
  id and the scopes are not secret: both are part of the vendor's login page address.
- A desktop that updates itself drops any `Connect` with credentials, `AddServer` or
  `CompleteAuthorization` it had not finished sending, so the owner repeats it.
- Credentials typed on a phone travel over the tailnet link, like everything else.

`postgres-mcp` 0.3.0 pins a dependency that no longer exists on PyPI. This install works:

```sh
echo 'pglast>=7.20,<8' > overrides.txt
uv tool install postgres-mcp==0.3.0 --with 'mcp<2' --overrides overrides.txt
```

Register `http://localhost:8080/oauth/callback` as the redirect URL of those apps. Google's official
servers are not used because they accept unauthenticated connections and only fail when a tool runs,
so MCPJungle never starts their login.

### Slack

Only Marketplace apps and internal apps can use
[Slack's server](https://docs.slack.dev/ai/slack-mcp-server/), and it does not register clients by
itself. Each workspace needs its own internal app, its own row and its own credentials:

1. Create an internal app in the workspace, turn on MCP access and add
   `http://localhost:8080/oauth/callback` as a redirect URL.
2. Add its credentials under the row's id. The catalog row is `slack`. A second workspace added with
   the name `Slack Equipo` is `slack-equipo`.
3. Press `Conectar`, or add the row with `https://mcp.slack.com/mcp`.

Ask for these user scopes. They leave out `chat:write` and `files:write`, so the token itself cannot
send messages or upload files:

```json
[
  "search:read.public", "search:read.private", "search:read.mpim", "search:read.im",
  "search:read.files", "search:read.users", "channels:history", "groups:history",
  "mpim:history", "im:history", "channels:read", "groups:read", "mpim:read", "im:read",
  "users:read", "users:read.email", "files:read", "canvases:read", "lists:read",
  "reactions:read", "pins:read", "todos:read", "emoji:read"
]
```

Not verified: Slack does not document which scope `slack_send_message_draft` needs, and no real
workspace has been connected yet. Slack only lists the tools that the token's scopes allow, so check
that the draft tool appears after the first login. If it does not, do not add `chat:write` without
the owner's decision.

Turning on a tool that changes something also needs its scope, such as `canvases:write`. A change of
scopes takes effect after `Desconectar` and `Conectar`. On the catalog row the tools that appear start
off. `Desconectar` removes any other row, so add it again.

## Tests

`cargo test -p mh-connectors` runs the real `mcpjungle` against a local stdio server and a local
OAuth vendor, and fetches the binary if it is missing. It needs `python3`. No test contacts a real
vendor.
