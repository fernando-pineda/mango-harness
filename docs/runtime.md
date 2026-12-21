# Runtime

`mh-runtime` runs the Chief and the deployed agents, each one through its provider's own CLI.
`mh-curator` reviews finished tasks. `mh` is the command the Chief and the agents use.

The provider's harness stays untouched: no hooks, no patched prompts, no wrapped tools. A session
gets only these extras:

| Session | System text | Tools |
|---|---|---|
| Chief | `chief.instructions`, `rules.text` and the Chief skill | The shared connectors gateway |
| Deployed agent | The project's `instructions` | The gateway and its own browser |
| Transcription, reviews | None | None, every permission request is rejected |

The CLI also reads the owner's own configuration, as it does in a terminal, including any tool
servers set up there. Each session starts its own copy of those servers. For `anthropic` the
claude.ai connectors are turned off (`ENABLE_CLAUDEAI_MCP_SERVERS=false`), so connectors come only
from the gateway.

## Providers

Settings → Proveedores holds `enabled`, `command` and `default_model` for each one. An empty command
uses the first of these found in the login shell's `PATH`:

| Provider | Command | Usage shown | Source |
|---|---|---|---|
| `anthropic` | `claude-agent-acp` | Shortest plan window reported | The CLI's own quota status |
| `google` | `agy acp`, then `gemini --acp` | 5 hour Gemini window | `agy usage --json` |
| `openai` | `codex-acp` | Shortest plan window reported | The CLI's own quota status |
| `fireworks` | `opencode acp` | Monthly spend against its limit | `GET /v1/accounts/{id}/quotas`, needs `FIREWORKS_API_KEY` in the login shell |

Usage and models are read every 10 minutes while the owner is using a device (`SetActive`), on
`RefreshUsage`, when a provider's settings change and when a session reports it. With nobody there and
no work, the runtime starts no process. A provider
without a real number shows none.

A CLI that does not open a session in 2 minutes ends the turn with the reason.

Sign in with each CLI on its own. The runtime never reads or stores provider credentials.

An empty model uses the CLI's default. A model the provider does not offer is skipped with a log
line. For reviews the runtime then takes a light one from the models the provider reports.

## Permissions

Deployed agents and the Chief work unattended, so each permission request is allowed once. Slack is
the exception: only tools that read or draft pass, and a command that names Slack's message or file
endpoints is rejected (`mh` itself is not). This only covers what the CLI asks about. A tool the owner already allowed in
that CLI does not ask, so the connector policy of the gateway is the second lock.

## Chief

- `#folder` picks the project. `@` is never used.
- The Chief dispatches by running `mh dispatch`. The runtime adds the new agent's id to `routed` of
  the reply being written.
- Edit and regenerate rewind the conversation to that message and start a new provider session with
  the earlier messages as context.
- A voice note goes to the first enabled provider that accepts audio. The transcript becomes the
  message. WebM/Opus, MP4/AAC, WAV and Ogg/Opus were checked with `agy`.
- `rules.skill_path` replaces the bundled `skill/chief/SKILL.md`. If no file is there, the bundled
  one is used.

## Deployed agents

Each one works in `worktrees/<folder>/<agent>` on a new branch `mh/<title>-<id>`. The branch starts
from the remote's default branch, fetched first, or from the current commit when there is no remote. The first line of the task is its title. A name is never shared by two
agents in the panel. Subagents of the provider show nested under their agent.

| Command | Effect |
|---|---|
| `OpenGate` | Status `gate`, with the real diff of the given paths. Paths without changes are refused |
| `ApproveGate`, `RequestChanges` | Sent to the agent as its next message |
| `AttachPr` | Reads the branch's pull request with `gh pr view`, again every minute while checks run |
| `AttachEvidence` | Copies PNG, JPEG or WebP files |
| `Stop` | Cancels the turn and drops what was waiting. A later note starts it again |
| `Dismiss` | Removes the agent and its worktree. The branch stays, and so does a worktree with uncommitted work |

A decision must carry the id of the open gate. Another id, or none while a gate is open, is refused.
`gate: null` is valid only for a pull request or evidence. A decision is saved before it is answered,
so it survives a restart. In `mh`, a deployed agent cannot approve, request changes, stop or dismiss.

Diffs start where the branch left its target, so a rebase does not show other people's changes.

`GET /v1/agents/{agent}/evidence/{file}` serves the evidence images.

## Restart and resume

On `Domain::stop` every provider process ends, with the tools it was running, and the unfinished
turn stays recorded. On start, the Chief and each agent cut in the middle of a turn reopen the same
provider session and continue. A message that had not reached the provider yet is sent then. One
that failed or was stopped before it got there goes along with the next message, as context. If the
provider cannot reopen the session, a new session gets the summary and
the recent messages. Agents waiting on a gate keep waiting.

Run the daemon so that only it gets the stop signal (`KillMode=mixed` in a systemd unit). If the
providers get it first, their turns end as failed instead of resuming.

An idle provider process ends after 10 minutes and the next message reopens its session.

## Auto-compaction

With `rules.auto_compact` on, a conversation is compacted when:

- a turn ends at or above `compact_threshold_pct` of the model's context (70 to 90, 80 by default),
- the provider reports that it compacted on its own, or
- it has 4 messages or more and 30 minutes pass without activity.

The next message opens a new session that starts from a summary of at most 4 KB. This is Mango ADE's
behaviour plus the threshold. ADE's wake-up directive is left out, because it would add a prompt of
ours to the harness. A provider that does not report context use only gets the other two rules.

## Self-learning

When an agent finishes or fails, `mh-curator` reads its transcript with
`chief.self_learning.provider` and `model`, at most two reviews at a time, never in the chat. Lessons
become Memorias (decisions, mistakes to avoid) or Wiki (how things work) entries for that folder.
With `self_learning.enabled` off, nothing runs, and tasks that end meanwhile are not reviewed later.

## `mh`

```
mh projects | status
mh dispatch '#folder' "task" [--provider ID]
mh report [--progress N] ["status"]
mh gate "title" [--summary S] [--fact F]... [--warn W]... [--path FILE]...
mh pr
mh evidence "title" --after FILE [--before FILE] [--summary S] [--note N]...
mh approve NAME [--gate ID]
mh changes NAME "note" [--gate ID]
mh stop NAME | dismiss NAME
mh memorias '#folder' | wiki '#folder'
```

It reads the URL and token like any other client (`docs/daemon.md`). `MH_AGENT`, set in each
session, tells the daemon who is calling.

## Data

Under the daemon's data directory:

| Path | Content |
|---|---|
| `sessions/chief/`, `sessions/<agent>/` | `session.json` (provider session, summary, unfinished turn), `transcript.jsonl`, and `agent.json` for agents |
| `worktrees/<folder>/<agent>/` | The agent's worktree |
| `evidence/<agent>/` | Evidence images |
| `learning/<folder>/{memorias,wiki}/<id>.md` | One entry per file |

## Tests

`cargo test -p mh-runtime -p mh-curator -p mh-cli`. The integration tests drive a small fake provider
(`crates/mh-runtime/tests/support/fake_agent.rs`) over the same protocol as the real CLIs, and use no
account or network.
