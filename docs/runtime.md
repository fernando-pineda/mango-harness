# Runtime

`mh-runtime` runs the Chief and the deployed agents, each one through its provider's own CLI.
`mh-curator` reviews finished tasks. `mh` is the command the Chief and the agents use.

The provider's harness stays untouched: no hooks, no patched prompts, no wrapped tools. A session
gets only these extras, and the [Slack rules](#slack):

| Session | System text | Tools |
|---|---|---|
| Chief | `chief.instructions`, `rules.text` and the Chief skill | The shared connectors gateway |
| Deployed agent | The project's `instructions` | The gateway and its own browser |
| Transcription, reviews | None | None. The CLI starts without any tool server, must ask before every tool, and each request is rejected |

The Chief's and the agents' CLI also reads the owner's own configuration, as it does in a terminal,
including any tool servers set up there. Each session starts its own copy of those servers. For `anthropic` the
claude.ai connectors are turned off (`ENABLE_CLAUDEAI_MCP_SERVERS=false`), so connectors come only
from the gateway.

## Providers

Settings → Proveedores holds `enabled`, `command` and `default_model` for each one. An empty command
uses the first of these found in the login shell's `PATH`:

| Provider | Command | Usage shown | Source |
|---|---|---|---|
| `anthropic` | `claude-agent-acp` | Shortest plan window reported | The CLI's own quota status |
| `google` | `agy acp` | 5 hour Gemini window | `agy usage --json` |
| `openai` | Stays off, see [Slack](#slack) | None | |
| `opencode` | `opencode acp` | None | |
| `zcode` | `zcode-acp-server` (or `zcode-acp server`) | Shortest plan window reported | `account/usage_stats` (GLM Coding Plan / Start Plan) |

Usage and models are read every 10 minutes while the owner is using a device (`SetActive`), on
`RefreshUsage`, when a provider's settings change and when a session reports it. While the
owner is there they are also read when a window's reset time passes, once per reset: a provider that
still reports the old window then waits for the next 10 minutes. With nobody there and no work, the runtime starts no process. A provider
without a real number shows none.

A CLI that does not open a session in 2 minutes ends the turn with the reason.

Sign in with each CLI on its own. The runtime never reads or stores provider credentials.

An empty model uses the CLI's default. A model the provider does not offer is skipped with a log
line. For reviews the runtime then takes a light one from the models the provider reports.

`claude-agent-acp` brings its own Claude CLI. An `anthropic` session runs the `claude` in the login
shell's `PATH` instead when it is the same version or newer, so the newest models work. The runtime
sets `CLAUDE_CODE_EXECUTABLE` for that, unless the owner's shell already does. A `claude` that is a
script is not used, because it could add flags of its own. The provider's `default_model` goes in
`ANTHROPIC_CUSTOM_MODEL_OPTION`, so the CLI offers it even when its list does not.

## Permissions

Deployed agents and the Chief work unattended, so each permission request is allowed once. Slack is
the exception.

### Slack

An agent may read Slack and save drafts with `slack_send_message_draft`. It never sends, uploads,
reacts, edits or changes anything else there. One list decides, `mh_connectors::policy`, which the
connectors gateway uses too. A tool that policy leaves `Off` stays rejected in a session, even if
the owner turned it on in the gateway.

A CLI does not always ask before it uses a tool: Claude's `auto` mode decides alone, and the owner
may have told a CLI to always proceed. So each session starts with rules of its own that make the CLI
refuse the known sends, or ask the runtime. They add no prompt and no hook, and the owner's files are
only read.

| Provider | Tested from | How the rules get in | Known sends | Other Slack tools and commands |
|---|---|---|---|---|
| `anthropic` | 0.119.0 | `settings` option of the session | Denied by the CLI | Asks |
| `google` | 1.6.1 | A copy of the owner's settings in `providers/google/`, passed with `--cli_dir_name` | Asks | Asks about every connector tool and command |
| `opencode` | 2.6.6 | `OPENCODE_CONFIG_CONTENT` | Denied by the CLI | Asks |
| `zcode` | 0.118.5 | Isolated `XDG_CONFIG_HOME` (`mode: build` / `plan`) + `ZCODE_DISALLOWED_TOOLS`, plus isolated `ZCODE_HOME` for reviews | Denied by the CLI + runtime guard | Asks |

A session does not start when the rules cannot be applied: the CLI reports another name or an older
version, a configuration file cannot be read, the owner's OpenCode configuration has a policy that
lifts them, or `google`, `opencode`, or `zcode` has a custom command that does not start its own CLI.
`openai` stays off until its CLI is tested. After an update of a CLI, repeat the live check before
raising its version.

If a turn ends right after a rejection, as the Google CLI does, it fails with that reason.

Claude asks about each command that mentions Slack. It hides a here-document from its rules, so it
also asks when an interpreter such as `python3` or `bash`, or `curl`, reads its script from standard
input. Claude's own automatic review skips the commands it asks about and still covers the rest,
`bash -c` and `python3 -c` included.

OpenCode runs tools from small scripts. One that calls a Slack tool without naming it directly is
rejected, and so is any page under `slack.com`. OpenCode also lets a project's own configuration lift
these rules, so it runs without that file (`OPENCODE_DISABLE_PROJECT_CONFIG`). The project's
`AGENTS.md` or `CLAUDE.md` is still read.

A tool counts as Slack when its name or its server's name contains `slack`, when it is a known send
of the policy, or when the server's entry in the CLI's configuration mentions Slack, such as a
`slack.com` address, a `SLACK_` variable or a package name. The runtime reads `~/.claude.json` and
`.mcp.json`, `~/.gemini/config/mcp_config.json` and `.agents/mcp_config.json`,
`~/.config/opencode/`, and `~/.zcode/cli/config.json` (plus enabled plugin `.mcp.json` files).

A shell command is rejected when it has:

- a `slack.com` address, unless it is a reading method of the API, a message link, a file download
  or a documentation page
- `chat.post` or `chat_post`
- a variable that holds a Slack webhook or address, like `$SLACK_WEBHOOK_URL`
- code that uses a Slack library
- the `slack` or `slackcat` program
- a script that another command feeds to an interpreter, like `curl … | bash`, because the runtime
  cannot see what it runs

A single `mh`, `rg`, `grep` or `git commit` may name any of these. Other commands that only mention
one, like a pull request body with a webhook address, are rejected too.

What a rule on commands cannot catch:

- A script or program that posts from inside. The CLI only shows the command that starts it. This
  includes a file that a Claude command writes from a here-document, and a here-document fed to a
  program that is not a common interpreter.
- An address or a method built from pieces, encoded, or read from a file or another variable.
- Another agent CLI started from the shell, which has its own servers and none of these rules.
- A server that reaches Slack without saying so in its name, its tools or its configuration, such as
  an automation service, or one that a plugin of the CLI adds.
- Something that posts later or elsewhere: a commit hook, a CI job, a scheduled task, another machine.
- Slack's own web page in a browser.

The gateway applies the same policy to every connector behind it.

## Chief

- `#folder` picks the project. `@` is never used.
- Only the owner writes in the chat. The daemon refuses a chat command from any session, the Chief's
  included.
- The Chief dispatches by running `mh dispatch`. The runtime adds the new agent's id to `routed` of
  the reply being written.
- Edit and regenerate rewind the conversation to that message and start a new provider session with
  the earlier messages as context.
- A voice note goes to the first enabled provider that accepts audio. The transcript becomes the
  message. If none can, the command is refused before a message exists, so the client keeps the recording,
  and the reason says what to turn on. A voice note for an agent gets the same reason. WebM/Opus, MP4/AAC, WAV and Ogg/Opus were checked with `agy`.
- `rules.skill_path` replaces the bundled `skill/chief/SKILL.md`. If no file is there, the bundled
  one is used.

## Deployed agents

Each one works in `worktrees/<folder>/<agent>` on a new neutral branch `work/<slug>-<id>` (or
`work/<id>` when the sanitized slug is empty). The daemon derives `<slug>` from the first line of
the task, normalizing it to lowercase ASCII and stripping any `mh` or `mango-harness` segments or
substrings. When a task is written in another language, the daemon only ASCII-normalizes that local
worktree branch; agents rename or create a descriptive English branch (such as `fix/...`,
`feat/...`, or `chore/...`) before pushing or opening a pull request. The branch starts
from the remote's default branch, fetched first, or from the current commit when there is no remote.
In a repository without any commit there is nothing to branch from, so the agent works in the project
folder itself, on its current branch, and `Dismiss` leaves the folder as it is. Agents that work there at
the same time share it. The first line of the task is its title. A name is never shared by two
agents in the panel, and neither is an avatar while one is free. Its shape is one of `AGENT_SHAPES`
in `mh-protocol`, the list every client draws. Native subagents of the provider stay internal to the
agent's session and are not shown in the Agents sidebar.

| Command | Effect |
|---|---|
| `OpenGate` | Status `gate`, with the real diff of the given paths. Paths without changes are refused |
| `ApproveGate` | Tells the agent, in its next message, what was approved |
| `RequestChanges` | The note is the agent's next message, word for word, in the same session |
| `RequestChangesAudio` | The same with a voice note, sent as its transcript. The command is answered after the transcript, within 2 minutes. On a failure the gate stays open |
| `AttachPr` | Reads the branch's pull request with `gh pr view`, again every minute while checks run |
| `AttachEvidence` | Copies PNG, JPEG or WebP files |
| `Stop` | Cancels the turn and drops what was waiting. A later note starts it again |
| `Dismiss` | Removes the agent and its worktree. The branch stays, and so does a worktree with uncommitted work |

A decision must carry the id of the open gate. Another id, or none while a gate is open, is refused.
`gate: null` approves a pull request or evidence. A note with `gate: null` is also accepted by an agent that
finished or failed with nothing to review. A decision is saved before it is answered, so it survives a restart. In `mh`, a deployed agent cannot approve, request changes, stop or dismiss.

The Chief's decision counts only when the owner has written in the chat, or edited a message, after the
gate opened. Without a gate, after the agent finished. The daemon does not judge what
the owner wrote.

`answer` is the last message of the agent, whole and in Markdown, also next to evidence. It stays while the agent
works on a new note. Over 20,000 characters it is cut and says so. `mh answer` prints it for the Chief.

`approved` is true once the pull request or the evidence was approved. It is false again after a new note, new
evidence, or a pull request with another number or other files. A gate does not change it when approved.

A note that waits is never given to an agent with an open gate, because its next message would pass for the
decision. The decision on the gate goes first, then the notes in their order, also after a restart.

A gate can close with no decision for the agent: its turn fails, the owner stops it, or the provider refuses the
decision, for example over a quota. The agent still expects one as its next message, so the daemon remembers the
gate until its decision counts as heard: the agent used a tool or wrote something in that turn, or the turn ended
well. The words of a refusal are not a sign of the agent, and neither is work that began before the decision was
sent. Any other message that comes first, whatever its source, starts with one line that says that the gate was
closed and that neither that message nor an earlier one approves it, because a refused decision stays in the
session of the provider. The owner's words follow, word for word. Once the agent has answered, the gate is
forgotten. If that turn fails or is stopped, the next message says it again. A restart that cuts the turn before any
sign gives the agent the decision again.

Inside the crate, `Runtime::tell(agent, id, text)` gives an agent the owner's words the same way. While the
note waits, the same `id` replaces its text. Once the agent has it, or a stop dropped it, the answer is `Settled`
and nothing is sent, also after a restart. It refuses an empty note, an agent that is gone, a subagent, and an
agent with an open gate, because a note never decides a gate.

Diffs start where the branch left its target, so a rebase does not show other people's changes.

`GET /v1/agents/{agent}/evidence/{file}` serves the evidence images.

## Background work

Claude's CLI answers a message while its subagents and background commands still work, and starts a turn
of its own when one of them ends. The task is not over at that answer. The runtime asks
`claude-agent-acp` (`emitRawSDKMessages`) for three of the CLI's own messages: whether the session is
idle, which background work is alive, and the result of each turn. No prompt, hook or variable
changes how the CLI works.

- An agent is `running`, and the Chief is busy, while the CLI works, a subagent or a background command is
  alive, or the turn that follows them has not ended. Only then is the agent `done` and its task reviewed.
- Each turn is a line of the transcript, and in the chat a message of the Chief. The last one is the
  agent's final message.
- A message or a decision that arrives meanwhile goes to the same session, without waiting for that work.
  Changed settings wait for it. If the provider refuses that message, the work ends too.
- `Stop` ends that work with the provider's process.
- A turn that the CLI starts later by itself, while its process is still open, makes the agent run again.
- Whenever that work was cut, by a restart, a stop or a failure, the reopened session is told, so it can
  finish it. Subagents cut by a restart are failed.
- A command that detaches from its shell (`nohup … &`) is not in the CLI's list, so nobody waits for it.

| Without any sign from the provider for | What happens |
|---|---|
| 10 minutes | An agent that answered, with only commands alive, is `done`. The Chief is no longer busy |
| 30 minutes | A turn with nothing in the background ends as `failed` |
| 2 hours | A turn, or a wait for a subagent, ends as `failed` |

A background command gives no sign until it ends, and a development server never does. After those 10 minutes
the provider's process stays, so the server works and the usual idle limit does not count. If the command ends
and the CLI speaks, the agent runs again. After 2 hours more the process closes and the agent stays `done`.
`Dismiss` closes it before, and so does a new message after a change of settings.

Google's CLI answers only when that work has ended. OpenCode answers before and does not report the work, so
its tasks still end with the answer.

## Restart and resume

On `Domain::stop` every provider process ends, with the tools it was running, and the unfinished
turn stays recorded. On start, the Chief and each agent cut in the middle of a turn, or with work in
the background, reopen the same provider session and continue. A message that had not reached the
provider yet is sent then. One that failed or was stopped before it got there goes along with the next
message, as context. If the provider cannot reopen the session, a new session gets the summary and
the recent messages. Agents waiting on a gate keep waiting.

Run the daemon so that only it gets the stop signal (`KillMode=process` in a systemd unit). If the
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
mh projects | status | state
mh provider list | refresh | set ID [--enabled BOOL] [--command CMD] [--model MODEL] [--effort EFFORT]
mh watcher list | save ID "Name" [--source S] [--connector C] [--events LIST] [--channels LIST] [--filter EXPR] [--poll-secs N] [--debounce N] | toggle ID on|off | enable ID | disable ID | remove ID
mh dispatch '#folder' "task" [--provider ID]
mh report [--progress N] ["status"]
mh gate "title" [--summary S] [--fact F]... [--warn W]... [--path FILE]...
mh pr
mh evidence "title" --after FILE [--before FILE] [--summary S] [--note N]...
mh answer NAME
mh approve NAME [--gate ID]
mh changes NAME "note" [--gate ID]
mh stop NAME | dismiss NAME
mh journey publish ID FILE
mh journey comments ID [--all]
mh journey reply ID COMMENT "text"
mh journey resolve ID COMMENT
mh memories '#folder' | wiki '#folder'
```

`mh journey publish` sends a `journey.json` and its captures (`docs/journeys.md`). A refusal of the
daemon is printed as it comes.

It reads the URL and token like any other client (`docs/daemon.md`).

## Identity

Each provider session starts with its own token in `MANGO_HARNESS_TOKEN`, from
`Hub::issue_agent_token`, and with the daemon's address in `MANGO_HARNESS_URL`. The id is `chief`, the
agent's own, or a new `oneshot-…` for a review or a transcription. The same token goes in the header
of its browser tools. The connectors gateway takes no token from a session. The daemon knows who is
calling from the token; `MH_AGENT` only tells `mh` its own id. The state an agent receives leaves out
the login page of a connector (`authorization_url`), so only the owner can finish or cancel a login.

The token is revoked when the session ends: stopped, dismissed, failed, compacted, idle or closed by
its CLI. The next session gets another one.

No provider process receives the owner's token. The runtime never hands it over and takes it out of
the environment it passes on. A process of the same user can still read the owner's token file, so
this names who acts and is not a wall against a hostile process.

The address is the first one the daemon listens on, with loopback instead of `0.0.0.0` or `[::]`.

What an agent gets from the Chief, or from the agent that dispatched it, is kept as `lead` in its
transcript and never as the owner's words.

## Languages

What the owner reads, such as an error in the chat or why a command was refused, is in the app's
language. The texts live in `texts.rs` of each crate. What only an agent reads is in English: `mh`,
the skill, the prompts, and a refusal sent to an agent. The provider's own errors are shown as they
came.

## Data

Under the daemon's data directory:

| Path | Content |
|---|---|
| `sessions/chief/`, `sessions/<agent>/` | `session.json` (provider session, summary, unfinished turn), `transcript.jsonl`, and `agent.json` for agents |
| `worktrees/<folder>/<agent>/` | The agent's worktree |
| `evidence/<agent>/` | Evidence images |
| `providers/google/{sessions,reviews}/` | The settings each Google session starts with. For reviews, also links to the owner's Google CLI folder without its tool servers |
| `providers/zcode/{sessions,reviews}/` | Isolated `XDG_CONFIG_HOME` config (`mode: build` / `plan`) and, for reviews, an isolated `.zcode` home without MCP servers or plugins |
| `learning/<folder>/{memorias,wiki}/<id>.md` | One entry per file |

## Tests

`cargo test -p mh-runtime -p mh-curator -p mh-cli`. The integration tests drive a small fake provider
(`crates/mh-runtime/tests/support/fake_agent.rs`) over the same protocol as the real CLIs, and use no
account or network. It plays each CLI by its program name, refuses to open a session without the
Slack rules of that CLI, and stops if it receives the owner's token. `crates/mh-cli/tests/journey.rs`
goes from the chat to an approval on the phone with a real daemon and the real `mh`.
