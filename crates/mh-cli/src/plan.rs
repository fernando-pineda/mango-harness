use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use mh_protocol::agents::{
    AGENT_SHAPES, Agent, AgentAvatar, BotInput, BotListItem, Command, EvidenceRequest, FOLD_SHAPES,
    GateFact, GateRequest, Inspector, MemorySource, RunStatus, SchedulePreset, ScheduledTaskInput,
    ShotFile, Status, TaskSchedule, TaskTarget, find_project,
};
use mh_protocol::connectors::{
    self, Credentials, Secret, Server, Transport, Watcher, WatcherConfig, WatcherRouting,
    WatcherSource, WatcherStatus,
};
use mh_protocol::journeys;
use mh_protocol::learning::{self, Category, Store};
use mh_protocol::providers;
use mh_protocol::settings::{self, Project, ProviderConfig};
use mh_protocol::{Command as AnyCommand, WorkspaceState};

use crate::args::{
    AddConnectorArgs, BotMemoryVerb, BotVerb, BotWikiVerb, ConnectConnectorArgs, ConnectorVerb,
    CredentialArgs, EvidenceArgs, GateArgs, GroupVerb, JourneyVerb, MediaVerb, ProjectVerb,
    ProviderRegistryVerb, ProviderVerb, SaveBotArgs, SaveTaskArgs, SaveWatcherArgs,
    SetProviderArgs, TaskVerb, Verb, WatcherVerb,
};
use crate::journey::comments;

#[derive(Debug, PartialEq)]
pub enum Plan {
    Print(String),
    FetchChatHistory {
        before: Option<String>,
        limit: Option<usize>,
        all: bool,
    },
    FetchAgentHistory {
        agent_id: String,
        name: String,
        before: Option<String>,
        limit: Option<usize>,
        all: bool,
    },
    FetchGroupHistory {
        group_id: String,
        name: String,
        before: Option<String>,
        limit: Option<usize>,
        all: bool,
    },
    FetchAgentDiff {
        agent_id: String,
        name: String,
    },
    FetchAgentActivity {
        agent_id: String,
        name: String,
    },
    Publish {
        id: String,
        file: PathBuf,
    },
    Send {
        command: AnyCommand,
        done: String,
    },
    SendWithAttachments {
        command: AnyCommand,
        files: Vec<PathBuf>,
        done: String,
    },
    AddConnector {
        command: AnyCommand,
        name: String,
        exposed: bool,
    },
    Dispatch {
        command: AnyCommand,
        task: String,
    },
}

fn send(command: Command, done: impl Into<String>) -> Plan {
    Plan::Send {
        command: AnyCommand::Agents(command),
        done: done.into(),
    }
}

fn format_chat_line(
    who: &str,
    text: &str,
    attachments: &[mh_protocol::chat::Attachment],
) -> String {
    if attachments.is_empty() {
        return format!("{who}: {text}");
    }
    let names = attachments
        .iter()
        .map(|a| a.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    if text.trim().is_empty() {
        format!("{who}: [attachments: {names}]")
    } else {
        format!("{who}: {text} [attachments: {names}]")
    }
}

pub fn plan(
    verb: Verb,
    state: &WorkspaceState,
    me: Option<&str>,
    now: i64,
) -> anyhow::Result<Plan> {
    plan_with_io(
        verb,
        state,
        me,
        now,
        |name| std::env::var(name).ok(),
        read_stdin_secret,
    )
}

fn plan_with_io(
    verb: Verb,
    state: &WorkspaceState,
    me: Option<&str>,
    now: i64,
    get_env: impl Fn(&str) -> Option<String>,
    read_stdin: impl FnOnce() -> anyhow::Result<String>,
) -> anyhow::Result<Plan> {
    let own = || {
        me.filter(|me| *me != "chief")
            .map(str::to_owned)
            .context("this command only works inside a deployed agent")
    };
    Ok(match verb {
        Verb::Session(_)
        | Verb::Daemon(_)
        | Verb::Media(MediaVerb::Inspect { .. })
        | Verb::Push(_) => {
            bail!("handled directly before opening the websocket link")
        }
        Verb::Media(MediaVerb::List { chat }) => {
            Plan::Print(list_chat_media(state, chat.as_deref()))
        }
        Verb::Projects => Plan::Print(projects(state)),
        Verb::Status { all, finished } => Plan::Print(status(state, now, all, finished)),
        Verb::Subagents { agent, chief } => {
            Plan::Print(subagents_list(state, agent.as_deref(), chief, now)?)
        }
        Verb::Chat { limit, before, all } => {
            if limit.is_some() || before.is_some() || all || state.chat.has_more_messages {
                Plan::FetchChatHistory { before, limit, all }
            } else {
                let page = mh_protocol::history::HistoryPage {
                    messages: state.chat.messages.clone(),
                    has_more: false,
                    total: state.chat.effective_total_messages() as u32,
                };
                Plan::Print(format_chat_history(&page))
            }
        }
        Verb::Messages {
            agent,
            limit,
            before,
            all,
        } => {
            let found = named(state, &agent)?;
            if limit.is_some() || before.is_some() || all || found.has_more_messages {
                Plan::FetchAgentHistory {
                    agent_id: found.id.clone(),
                    name: found.name.clone(),
                    before,
                    limit,
                    all,
                }
            } else {
                let page = mh_protocol::history::HistoryPage {
                    messages: found.messages.clone(),
                    has_more: false,
                    total: found.effective_total_messages() as u32,
                };
                Plan::Print(format_agent_history(&found.name, &page))
            }
        }
        Verb::Diff { agent } => {
            let found = named(state, &agent)?;
            Plan::FetchAgentDiff {
                agent_id: found.id.clone(),
                name: found.name.clone(),
            }
        }
        Verb::Activity { agent } => {
            let found = named(state, &agent)?;
            if found.is_bot() {
                Plan::Print(format!(
                    "{} is a bot; tool calls and thinking traces are only recorded for deployed agents.",
                    found.name
                ))
            } else {
                Plan::FetchAgentActivity {
                    agent_id: found.id.clone(),
                    name: found.name.clone(),
                }
            }
        }
        Verb::Journey(verb) => journey(verb, state)?,
        Verb::Learning { state: raw } => global_learning_plan(state, raw)?,
        Verb::Memories {
            first,
            folder,
            text,
            category,
        } => learning_plan(state, Store::Memorias, first, folder, text, &category)?,
        Verb::Wiki {
            first,
            folder,
            text,
            category,
        } => learning_plan(state, Store::Wiki, first, folder, text, &category)?,
        Verb::Dispatch {
            folder,
            task,
            provider,
            model,
            effort,
            name,
            avatar,
        } => {
            let task = resolve_dispatch_task(task, read_stdin)?;
            let name = match name {
                Some(raw) => {
                    let trimmed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                    if trimmed.is_empty() {
                        bail!("--name cannot be empty");
                    }
                    Some(trimmed)
                }
                None => None,
            };
            let avatar = match avatar {
                Some(raw) => Some(Box::new(parse_dispatch_avatar(&raw)?)),
                None => None,
            };
            Plan::Dispatch {
                task: task.clone(),
                command: AnyCommand::Agents(Command::Dispatch {
                    project: project(state, &folder)?.id.clone(),
                    task,
                    provider,
                    model,
                    effort,
                    agent_profile: None,
                    name,
                    avatar,
                    parent: me.map(str::to_owned),
                }),
            }
        }
        Verb::Send {
            agent,
            text,
            reply_to,
        } => {
            let found = named(state, &agent)?;
            let reply_to = reply_to
                .map(|id| id.trim().to_owned())
                .filter(|id| !id.is_empty());
            let done = format!("Message sent to {}.", found.name);
            send(
                Command::SendMessage {
                    agent: found.id.clone(),
                    text,
                    attachments: Vec::new(),
                    reply_to,
                },
                done,
            )
        }
        Verb::Bot(verb) => bot_plan(verb, state, me, now)?,
        Verb::Task(verb) => task_plan(verb, state)?,
        Verb::Group(verb) => group_plan(verb, state)?,
        Verb::Project(verb) => project_plan(verb, state)?,
        Verb::Connector(verb) => connector_plan(verb, state, get_env, read_stdin)?,
        Verb::Watcher(verb) => watcher_plan(verb, state, get_env, read_stdin)?,
        Verb::Provider(verb) => provider_plan(verb, state)?,
        Verb::State => Plan::Print(full_state(state, now)),
        Verb::Report { text, progress } => {
            if text.is_none() && progress.is_none() {
                bail!("add the text or --progress");
            }
            let command = Command::Report {
                agent: own()?,
                progress,
                output: text,
            };
            send(command, "Progress published.")
        }
        Verb::Gate(gate) => send(
            open_gate(own()?, gate),
            "Gate open. End your turn; the owner's decision arrives as your next message.",
        ),
        Verb::Pr => send(
            Command::AttachPr { agent: own()? },
            "Pull request published.",
        ),
        Verb::Evidence(evidence) => send(attach(own()?, evidence)?, "Evidence published."),
        Verb::Approve { agent, gate } => {
            let agent = decided(state, &agent, gate.as_deref())?;
            let done = format!("Approved. {} continues.", agent.name);
            send(
                Command::ApproveGate {
                    agent: agent.id.clone(),
                    gate,
                },
                done,
            )
        }
        Verb::Changes { agent, note, gate } => {
            let agent = decided(state, &agent, gate.as_deref())?;
            let done = format!("Note sent to {}.", agent.name);
            send(
                Command::RequestChanges {
                    agent: agent.id.clone(),
                    gate,
                    note,
                },
                done,
            )
        }
        Verb::Answer { agent } => Plan::Print(answer(named(state, &agent)?)),
        Verb::Stop { agent } => send(Command::Stop { agent }, "Agent stopped."),
        Verb::Resume { agent, text } => {
            let found = named(state, &agent)?;
            let done = match text.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                Some(_) => format!("Resumed {} with your message.", found.name),
                None => format!("Recovered {} back into the active list.", found.name),
            };
            send(
                Command::Resume {
                    agent: found.id.clone(),
                    text,
                },
                done,
            )
        }
        Verb::Dismiss { agent } => send(Command::Dismiss { agent }, "Agent off the panel."),
    })
}

fn group_plan(verb: GroupVerb, state: &WorkspaceState) -> anyhow::Result<Plan> {
    match verb {
        GroupVerb::List => {
            let groups: Vec<_> = state.agents.bot_groups().collect();
            if groups.is_empty() {
                return Ok(Plan::Print("No groups yet.".into()));
            }
            let out = groups
                .iter()
                .map(|g| {
                    let project = g
                        .project
                        .as_deref()
                        .map(|p| format!("  project: #{p}"))
                        .unwrap_or_default();
                    let working = state.agents.group_working_bots(g);
                    let activity_str = if working.is_empty() {
                        "idle".to_owned()
                    } else {
                        let names: Vec<String> = working
                            .iter()
                            .map(|bot| {
                                if g.matches_chief(bot) {
                                    format!("{} (supervisor)", bot.name)
                                } else {
                                    bot.name.clone()
                                }
                            })
                            .collect();
                        format!("working: {}", names.join(", "))
                    };
                    format!(
                        "{}  {}  [{}]  chief: {}{project}  {}  {} messages",
                        g.id,
                        g.name,
                        g.members.join(", "),
                        g.chief.as_deref().unwrap_or("none"),
                        activity_str,
                        g.messages.len()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            Ok(Plan::Print(out))
        }
        GroupVerb::Save {
            name,
            id,
            chief,
            members,
            rules,
            project: wanted_project,
            bot_group: _,
            notifications,
        } => {
            let resolved: Vec<String> = members.into_iter().map(|m| member_id(state, &m)).collect();
            let existing = id
                .as_ref()
                .and_then(|id| state.agents.bot_groups().find(|group| &group.id == id));
            let chief = match chief {
                Some(chief) if !chief.trim().is_empty() => Some(member_id(state, &chief)),
                Some(_) => None,
                None => existing
                    .and_then(|group| group.chief.clone())
                    .filter(|c| resolved.iter().any(|m| m.eq_ignore_ascii_case(c))),
            };
            if let Some(chief) = &chief
                && !resolved.iter().any(|m| m.eq_ignore_ascii_case(chief))
            {
                bail!("the Group Chief has to be one of the members");
            }
            let project_id = match wanted_project {
                Some(raw) => Some(project(state, &raw)?.id.clone()),
                None => None,
            };
            Ok(send(
                Command::UpsertGroup {
                    id,
                    name: name.clone(),
                    members: resolved,
                    chief,
                    rules,
                    project: project_id,
                    is_bot_group: true,
                    notifications,
                },
                format!("Group {name} saved."),
            ))
        }
        GroupVerb::Remove { id } => Ok(send(Command::RemoveGroup { id }, "Group removed.")),
        GroupVerb::Pin { group } => {
            let found = state
                .agents
                .bot_groups()
                .find(|g| g.id == group || g.name.eq_ignore_ascii_case(&group))
                .with_context(|| format!("there is no bot group {group}"))?;
            Ok(send(
                Command::SetGroupPinned {
                    id: found.id.clone(),
                    pinned: true,
                },
                format!("Group {} pinned.", found.name),
            ))
        }
        GroupVerb::Unpin { group } => {
            let found = state
                .agents
                .bot_groups()
                .find(|g| g.id == group || g.name.eq_ignore_ascii_case(&group))
                .with_context(|| format!("there is no bot group {group}"))?;
            Ok(send(
                Command::SetGroupPinned {
                    id: found.id.clone(),
                    pinned: false,
                },
                format!("Group {} unpinned.", found.name),
            ))
        }
        GroupVerb::AddBot {
            group,
            bot,
            position,
        } => {
            let found_group = state
                .agents
                .bot_groups()
                .find(|g| g.id == group || g.name.eq_ignore_ascii_case(&group))
                .with_context(|| format!("there is no bot group {group}"))?;
            let found_bot = find_bot_cli(state, &bot)?;
            Ok(send(
                Command::AssignBotToGroup {
                    bot: found_bot.id.clone(),
                    group: found_group.id.clone(),
                    position,
                },
                format!(
                    "Bot {} added to group {}.",
                    found_bot.name, found_group.name
                ),
            ))
        }
        GroupVerb::RemoveBot { group, bot, force } => {
            let found_group = state
                .agents
                .bot_groups()
                .find(|g| g.id == group || g.name.eq_ignore_ascii_case(&group))
                .with_context(|| format!("there is no bot group {group}"))?;
            let found_bot = find_bot_cli(state, &bot)?;
            let roles = state.agents.bot_group_roles(&found_group.id, &found_bot.id);
            if roles.has_any() && !force {
                let mut reasons = Vec::new();
                if roles.is_supervisor {
                    reasons.push("is Supervisor of this group".to_owned());
                }
                if !roles.assigned_tasks.is_empty() {
                    reasons.push(format!(
                        "is assigned to scheduled task(s): {}",
                        roles.assigned_tasks.join(", ")
                    ));
                }
                if !roles.last_member_tasks.is_empty() {
                    reasons.push(format!(
                        "is the last member with active group task(s): {}",
                        roles.last_member_tasks.join(", ")
                    ));
                }
                bail!(
                    "{} {} in {}. Re-run with --force to confirm removing it.",
                    found_bot.name,
                    reasons.join(" and "),
                    found_group.name
                );
            }
            Ok(send(
                Command::RemoveBotFromGroup {
                    bot: found_bot.id.clone(),
                    group: found_group.id.clone(),
                },
                format!(
                    "Bot {} removed from group {}.",
                    found_bot.name, found_group.name
                ),
            ))
        }
        GroupVerb::ReorderMembers { group, members } => {
            let found_group = state
                .agents
                .bot_groups()
                .find(|g| g.id == group || g.name.eq_ignore_ascii_case(&group))
                .with_context(|| format!("there is no bot group {group}"))?;
            let mut resolved = Vec::with_capacity(members.len());
            for raw in members {
                let bot = find_bot_cli(state, &raw)?;
                if !found_group.matches_member(bot) {
                    bail!("bot {} is not a member of {}", bot.name, found_group.name);
                }
                if !resolved.iter().any(|id| id == &bot.id) {
                    resolved.push(bot.id.clone());
                }
            }
            Ok(send(
                Command::ReorderGroupMembers {
                    group: found_group.id.clone(),
                    members: resolved,
                },
                format!("Members reordered for group {}.", found_group.name),
            ))
        }
        GroupVerb::Notifications { group, state: raw } => {
            let found = state
                .agents
                .bot_groups()
                .find(|g| g.id == group || g.name.eq_ignore_ascii_case(&group))
                .with_context(|| format!("there is no bot group {group}"))?;
            let on = parse_toggle_state(&raw)?;
            Ok(send(
                Command::UpsertGroup {
                    id: Some(found.id.clone()),
                    name: found.name.clone(),
                    members: found.members.clone(),
                    chief: found.chief.clone(),
                    rules: (!found.rules.is_empty()).then(|| found.rules.clone()),
                    project: found.project.clone(),
                    is_bot_group: true,
                    notifications: Some(on),
                },
                format!(
                    "Notifications for group {} {}.",
                    found.name,
                    if on { "enabled" } else { "muted" }
                ),
            ))
        }
        GroupVerb::Status { group } => {
            let found = state
                .agents
                .bot_groups()
                .find(|g| g.id == group || g.name.eq_ignore_ascii_case(&group))
                .with_context(|| format!("there is no bot group {group}"))?;
            let members = state.agents.group_member_bots(found);
            let working = state.agents.group_working_bots(found);
            let mut lines = vec![format!(
                "{} ({})  status: {}",
                found.name,
                found.id,
                if working.is_empty() {
                    "idle".to_owned()
                } else {
                    format!("working ({} active)", working.len())
                }
            )];
            for bot in members {
                let role_tag = if found.matches_chief(bot) {
                    " [supervisor]"
                } else {
                    ""
                };
                let state_str = if bot.is_bot_paused() {
                    "paused"
                } else if matches!(bot.status, Status::Planning | Status::Running) {
                    "working"
                } else {
                    "idle"
                };
                let act = bot
                    .activity
                    .as_ref()
                    .map(|a| format!("  activity: {}", format_activity_cli(a)))
                    .unwrap_or_default();
                let active_subs = state
                    .agents
                    .subagents(&bot.id)
                    .filter(|s| matches!(s.status, Status::Planning | Status::Running))
                    .count();
                let subs = if active_subs > 0 {
                    format!("  subagents: {active_subs} active")
                } else {
                    String::new()
                };
                lines.push(format!(
                    "  {} ({}){}  {}{}{}",
                    bot.name, bot.id, role_tag, state_str, act, subs
                ));
            }
            Ok(Plan::Print(lines.join("\n")))
        }
        GroupVerb::Send {
            group,
            text,
            attachments,
            reply_to,
        } => {
            if text.trim().is_empty() && attachments.is_empty() {
                bail!("message text or at least one --attach file is required");
            }
            let reply_to = reply_to
                .map(|id| id.trim().to_owned())
                .filter(|id| !id.is_empty());
            let found = state
                .agents
                .bot_groups()
                .find(|g| g.id == group || g.name.eq_ignore_ascii_case(&group))
                .with_context(|| format!("there is no bot group {group}"))?;
            let command = Command::SendGroupMessage {
                group: found.id.clone(),
                text,
                attachments: Vec::new(),
                reply_to,
            };
            let done = format!("Message sent to group {}.", found.name);
            if attachments.is_empty() {
                Ok(send(command, done))
            } else {
                Ok(Plan::SendWithAttachments {
                    command: AnyCommand::Agents(command),
                    files: attachments,
                    done,
                })
            }
        }
        GroupVerb::Messages {
            group,
            limit,
            before,
            all,
        } => {
            let found = state
                .agents
                .bot_groups()
                .find(|g| g.id == group || g.name.eq_ignore_ascii_case(&group))
                .with_context(|| format!("there is no bot group {group}"))?;
            if limit.is_some() || before.is_some() || all || found.has_more_messages {
                return Ok(Plan::FetchGroupHistory {
                    group_id: found.id.clone(),
                    name: found.name.clone(),
                    before,
                    limit,
                    all,
                });
            }
            let page = mh_protocol::history::HistoryPage {
                messages: found.messages.clone(),
                has_more: false,
                total: found.effective_total_messages() as u32,
            };
            Ok(Plan::Print(format_group_history(&found.name, &page)))
        }
    }
}

fn global_learning_plan(state: &WorkspaceState, raw: Option<String>) -> anyhow::Result<Plan> {
    let sl = &state.settings.chief.self_learning;
    let Some(raw) = raw else {
        let provider = if sl.provider.is_empty() {
            "(default)"
        } else {
            &sl.provider
        };
        let model = if sl.model.is_empty() {
            "(default)"
        } else {
            &sl.model
        };
        return Ok(Plan::Print(format!(
            "self_learning={} (global), provider={provider}, model={model}",
            sl.enabled
        )));
    };
    let enabled = parse_toggle_state(&raw)?;
    let mut chief = state.settings.chief.clone();
    chief.self_learning.enabled = enabled;
    Ok(Plan::Send {
        command: AnyCommand::Settings(mh_protocol::settings::Command::SetChief(chief)),
        done: format!(
            "Global self-learning {}.",
            if enabled { "enabled" } else { "disabled" }
        ),
    })
}

fn learning_plan(
    state: &WorkspaceState,
    store: Store,
    first: String,
    folder: Option<String>,
    text: Option<String>,
    category: &str,
) -> anyhow::Result<Plan> {
    if first.eq_ignore_ascii_case("add") {
        let folder = folder.context("missing project folder (for example '#shield')")?;
        let text = text.context("missing entry text")?;
        let text = text.trim().to_owned();
        if text.is_empty() {
            bail!("entry text cannot be empty");
        }
        let category = parse_category(category)?;
        let folder = project(state, &folder)?.id.clone();
        let label = match store {
            Store::Memorias => "Memory saved.",
            Store::Wiki => "Wiki entry saved.",
        };
        return Ok(Plan::Send {
            command: AnyCommand::Learning(learning::Command::Add {
                store,
                folder,
                category,
                text,
            }),
            done: label.to_owned(),
        });
    }
    if folder.is_some() || text.is_some() {
        bail!("use `add '#folder' \"text\"` to add an entry, or pass only `'#folder'` to read");
    }
    Ok(Plan::Print(entries(state, &first, store)?))
}

fn parse_category(raw: &str) -> anyhow::Result<Category> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "decision" => Ok(Category::Decision),
        "avoided_mistake" | "avoided-mistake" => Ok(Category::AvoidedMistake),
        "lesson" => Ok(Category::Lesson),
        other => bail!("unknown category {other:?}; use decision, avoided_mistake or lesson"),
    }
}

fn find_bot_cli<'a>(state: &'a WorkspaceState, wanted: &str) -> anyhow::Result<&'a Agent> {
    state
        .agents
        .bots()
        .find(|b| b.id == wanted)
        .or_else(|| {
            state
                .agents
                .bots()
                .find(|b| b.name.eq_ignore_ascii_case(wanted))
        })
        .with_context(|| format!("there is no bot {wanted}; see mh bot list"))
}

fn find_task_cli<'a>(
    state: &'a WorkspaceState,
    wanted: &str,
) -> anyhow::Result<&'a mh_protocol::agents::ScheduledTask> {
    state
        .agents
        .scheduled_tasks
        .iter()
        .find(|t| t.id == wanted)
        .or_else(|| {
            state
                .agents
                .scheduled_tasks
                .iter()
                .find(|t| t.name.eq_ignore_ascii_case(wanted))
        })
        .with_context(|| format!("there is no recurring task {wanted}; see mh task list"))
}

fn parse_preset(raw: &str) -> anyhow::Result<SchedulePreset> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "daily" => Ok(SchedulePreset::Daily),
        "weekdays" => Ok(SchedulePreset::Weekdays),
        "weekly" => Ok(SchedulePreset::Weekly),
        "monthly" => Ok(SchedulePreset::Monthly),
        "custom" => Ok(SchedulePreset::Custom),
        other => bail!(
            "unknown schedule preset {other:?}; use daily, weekdays, weekly, monthly or custom"
        ),
    }
}

fn parse_days(raw: Option<&str>, preset: SchedulePreset) -> anyhow::Result<Vec<u8>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(list) => {
            let mut out = Vec::new();
            for part in list.split(',') {
                let d: u8 = part.trim().parse().with_context(|| {
                    if preset == SchedulePreset::Monthly {
                        format!("invalid day of month {part:?}; use 1..=31")
                    } else {
                        format!("invalid weekday index {part:?}; use 0..=6")
                    }
                })?;
                if preset == SchedulePreset::Monthly {
                    if !(1..=31).contains(&d) {
                        bail!("day of month must be 1..=31");
                    }
                } else if d > 6 {
                    bail!("weekday index must be 0..=6 (0=Mon..6=Sun)");
                }
                if !out.contains(&d) {
                    out.push(d);
                }
            }
            out.sort_unstable();
            Ok(out)
        }
        None => Ok(match preset {
            SchedulePreset::Daily => vec![0, 1, 2, 3, 4, 5, 6],
            SchedulePreset::Weekdays => vec![0, 1, 2, 3, 4],
            SchedulePreset::Weekly => vec![0],
            SchedulePreset::Monthly => vec![1],
            SchedulePreset::Custom => vec![0, 1, 2, 3, 4],
        }),
    }
}

fn format_cli_schedule(schedule: &TaskSchedule) -> String {
    if let Some(interval) = schedule.interval_hours.filter(|&h| h > 0) {
        return format!("every {interval}h");
    }
    let join_days = |days: &[u8]| days.iter().map(u8::to_string).collect::<Vec<_>>().join(",");
    match schedule.preset {
        SchedulePreset::Daily => "daily".into(),
        SchedulePreset::Weekdays => "weekdays".into(),
        SchedulePreset::Weekly => {
            if schedule.days.is_empty() {
                "weekly".into()
            } else {
                format!("weekly({})", join_days(&schedule.days))
            }
        }
        SchedulePreset::Monthly => {
            let days = schedule.normalized_monthly_days();
            if days.is_empty() {
                "monthly".into()
            } else {
                format!("monthly({})", join_days(&days))
            }
        }
        SchedulePreset::Custom => {
            if schedule.days.is_empty() {
                "custom".into()
            } else {
                format!("custom({})", join_days(&schedule.days))
            }
        }
    }
}

fn bot_plan(
    verb: BotVerb,
    state: &WorkspaceState,
    me: Option<&str>,
    now: i64,
) -> anyhow::Result<Plan> {
    match verb {
        BotVerb::List => {
            let has_any =
                state.agents.bots().next().is_some() || state.agents.bot_groups().next().is_some();
            if !has_any {
                return Ok(Plan::Print(
                    "No bots yet. Create one with `mh bot save`.".into(),
                ));
            }
            let format_bot_line = |b: &Agent, indent: &str| {
                let cfg = b.bot.as_ref();
                let role = cfg.map(|c| c.role.as_str()).unwrap_or("");
                let state_str = if b.is_bot_paused() {
                    "paused"
                } else if matches!(b.status, Status::Planning | Status::Running) {
                    "working"
                } else {
                    "idle"
                };
                let pin_tag = if indent.is_empty() && b.is_bot_pinned() {
                    " [pinned]"
                } else {
                    ""
                };
                let learning_tag = if state.learning.is_bot_learning(&b.id, &state.agents.agents) {
                    " [learning]"
                } else {
                    ""
                };
                let next_str = state
                    .agents
                    .next_task_for_bot(&b.id)
                    .map(|t| {
                        format!(
                            "  next: {} ({}:{:02} {})",
                            t.name, t.schedule.hour, t.schedule.minute, t.schedule.timezone
                        )
                    })
                    .unwrap_or_default();
                let tasks = state.agents.tasks_for_bot(&b.id).count();
                let mems = cfg.map_or(0, |c| c.memories.len());
                format!(
                    "{indent}{}  {}{}{}  #{}  {}  {}  [{}]  {} tasks  {} memories{}",
                    b.id,
                    b.name,
                    pin_tag,
                    learning_tag,
                    b.folder,
                    b.provider,
                    b.model.as_deref().unwrap_or("-"),
                    if role.is_empty() {
                        state_str.to_owned()
                    } else {
                        format!("{role} · {state_str}")
                    },
                    tasks,
                    mems,
                    next_str
                )
            };
            let mut lines = Vec::new();
            for pinned in [true, false] {
                for item in state.agents.ordered_bot_items(pinned) {
                    match item {
                        BotListItem::Group { id } => {
                            if let Some(group) = state.agents.bot_groups().find(|g| g.id == id) {
                                let pin_tag = if group.pinned { " [pinned]" } else { "" };
                                let working = state.agents.group_working_bots(group);
                                let work_tag = if working.is_empty() {
                                    String::new()
                                } else {
                                    let who: Vec<String> = working
                                        .iter()
                                        .map(|b| {
                                            if group.matches_chief(b) {
                                                format!("{} (supervisor)", b.name)
                                            } else {
                                                b.name.clone()
                                            }
                                        })
                                        .collect();
                                    format!("  [working: {}]", who.join(", "))
                                };
                                let members = state.agents.ordered_group_member_bots(group);
                                lines.push(format!(
                                    "group:{}  {}{}  ({} bots){}",
                                    group.id,
                                    group.name,
                                    pin_tag,
                                    members.len(),
                                    work_tag
                                ));
                                for bot in members {
                                    lines.push(format_bot_line(bot, "  "));
                                }
                            }
                        }
                        BotListItem::Bot { id } => {
                            if let Some(bot) = state.agents.bots().find(|b| b.id == id) {
                                lines.push(format_bot_line(bot, ""));
                            }
                        }
                    }
                }
            }
            Ok(Plan::Print(lines.join("\n")))
        }
        BotVerb::Save(args) => {
            let SaveBotArgs {
                name,
                id,
                role,
                project: folder_raw,
                provider,
                model,
                effort,
                shape,
                color,
                expression,
                soul,
                instructions,
                rules,
                notifications,
                paused,
                pinned,
                self_learning,
                override_local_setup,
            } = *args;
            if self_learning.is_some() {
                bail!(
                    "Self-learning is global-only and applies to all bots. Remove `--self-learning` and use `mh learning on|off` or Settings > Main agent instead."
                );
            }
            let folder = find_project(&state.settings.projects, &folder_raw)
                .map(|p| p.id.clone())
                .unwrap_or_else(|| folder_raw.trim().trim_start_matches('#').to_owned());
            let prev = id
                .as_deref()
                .and_then(|wanted| state.agents.bots().find(|b| b.id == wanted));
            let prev_cfg = prev.and_then(|b| b.bot.as_ref());
            Ok(send(
                Command::UpsertBot(Box::new(BotInput {
                    id,
                    name: name.clone(),
                    role: role
                        .or_else(|| prev_cfg.map(|c| c.role.clone()))
                        .unwrap_or_default(),
                    folder,
                    provider,
                    model: model.or_else(|| prev.and_then(|b| b.model.clone())),
                    effort: effort.or_else(|| prev.and_then(|b| b.effort.clone())),
                    shape: shape
                        .or_else(|| prev.map(|b| b.avatar.shape.clone()))
                        .unwrap_or_else(|| "flower".to_owned()),
                    color: color
                        .or_else(|| prev.map(|b| b.avatar.color.clone()))
                        .unwrap_or_else(|| "#b494f0".to_owned()),
                    expression: expression
                        .or_else(|| prev_cfg.map(|c| c.expression.clone()))
                        .unwrap_or_else(|| "neutral".to_owned()),
                    soul: soul
                        .or_else(|| prev_cfg.map(|c| c.soul.clone()))
                        .unwrap_or_default(),
                    instructions: instructions
                        .or_else(|| prev_cfg.map(|c| c.instructions.clone()))
                        .unwrap_or_default(),
                    rules,
                    notifications: notifications
                        .or_else(|| prev_cfg.map(|c| c.notifications))
                        .unwrap_or(true),
                    paused,
                    pinned,
                    self_learning,
                    override_local_setup,
                })),
                format!("Bot {name} saved."),
            ))
        }
        BotVerb::Pause { bot } => {
            let found = find_bot_cli(state, &bot)?;
            Ok(send(
                Command::SetBotPaused {
                    id: found.id.clone(),
                    paused: true,
                },
                format!("Bot {} paused.", found.name),
            ))
        }
        BotVerb::Resume { bot } => {
            let found = find_bot_cli(state, &bot)?;
            Ok(send(
                Command::SetBotPaused {
                    id: found.id.clone(),
                    paused: false,
                },
                format!("Bot {} resumed.", found.name),
            ))
        }
        BotVerb::Pin { bot } => {
            let found = find_bot_cli(state, &bot)?;
            Ok(send(
                Command::SetBotPinned {
                    id: found.id.clone(),
                    pinned: true,
                },
                format!("Bot {} pinned.", found.name),
            ))
        }
        BotVerb::Unpin { bot } => {
            let found = find_bot_cli(state, &bot)?;
            Ok(send(
                Command::SetBotPinned {
                    id: found.id.clone(),
                    pinned: false,
                },
                format!("Bot {} unpinned.", found.name),
            ))
        }
        BotVerb::Reorder { pinned, items } => {
            let mut resolved: Vec<BotListItem> = Vec::with_capacity(items.len());
            for raw in items {
                let item = if let Some(rest) = raw.strip_prefix("group:") {
                    let g = state
                        .agents
                        .bot_groups()
                        .find(|g| g.id == rest || g.name.eq_ignore_ascii_case(rest))
                        .with_context(|| format!("there is no bot group {rest}"))?;
                    if g.pinned != pinned {
                        bail!(
                            "group {} is not in the {} section; pin or unpin it first",
                            g.name,
                            if pinned { "pinned" } else { "unpinned" }
                        );
                    }
                    BotListItem::Group { id: g.id.clone() }
                } else if let Some(rest) = raw.strip_prefix("bot:") {
                    let b = find_bot_cli(state, rest)?;
                    if state.agents.bot_belongs_to_any_group(b) {
                        bail!(
                            "bot {} belongs to a group; reorder it inside its group with `mh group reorder-members`",
                            b.name
                        );
                    }
                    if b.is_bot_pinned() != pinned {
                        bail!(
                            "bot {} is not in the {} section; pin or unpin it first",
                            b.name,
                            if pinned { "pinned" } else { "unpinned" }
                        );
                    }
                    BotListItem::Bot { id: b.id.clone() }
                } else if let Some(g) = state
                    .agents
                    .bot_groups()
                    .find(|g| g.id == raw || g.name.eq_ignore_ascii_case(&raw))
                {
                    if g.pinned != pinned {
                        bail!(
                            "group {} is not in the {} section; pin or unpin it first",
                            g.name,
                            if pinned { "pinned" } else { "unpinned" }
                        );
                    }
                    BotListItem::Group { id: g.id.clone() }
                } else {
                    let b = find_bot_cli(state, &raw)?;
                    if state.agents.bot_belongs_to_any_group(b) {
                        bail!(
                            "bot {} belongs to a group; reorder it inside its group with `mh group reorder-members`",
                            b.name
                        );
                    }
                    if b.is_bot_pinned() != pinned {
                        bail!(
                            "bot {} is not in the {} section; pin or unpin it first",
                            b.name,
                            if pinned { "pinned" } else { "unpinned" }
                        );
                    }
                    BotListItem::Bot { id: b.id.clone() }
                };
                if !resolved.contains(&item) {
                    resolved.push(item);
                }
            }
            Ok(send(
                Command::ReorderBots {
                    pinned,
                    items: resolved,
                },
                format!(
                    "{} bots order updated.",
                    if pinned { "Pinned" } else { "Unpinned" }
                ),
            ))
        }
        BotVerb::Notifications { bot, state: raw } => {
            let found = find_bot_cli(state, &bot)?;
            let on = parse_toggle_state(&raw)?;
            Ok(send(
                Command::SetBotNotifications {
                    id: found.id.clone(),
                    notifications: on,
                },
                format!(
                    "Notifications for {} {}.",
                    found.name,
                    if on { "enabled" } else { "muted" }
                ),
            ))
        }
        BotVerb::Provider {
            bot,
            provider,
            model,
            effort,
        } => {
            let found = find_bot_cli(state, &bot)?;
            Ok(send(
                Command::SetBotProvider {
                    id: found.id.clone(),
                    provider,
                    model,
                    effort,
                },
                format!("Provider updated for {}.", found.name),
            ))
        }
        BotVerb::Send {
            bot,
            text,
            attachments,
            reply_to,
        } => {
            if text.trim().is_empty() && attachments.is_empty() {
                bail!("message text or at least one --attach file is required");
            }
            let reply_to = reply_to
                .map(|id| id.trim().to_owned())
                .filter(|id| !id.is_empty());
            let found = find_bot_cli(state, &bot)?;
            let command = Command::SendMessage {
                agent: found.id.clone(),
                text,
                attachments: Vec::new(),
                reply_to,
            };
            let done = format!("Message sent to {}.", found.name);
            if attachments.is_empty() {
                Ok(send(command, done))
            } else {
                Ok(Plan::SendWithAttachments {
                    command: AnyCommand::Agents(command),
                    files: attachments,
                    done,
                })
            }
        }
        BotVerb::Agents { bot, all } => {
            let found = find_bot_cli(state, &bot)?;
            let mut children: Vec<&Agent> = state
                .agents
                .subagents(&found.id)
                .filter(|a| !a.is_bot() && (all || a.is_active_in_panel()))
                .collect();
            if children.is_empty() {
                return Ok(Plan::Print(format!(
                    "Bot {} has no {}deployed agents.",
                    found.name,
                    if all { "" } else { "active " }
                )));
            }
            children.sort_by(|a, b| {
                b.started_at
                    .cmp(&a.started_at)
                    .then_with(|| a.id.cmp(&b.id))
            });
            let lines: Vec<String> = children
                .into_iter()
                .map(|child| format!("{}  {}", child.id, row(child, now)))
                .collect();
            Ok(Plan::Print(lines.join("\n")))
        }
        BotVerb::Messages {
            bot,
            limit,
            before,
            all,
        } => {
            let found = find_bot_cli(state, &bot)?;
            if limit.is_some() || before.is_some() || all || found.has_more_messages {
                return Ok(Plan::FetchAgentHistory {
                    agent_id: found.id.clone(),
                    name: found.name.clone(),
                    before,
                    limit,
                    all,
                });
            }
            let page = mh_protocol::history::HistoryPage {
                messages: found.messages.clone(),
                has_more: false,
                total: found.effective_total_messages() as u32,
            };
            Ok(Plan::Print(format_agent_history(&found.name, &page)))
        }
        BotVerb::Memory(mem_verb) => match mem_verb {
            BotMemoryVerb::List { bot } => {
                let found = find_bot_cli(state, &bot)?;
                let memories = found
                    .bot
                    .as_ref()
                    .map(|c| c.memories.as_slice())
                    .unwrap_or(&[]);
                if memories.is_empty() {
                    return Ok(Plan::Print(format!(
                        "No memories saved for {}.",
                        found.name
                    )));
                }
                let out = memories
                    .iter()
                    .map(|m| {
                        let src = match m.source {
                            MemorySource::Bot => "bot",
                            MemorySource::Owner => "owner",
                        };
                        format!("{}  [{}]  {}", m.id, src, m.text)
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                Ok(Plan::Print(out))
            }
            BotMemoryVerb::Add {
                bot,
                text,
                id,
                category,
                from_agent,
            } => {
                let found = find_bot_cli(state, &bot)?;
                let source = match me {
                    Some(caller) if caller != "chief" => Some(MemorySource::Bot),
                    _ => Some(MemorySource::Owner),
                };
                let parsed_cat = match category {
                    Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
                        "lesson" => Some(mh_protocol::learning::Category::Lesson),
                        "decision" => Some(mh_protocol::learning::Category::Decision),
                        "avoided_mistake" | "mistake" => {
                            Some(mh_protocol::learning::Category::AvoidedMistake)
                        }
                        other => bail!(
                            "unknown memory category '{other}' (expected lesson, decision, or avoided_mistake)"
                        ),
                    },
                    None => None,
                };
                Ok(send(
                    Command::UpsertBotMemory {
                        bot: found.id.clone(),
                        id,
                        text,
                        source,
                        category: parsed_cat,
                        from_agent,
                    },
                    format!("Memory saved for {}.", found.name),
                ))
            }
            BotMemoryVerb::Remove { bot, id } => {
                let found = find_bot_cli(state, &bot)?;
                Ok(send(
                    Command::RemoveBotMemory {
                        bot: found.id.clone(),
                        id,
                    },
                    format!("Memory removed from {}.", found.name),
                ))
            }
        },
        BotVerb::Wiki(wiki_verb) => match wiki_verb {
            BotWikiVerb::List { bot } => {
                let found = find_bot_cli(state, &bot)?;
                let pages = found.bot.as_ref().map(|c| c.wiki.as_slice()).unwrap_or(&[]);
                if pages.is_empty() {
                    return Ok(Plan::Print(format!(
                        "No wiki pages saved for {}.",
                        found.name
                    )));
                }
                let out = pages
                    .iter()
                    .map(|w| format!("{}  {}  —  {}", w.id, w.title, w.content))
                    .collect::<Vec<_>>()
                    .join("\n");
                Ok(Plan::Print(out))
            }
            BotWikiVerb::Add {
                bot,
                title,
                content,
                id,
                updated_by,
            } => {
                let found = find_bot_cli(state, &bot)?;
                Ok(send(
                    Command::UpsertBotWiki {
                        bot: found.id.clone(),
                        id,
                        title,
                        content,
                        updated_by,
                    },
                    format!("Wiki page saved for {}.", found.name),
                ))
            }
            BotWikiVerb::Remove { bot, id } => {
                let found = find_bot_cli(state, &bot)?;
                Ok(send(
                    Command::RemoveBotWiki {
                        bot: found.id.clone(),
                        id,
                    },
                    format!("Wiki page removed from {}.", found.name),
                ))
            }
        },
        BotVerb::Rules {
            bot,
            set,
            override_local,
        } => {
            let found = find_bot_cli(state, &bot)?;
            let cfg = found.bot.as_ref();
            if set.is_none() && override_local.is_none() {
                let rules = cfg.map(|c| c.rules.as_str()).unwrap_or("");
                let ov = cfg.is_none_or(|c| c.override_local_setup);
                return Ok(Plan::Print(format!(
                    "override_local_setup: {ov}\n{}",
                    if rules.is_empty() {
                        "(no bot-specific rules)"
                    } else {
                        rules
                    }
                )));
            }
            let next_rules =
                set.unwrap_or_else(|| cfg.map(|c| c.rules.clone()).unwrap_or_default());
            Ok(send(
                Command::SetBotRules {
                    id: found.id.clone(),
                    rules: next_rules,
                    override_local_setup: override_local,
                },
                format!("Rules updated for {}.", found.name),
            ))
        }
        BotVerb::Learning { bot, state: raw } => {
            let found = find_bot_cli(state, &bot)?;
            let cfg = found.bot.as_ref();
            let Some(_raw) = raw else {
                let global_on = state.settings.chief.self_learning.enabled;
                let provider = &state.settings.chief.self_learning.provider;
                let model = &state.settings.chief.self_learning.model;
                let active = state
                    .learning
                    .active_tasks_for_bot(&found.id, &state.agents.agents);
                let mems = cfg.map_or(0, |c| c.memories.len());
                let wiki = cfg.map_or(0, |c| c.wiki.len());
                return Ok(Plan::Print(format!(
                    "{}: learning={global_on} (global), active_reviews={active}, provider={provider}, model={model}, memories={mems}, wiki={wiki}",
                    found.name
                )));
            };
            bail!(
                "Self-learning is global-only and applies to all bots. Use `mh learning on|off` or Settings > Main agent instead."
            );
        }
        BotVerb::Handoff {
            from_bot,
            to_bot,
            text,
        } => {
            let from = find_bot_cli(state, &from_bot)?;
            let to = find_bot_cli(state, &to_bot)?;
            Ok(send(
                Command::SendBotHandoff {
                    from_bot: from.id.clone(),
                    to_bot: to.id.clone(),
                    text,
                },
                format!("Handoff sent from {} to {}.", from.name, to.name),
            ))
        }
        BotVerb::Remove { bot } => {
            let found = find_bot_cli(state, &bot)?;
            Ok(send(
                Command::RemoveBot {
                    id: found.id.clone(),
                },
                format!("Bot {} removed.", found.name),
            ))
        }
    }
}

fn task_plan(verb: TaskVerb, state: &WorkspaceState) -> anyhow::Result<Plan> {
    match verb {
        TaskVerb::List { bot, group } => {
            let bot_id = match bot {
                Some(ref b) => Some(find_bot_cli(state, b)?.id.clone()),
                None => None,
            };
            let group_id = match group {
                Some(ref g) => Some(
                    state
                        .agents
                        .bot_groups()
                        .find(|x| x.id == *g || x.name.eq_ignore_ascii_case(g))
                        .with_context(|| format!("there is no bot group {g}"))?
                        .id
                        .clone(),
                ),
                None => None,
            };
            let tasks: Vec<_> = state
                .agents
                .scheduled_tasks
                .iter()
                .filter(|t| match (&t.target, &bot_id, &group_id) {
                    (TaskTarget::Bot { bot_id: id }, Some(wanted), _) => id == wanted,
                    (TaskTarget::Group { group_id: id, .. }, _, Some(wanted)) => id == wanted,
                    (_, Some(_), _) | (_, _, Some(_)) => false,
                    _ => true,
                })
                .collect();
            if tasks.is_empty() {
                return Ok(Plan::Print("No recurring tasks configured.".into()));
            }
            let out = tasks
                .iter()
                .map(|t| {
                    let target = match &t.target {
                        TaskTarget::Bot { bot_id } => format!("bot:{bot_id}"),
                        TaskTarget::Group { group_id, .. } => format!("group:{group_id}"),
                    };
                    let state_str = if t.enabled { "active" } else { "paused" };
                    format!(
                        "{}  {}  {}  {} {:02}:{:02} {}  [{}]  {} runs",
                        t.id,
                        t.name,
                        target,
                        format_cli_schedule(&t.schedule),
                        t.schedule.hour,
                        t.schedule.minute,
                        t.schedule.timezone,
                        state_str,
                        t.runs.len()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            Ok(Plan::Print(out))
        }
        TaskVerb::Save(args) => {
            let SaveTaskArgs {
                name,
                id,
                prompt,
                bot,
                group,
                assignees,
                preset,
                days,
                hour,
                minute,
                interval_hours,
                window_start,
                window_end,
                timezone,
                enabled,
                notify,
            } = *args;
            let target = match (bot, group) {
                (Some(b), None) => TaskTarget::Bot {
                    bot_id: find_bot_cli(state, &b)?.id.clone(),
                },
                (None, Some(g)) => {
                    let grp = state
                        .agents
                        .bot_groups()
                        .find(|x| x.id == g || x.name.eq_ignore_ascii_case(&g))
                        .with_context(|| format!("there is no bot group {g}"))?;
                    let resolved_assignees = assignees
                        .into_iter()
                        .map(|a| find_bot_cli(state, &a).map(|b| b.id.clone()).unwrap_or(a))
                        .collect();
                    TaskTarget::Group {
                        group_id: grp.id.clone(),
                        assignees: resolved_assignees,
                    }
                }
                _ => bail!("specify either --bot <bot> or --group <group>"),
            };
            let preset = parse_preset(&preset)?;
            if preset == SchedulePreset::Monthly && interval_hours.is_some_and(|h| h > 0) {
                bail!(
                    "--interval-hours cannot be combined with --preset monthly; use --preset custom"
                );
            }
            let days = parse_days(days.as_deref(), preset)?;
            let prev_task = id
                .as_deref()
                .and_then(|wanted| state.agents.scheduled_tasks.iter().find(|t| t.id == wanted));
            Ok(send(
                Command::UpsertScheduledTask(Box::new(ScheduledTaskInput {
                    id,
                    name: name.clone(),
                    prompt,
                    target,
                    agent_profile: prev_task.and_then(|t| t.agent_profile.clone()),
                    schedule: TaskSchedule {
                        preset,
                        days,
                        hour: hour.min(23),
                        minute: minute.min(59),
                        interval_hours,
                        window_start_hour: window_start,
                        window_end_hour: window_end,
                        timezone,
                    },
                    enabled: enabled
                        .or_else(|| prev_task.map(|t| t.enabled))
                        .unwrap_or(true),
                    notify: notify
                        .or_else(|| prev_task.map(|t| t.notify))
                        .unwrap_or(true),
                })),
                format!("Recurring task {name} saved."),
            ))
        }
        TaskVerb::Toggle { id, state: raw } => {
            let found = find_task_cli(state, &id)?;
            let enabled = parse_toggle_state(&raw)?;
            Ok(send(
                Command::SetScheduledTaskEnabled {
                    id: found.id.clone(),
                    enabled,
                },
                format!(
                    "Task {} {}.",
                    found.name,
                    if enabled { "enabled" } else { "paused" }
                ),
            ))
        }
        TaskVerb::Enable { id } => {
            let found = find_task_cli(state, &id)?;
            Ok(send(
                Command::SetScheduledTaskEnabled {
                    id: found.id.clone(),
                    enabled: true,
                },
                format!("Task {} enabled.", found.name),
            ))
        }
        TaskVerb::Disable { id } => {
            let found = find_task_cli(state, &id)?;
            Ok(send(
                Command::SetScheduledTaskEnabled {
                    id: found.id.clone(),
                    enabled: false,
                },
                format!("Task {} paused.", found.name),
            ))
        }
        TaskVerb::Run { id } => {
            let found = find_task_cli(state, &id)?;
            Ok(send(
                Command::RunScheduledTaskNow {
                    id: found.id.clone(),
                },
                format!("Triggered {}.", found.name),
            ))
        }
        TaskVerb::History { id } => {
            let found = find_task_cli(state, &id)?;
            if found.runs.is_empty() {
                return Ok(Plan::Print(format!("No runs recorded for {}.", found.name)));
            }
            let out = found
                .runs
                .iter()
                .map(|r| {
                    let st = match r.status {
                        RunStatus::Running => "running",
                        RunStatus::Done => "completed",
                        RunStatus::Failed => "failed",
                    };
                    let dur = r
                        .duration_ms
                        .map(|ms| format!("{}s", ms / 1000))
                        .unwrap_or_else(|| "-".into());
                    format!("{}  {}  {}  {}", r.id, st, dur, r.excerpt)
                })
                .collect::<Vec<_>>()
                .join("\n");
            Ok(Plan::Print(out))
        }
        TaskVerb::Remove { id } => {
            let found = find_task_cli(state, &id)?;
            Ok(send(
                Command::RemoveScheduledTask {
                    id: found.id.clone(),
                },
                format!("Task {} removed.", found.name),
            ))
        }
    }
}

fn project_plan(verb: ProjectVerb, state: &WorkspaceState) -> anyhow::Result<Plan> {
    match verb {
        ProjectVerb::List => Ok(Plan::Print(projects(state))),
        ProjectVerb::Save {
            id,
            name,
            path,
            instructions,
        } => Ok(Plan::Send {
            command: AnyCommand::Settings(settings::Command::UpsertProject(Project {
                id,
                name: name.clone(),
                path,
                instructions,
            })),
            done: format!("Project {name} saved."),
        }),
        ProjectVerb::Remove { id } => Ok(Plan::Send {
            command: AnyCommand::Settings(settings::Command::RemoveProject { id }),
            done: "Project removed.".into(),
        }),
    }
}

fn provider_plan(verb: ProviderVerb, state: &WorkspaceState) -> anyhow::Result<Plan> {
    match verb {
        ProviderVerb::List => Ok(Plan::Print(format_providers(state))),
        ProviderVerb::Models { id } => {
            Ok(Plan::Print(format_provider_models(state, id.as_deref())))
        }
        ProviderVerb::Refresh => Ok(Plan::Send {
            command: AnyCommand::Providers(providers::Command::RefreshUsage),
            done: "Provider refresh requested.".into(),
        }),
        ProviderVerb::Registry(reg_verb) => match reg_verb {
            ProviderRegistryVerb::List => {
                if state.providers.registry.is_empty() {
                    return Ok(Plan::Print(
                        "No provider registry entries synced yet. Run `mh provider registry sync`."
                            .into(),
                    ));
                }
                let out = state
                    .providers
                    .registry
                    .iter()
                    .map(|e| {
                        let st = if e.installed {
                            e.update_available
                                .as_deref()
                                .map(|v| format!("update {v}"))
                                .unwrap_or_else(|| "installed".into())
                        } else {
                            "available".into()
                        };
                        format!(
                            "{}  {}  v{}  [{}]  {}",
                            e.id, e.name, e.version, st, e.description
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                Ok(Plan::Print(out))
            }
            ProviderRegistryVerb::Sync => Ok(Plan::Send {
                command: AnyCommand::Providers(providers::Command::SyncRegistry),
                done: "Provider registry synced.".into(),
            }),
            ProviderRegistryVerb::Install { id } => Ok(Plan::Send {
                command: AnyCommand::Providers(providers::Command::InstallRegistryProvider {
                    id: id.clone(),
                }),
                done: format!("Installed provider {id}."),
            }),
            ProviderRegistryVerb::Update { id } => Ok(Plan::Send {
                command: AnyCommand::Providers(providers::Command::UpdateRegistryProvider {
                    id: id.clone(),
                }),
                done: format!("Updated provider {id}."),
            }),
        },
        ProviderVerb::Set(SetProviderArgs {
            id,
            enabled,
            command,
            model,
            effort,
        }) => {
            let normalized = id.trim().to_ascii_lowercase();
            let canonical = providers::canonical_id(&normalized).to_owned();
            if canonical.is_empty() {
                bail!("provider id cannot be empty");
            }
            if enabled.is_none() && command.is_none() && model.is_none() && effort.is_none() {
                bail!("pass at least one of --enabled, --command, --model, or --effort");
            }
            let existing = state
                .settings
                .providers
                .iter()
                .find(|p| providers::canonical_id(&p.id) == canonical)
                .cloned()
                .unwrap_or_else(|| ProviderConfig {
                    id: canonical.clone(),
                    enabled: true,
                    ..ProviderConfig::default()
                });
            let updated = ProviderConfig {
                id: canonical.clone(),
                enabled: enabled.unwrap_or(existing.enabled),
                command: command
                    .map(|c| c.trim().to_owned())
                    .unwrap_or(existing.command),
                default_model: model
                    .map(|m| m.trim().to_owned())
                    .unwrap_or(existing.default_model),
                default_effort: effort
                    .map(|e| e.trim().to_owned())
                    .unwrap_or(existing.default_effort),
            };
            Ok(Plan::Send {
                command: AnyCommand::Settings(settings::Command::SetProvider(updated)),
                done: format!("Provider {canonical} updated."),
            })
        }
    }
}

fn format_providers(state: &WorkspaceState) -> String {
    let mut ids: Vec<String> = Vec::new();
    for p in &state.providers.providers {
        let id = providers::canonical_id(&p.id).to_owned();
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    for cfg in &state.settings.providers {
        let id = providers::canonical_id(&cfg.id).to_owned();
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        return "No providers configured.".into();
    }
    ids.into_iter()
        .map(|id| {
            let info = state
                .providers
                .providers
                .iter()
                .find(|p| p.id == id)
                .or_else(|| {
                    state
                        .providers
                        .providers
                        .iter()
                        .find(|p| providers::canonical_id(&p.id) == id)
                });
            let cfg = state
                .settings
                .providers
                .iter()
                .find(|c| c.id == id)
                .or_else(|| {
                    state
                        .settings
                        .providers
                        .iter()
                        .find(|c| providers::canonical_id(&c.id) == id)
                });
            let enabled = cfg.is_none_or(|c| c.enabled);
            let available = info.is_some_and(|p| p.available);
            let mut parts = vec![
                id.clone(),
                if enabled { "enabled" } else { "disabled" }.to_owned(),
                if available {
                    "available"
                } else {
                    "unavailable"
                }
                .to_owned(),
            ];
            if !available {
                let reason = info
                    .and_then(|p| p.unavailable_reason.as_deref())
                    .map(providers::UnavailableReason::cli_summary)
                    .or_else(|| {
                        (info.is_none() && !enabled).then(|| "turned off in Settings".to_owned())
                    });
                if let Some(summary) = reason.filter(|s| !s.is_empty()) {
                    parts.push(format!("({summary})"));
                }
            }
            if let Some(model) = cfg
                .map(|c| c.default_model.trim())
                .filter(|m| !m.is_empty())
            {
                parts.push(format!("model={model}"));
            }
            if let Some(effort) = cfg
                .map(|c| c.default_effort.trim())
                .filter(|e| !e.is_empty())
            {
                parts.push(format!("effort={effort}"));
            }
            if let Some(cmd) = cfg.map(|c| c.command.trim()).filter(|c| !c.is_empty()) {
                parts.push(format!("cmd={cmd}"));
            }
            if let Some(info) = info {
                if !info.models.is_empty() {
                    parts.push(format!("{} models", info.models.len()));
                }
                if let Some(usage) = &info.usage {
                    parts.push(format!("usage={}% ({})", usage.used_pct, usage.window));
                }
            }
            parts.join("  ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn format_provider_models(state: &WorkspaceState, filter: Option<&str>) -> String {
    let filter = filter.map(|raw| {
        let lower = raw.trim().to_ascii_lowercase();
        providers::canonical_id(&lower).to_owned()
    });
    let mut lines = Vec::new();
    for p in &state.providers.providers {
        let pid_lower = p.id.trim().to_ascii_lowercase();
        let pid = providers::canonical_id(&pid_lower);
        if let Some(wanted) = &filter
            && pid != wanted
        {
            continue;
        }
        if p.models.is_empty() {
            lines.push(format!("{pid}: (no models reported)"));
            continue;
        }
        for model in &p.models {
            let mut line = match p.model_names.get(model).filter(|n| !n.trim().is_empty()) {
                Some(name) => format!("{pid}  {model}  {name}"),
                None => format!("{pid}  {model}"),
            };
            if let providers::ModelEfforts::Known(levels) = p.efforts_for_model(model) {
                let normalized = providers::normalize_efforts(levels);
                if normalized.is_empty() {
                    line.push_str("  efforts=-");
                } else {
                    line.push_str(&format!("  efforts={}", normalized.join(",")));
                }
            }
            lines.push(line);
        }
    }
    if lines.is_empty() {
        match filter {
            Some(wanted) => format!("Provider '{wanted}' not found."),
            None => "No provider models reported.".into(),
        }
    } else {
        lines.join("\n")
    }
}

fn resolve_dispatch_task(
    task: String,
    read_stdin: impl FnOnce() -> anyhow::Result<String>,
) -> anyhow::Result<String> {
    if task != "-" {
        return Ok(task);
    }
    let body = read_stdin()?;
    if body.trim().is_empty() {
        bail!("task from stdin cannot be empty");
    }
    Ok(body)
}

fn parse_dispatch_avatar(raw: &str) -> anyhow::Result<AgentAvatar> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!(
            "--avatar cannot be empty (use shape[:color[:expression]], e.g. shield:#8fb3f5:focused)"
        );
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() > 3 {
        bail!(
            "invalid --avatar '{trimmed}': expected shape[:color[:expression]], e.g. shield:#8fb3f5:focused"
        );
    }
    let raw_shape = parts[0].trim();
    let lower_shape = raw_shape.to_ascii_lowercase();
    let shape = if let Some(canonical) = AgentAvatar::canonical_fold_shape(&lower_shape) {
        canonical.to_owned()
    } else if AGENT_SHAPES.contains(&lower_shape.as_str()) {
        lower_shape
    } else {
        bail!(
            "unknown avatar shape '{raw_shape}' (valid shapes: {})",
            FOLD_SHAPES.join(", ")
        );
    };

    let color = match parts.get(1).map(|s| s.trim()).filter(|s| !s.is_empty()) {
        Some(raw_color) => AgentAvatar::normalize_color(raw_color).ok_or_else(|| {
            anyhow::anyhow!(
                "unknown avatar color '{raw_color}' (use #rrggbb or blue, teal, violet, pink, red, orange, cyan, lime, green)"
            )
        })?,
        None => String::new(),
    };

    let expression = match parts.get(2).map(|s| s.trim()).filter(|s| !s.is_empty()) {
        Some(raw_expr) => Some(
            AgentAvatar::normalize_expression(raw_expr)
                .ok_or_else(|| {
                    anyhow::anyhow!(
                        "unknown avatar expression '{raw_expr}' (use neutral, focused, curious, thinking, happy, calm, excited, wink, skeptical, worried, sad, angry, shook, sleepy, shy, confused)"
                    )
                })?
                .to_owned(),
        ),
        None => None,
    };

    Ok(AgentAvatar {
        shape,
        color,
        expression,
    })
}

fn read_stdin_secret() -> anyhow::Result<String> {
    let mut value = String::new();
    std::io::stdin()
        .read_to_string(&mut value)
        .context("could not read from stdin")?;
    Ok(value)
}

fn connector_plan(
    verb: ConnectorVerb,
    state: &WorkspaceState,
    get_env: impl Fn(&str) -> Option<String>,
    read_stdin: impl FnOnce() -> anyhow::Result<String>,
) -> anyhow::Result<Plan> {
    match verb {
        ConnectorVerb::List => Ok(Plan::Print(format_connectors(&state.connectors.servers))),
        ConnectorVerb::Add(args) => add_connector_plan(args, get_env, read_stdin),
        ConnectorVerb::Connect(args) => {
            let ConnectConnectorArgs {
                server,
                credentials,
            } = args;
            let found = find_connector(state, &server)?;
            let credentials = build_credentials(found.transport, credentials, get_env, read_stdin)?;
            Ok(Plan::Send {
                command: AnyCommand::Connectors(connectors::Command::Connect {
                    server: found.id.clone(),
                    credentials,
                }),
                done: format!("Connect requested for {}.", found.name),
            })
        }
        ConnectorVerb::Expose { server } => {
            let found = find_connector(state, &server)?;
            Ok(Plan::Send {
                command: AnyCommand::Connectors(connectors::Command::SetExposed {
                    server: found.id.clone(),
                    exposed: true,
                }),
                done: format!("Connector {} exposed.", found.name),
            })
        }
        ConnectorVerb::Hide { server } => {
            let found = find_connector(state, &server)?;
            Ok(Plan::Send {
                command: AnyCommand::Connectors(connectors::Command::SetExposed {
                    server: found.id.clone(),
                    exposed: false,
                }),
                done: format!("Connector {} hidden.", found.name),
            })
        }
        ConnectorVerb::Tools { server } => {
            let found = find_connector(state, &server)?;
            Ok(Plan::Print(format_connector_tools(found)))
        }
        ConnectorVerb::EnableTool { server, tool } => {
            let found = find_connector(state, &server)?;
            let matched = find_connector_tool(found, &tool)?;
            Ok(Plan::Send {
                command: AnyCommand::Connectors(connectors::Command::SetToolEnabled {
                    server: found.id.clone(),
                    tool: matched.name.clone(),
                    enabled: true,
                }),
                done: format!("Tool {} enabled on {}.", matched.name, found.name),
            })
        }
        ConnectorVerb::DisableTool { server, tool } => {
            let found = find_connector(state, &server)?;
            let matched = find_connector_tool(found, &tool)?;
            Ok(Plan::Send {
                command: AnyCommand::Connectors(connectors::Command::SetToolEnabled {
                    server: found.id.clone(),
                    tool: matched.name.clone(),
                    enabled: false,
                }),
                done: format!("Tool {} disabled on {}.", matched.name, found.name),
            })
        }
        ConnectorVerb::Remove { server } => {
            let found = find_connector(state, &server)?;
            let done = if found.added {
                format!("Connector {} removed.", found.name)
            } else {
                format!("Connector {} disconnected.", found.name)
            };
            Ok(Plan::Send {
                command: AnyCommand::Connectors(connectors::Command::Disconnect {
                    server: found.id.clone(),
                }),
                done,
            })
        }
    }
}

fn add_connector_plan(
    args: AddConnectorArgs,
    get_env: impl Fn(&str) -> Option<String>,
    read_stdin: impl FnOnce() -> anyhow::Result<String>,
) -> anyhow::Result<Plan> {
    let name = args.name.trim().to_owned();
    if name.is_empty() {
        bail!("connector name cannot be empty");
    }
    let (transport, target) = match (args.url, args.command) {
        (Some(url), None) => {
            if !args.args.is_empty() {
                bail!("--arg can only be used with --command");
            }
            (Transport::Remote, build_remote_target(&url)?)
        }
        (None, Some(command)) => (Transport::Stdio, build_stdio_target(&command, &args.args)?),
        (Some(_), Some(_)) => bail!("pass either --url or --command, not both"),
        (None, None) => bail!("pass either --url or --command"),
    };
    let credentials = build_credentials(transport, args.credentials, get_env, read_stdin)?;
    Ok(Plan::AddConnector {
        command: AnyCommand::Connectors(connectors::Command::AddServer {
            name: Some(name.clone()),
            target,
            credentials,
        }),
        name,
        exposed: args.exposed.unwrap_or(true),
    })
}

fn build_remote_target(raw: &str) -> anyhow::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("--url cannot be empty");
    }
    if trimmed.chars().any(char::is_whitespace) {
        bail!("--url cannot contain whitespace");
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        bail!("--url must start with http:// or https://");
    };
    if !matches!(scheme, "http" | "https") {
        bail!("--url must start with http:// or https://");
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() {
        bail!("--url must include a host");
    }
    if authority.contains('@') {
        bail!("do not put credentials in --url; use --token-env or --header-env");
    }
    Ok(trimmed.to_owned())
}

fn build_stdio_target(command: &str, args: &[String]) -> anyhow::Result<String> {
    if command.trim().is_empty() {
        bail!("--command cannot be empty");
    }
    if let Some((key, _)) = command.split_once('=')
        && !command.contains('/')
        && is_env_var_name(key)
    {
        bail!("--command cannot be an environment assignment; use --var-env NAME=ENV");
    }
    let mut parts = Vec::with_capacity(1 + args.len());
    parts.push(quote_arg(command));
    for arg in args {
        parts.push(quote_arg(arg));
    }
    Ok(parts.join(" "))
}

fn quote_arg(value: &str) -> String {
    if !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./:@=,+".contains(&b))
    {
        value.to_owned()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

fn build_credentials(
    transport: Transport,
    args: CredentialArgs,
    get_env: impl Fn(&str) -> Option<String>,
    read_stdin: impl FnOnce() -> anyhow::Result<String>,
) -> anyhow::Result<Credentials> {
    if args.token_env.is_some() && args.token_stdin {
        bail!("pass either --token-env or --token-stdin, not both");
    }
    match transport {
        Transport::Remote => {
            if !args.var_env.is_empty() {
                bail!("--var-env can only be used with stdio connectors");
            }
        }
        Transport::Stdio => {
            if args.token_env.is_some()
                || args.token_stdin
                || !args.header_env.is_empty()
                || args.client_id.is_some()
                || args.client_secret_env.is_some()
            {
                bail!("token, header, and OAuth flags can only be used with remote connectors");
            }
        }
    }

    let token = if let Some(env_name) = args.token_env {
        let value = require_env(&env_name, &get_env)?;
        validate_header_value(&value, "bearer token")?;
        Some(Secret::new(value))
    } else if args.token_stdin {
        let value = read_stdin()?;
        let value = value.trim_end_matches(['\r', '\n']);
        if value.is_empty() {
            bail!("bearer token from stdin cannot be empty");
        }
        validate_header_value(value, "bearer token")?;
        Some(Secret::new(value))
    } else {
        None
    };

    let mut headers = BTreeMap::new();
    for pair in args.header_env {
        let (header, env_name) = parse_env_pair(&pair, "--header-env")?;
        if !is_header_name(&header) {
            bail!("invalid HTTP header name {header:?}");
        }
        let value = require_env(&env_name, &get_env)?;
        validate_header_value(&value, &format!("header {header:?}"))?;
        headers.insert(header.to_ascii_lowercase(), Secret::new(value));
    }

    let mut variables = BTreeMap::new();
    for pair in args.var_env {
        let (var_name, env_name) = parse_env_pair(&pair, "--var-env")?;
        if !is_env_var_name(&var_name) {
            bail!("invalid environment variable name {var_name:?}");
        }
        let value = require_env(&env_name, &get_env)?;
        if value.contains('\0') {
            bail!("value from environment variable {env_name} cannot contain NUL bytes");
        }
        variables.insert(var_name, Secret::new(value));
    }

    let client_id = match args.client_id {
        Some(id) => {
            let trimmed = id.trim().to_owned();
            if trimmed.is_empty() {
                bail!("--client-id cannot be empty");
            }
            Some(trimmed)
        }
        None => None,
    };

    let client_secret = match args.client_secret_env {
        Some(env_name) => {
            let value = require_env(&env_name, &get_env)?;
            validate_header_value(&value, "client secret")?;
            Some(Secret::new(value))
        }
        None => None,
    };

    Ok(Credentials {
        client_id,
        client_secret,
        token,
        headers,
        variables,
        scopes: None,
    })
}

fn require_env(env_name: &str, get_env: impl Fn(&str) -> Option<String>) -> anyhow::Result<String> {
    if !is_env_var_name(env_name) {
        bail!("invalid environment variable name {env_name:?}");
    }
    let Some(value) = get_env(env_name) else {
        bail!("environment variable {env_name} is not set");
    };
    if value.is_empty() {
        bail!("environment variable {env_name} is empty");
    }
    Ok(value)
}

fn parse_env_pair(raw: &str, flag: &str) -> anyhow::Result<(String, String)> {
    let Some((name, env_name)) = raw.split_once('=') else {
        bail!("{flag} expects NAME=ENV");
    };
    if name.is_empty() || env_name.is_empty() {
        bail!("{flag} expects NAME=ENV");
    }
    if !is_env_var_name(env_name) {
        bail!("invalid environment variable name {env_name:?}");
    }
    Ok((name.to_owned(), env_name.to_owned()))
}

fn validate_header_value(value: &str, label: &str) -> anyhow::Result<()> {
    if value.bytes().any(|b| b == 0 || b == b'\r' || b == b'\n') {
        bail!("{label} cannot contain control line breaks or NUL bytes");
    }
    Ok(())
}

fn is_env_var_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_header_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

fn find_connector<'a>(state: &'a WorkspaceState, wanted: &str) -> anyhow::Result<&'a Server> {
    let servers = &state.connectors.servers;
    servers
        .iter()
        .find(|s| s.id == wanted)
        .or_else(|| servers.iter().find(|s| s.name.eq_ignore_ascii_case(wanted)))
        .with_context(|| format!("there is no connector {wanted}; see mh connector list"))
}

fn find_connector_tool<'a>(
    server: &'a Server,
    wanted: &str,
) -> anyhow::Result<&'a connectors::Tool> {
    server
        .tools
        .iter()
        .find(|t| t.name == wanted)
        .with_context(|| {
            format!(
                "there is no tool {wanted} on {}; see mh connector tools {}",
                server.id, server.id
            )
        })
}

fn format_connector_tools(server: &Server) -> String {
    if server.tools.is_empty() {
        return format!("No tools discovered on {}.", server.name);
    }
    server
        .tools
        .iter()
        .map(|tool| {
            let status = if tool.enabled { "enabled" } else { "disabled" };
            if tool.description.is_empty() {
                format!("{}  {status}", tool.name)
            } else {
                format!("{}  {status}  {}", tool.name, tool.description)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn format_connector(server: &Server) -> String {
    let transport = match server.transport {
        Transport::Remote => "remote",
        Transport::Stdio => "stdio",
    };
    let connected = if server.connected {
        "connected"
    } else {
        "disconnected"
    };
    let exposed = if server.exposed { "exposed" } else { "hidden" };
    format!(
        "{}  {}  {transport}  {connected}  {exposed}  {}",
        server.id, server.name, server.endpoint
    )
}

fn format_connectors(servers: &[Server]) -> String {
    if servers.is_empty() {
        return "No connectors configured.".to_owned();
    }
    servers
        .iter()
        .map(format_connector)
        .collect::<Vec<_>>()
        .join("\n")
}

const DEFAULT_WATCHER_DEBOUNCE_SECS: u64 = 30;
const MAX_WATCHER_DEBOUNCE_SECS: u64 = 3600;
const MAX_WATCHER_POLL_SECS: u64 = 3600;

fn watcher_plan(
    verb: WatcherVerb,
    state: &WorkspaceState,
    get_env: impl Fn(&str) -> Option<String>,
    read_stdin: impl FnOnce() -> anyhow::Result<String>,
) -> anyhow::Result<Plan> {
    match verb {
        WatcherVerb::List { bot } => {
            if let Some(bot_ref) = bot {
                let found = find_bot_cli(state, &bot_ref)?;
                let filtered: Vec<_> = state
                    .connectors
                    .watchers
                    .iter()
                    .filter(|w| w.bot_id.as_deref() == Some(found.id.as_str()))
                    .cloned()
                    .collect();
                Ok(Plan::Print(format_watchers(&filtered)))
            } else {
                Ok(Plan::Print(format_watchers(&state.connectors.watchers)))
            }
        }
        WatcherVerb::Show { id } => {
            let found = find_watcher(state, &id)?;
            Ok(Plan::Print(format_watcher_detail(state, found)))
        }
        WatcherVerb::Save(args) => save_watcher_plan(*args, state, get_env, read_stdin),
        WatcherVerb::Toggle { id, state: raw } => {
            let enabled = parse_toggle_state(&raw)?;
            set_watcher_enabled_plan(state, &id, enabled)
        }
        WatcherVerb::Enable { id } => set_watcher_enabled_plan(state, &id, true),
        WatcherVerb::Disable { id } => set_watcher_enabled_plan(state, &id, false),
        WatcherVerb::Remove { id } => {
            let found = find_watcher(state, &id)?;
            Ok(Plan::Send {
                command: AnyCommand::Connectors(connectors::Command::RemoveWatcher {
                    id: found.id.clone(),
                }),
                done: format!("Watcher {} removed.", found.name),
            })
        }
    }
}

fn save_watcher_plan(
    args: SaveWatcherArgs,
    state: &WorkspaceState,
    get_env: impl Fn(&str) -> Option<String>,
    read_stdin: impl FnOnce() -> anyhow::Result<String>,
) -> anyhow::Result<Plan> {
    if args.secret_env.is_some() && args.secret_stdin {
        bail!("pass either --secret-env or --secret-stdin, not both");
    }
    if args.instructions.is_some() && args.instructions_stdin {
        bail!("pass either --instructions or --instructions-stdin, not both");
    }
    if args.secret_stdin && args.instructions_stdin {
        bail!("cannot read both --secret-stdin and --instructions-stdin from stdin");
    }
    let id = args.id.trim().to_owned();
    if id.is_empty() {
        bail!("watcher id cannot be empty");
    }
    if id
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '/' | '\\' | '?' | '#'))
    {
        bail!("watcher id cannot contain whitespace or URL separator characters");
    }
    let name = args.name.trim().to_owned();
    if name.is_empty() {
        bail!("watcher name cannot be empty");
    }

    let existing = state.connectors.watchers.iter().find(|w| w.id == id);

    let source = match args.source {
        Some(raw) => parse_watcher_source(&raw)?,
        None => existing.map_or(WatcherSource::Webhook, |w| w.source),
    };
    let connector = match args.connector {
        Some(raw) => raw.trim().to_owned(),
        None => existing.map(|w| w.connector.clone()).unwrap_or_default(),
    };
    let filter = match args.filter {
        Some(raw) => raw.trim().to_owned(),
        None => existing.map(|w| w.filter.clone()).unwrap_or_default(),
    };
    let events = match args.events {
        Some(raw) => Some(parse_watcher_events(source, &raw)?),
        None => None,
    };
    let channels = match args.channels {
        Some(raw) => Some(parse_watcher_channels(&raw)?),
        None => None,
    };
    let debounce_secs = match args.debounce {
        Some(0) => bail!("--debounce must be between 1 and {MAX_WATCHER_DEBOUNCE_SECS} seconds"),
        Some(secs) if secs > MAX_WATCHER_DEBOUNCE_SECS => {
            bail!("--debounce must be between 1 and {MAX_WATCHER_DEBOUNCE_SECS} seconds")
        }
        Some(secs) => secs,
        None => existing
            .map(|w| w.debounce_secs)
            .filter(|&s| s > 0)
            .unwrap_or(DEFAULT_WATCHER_DEBOUNCE_SECS),
    };
    let poll_secs = match args.poll_secs {
        Some(secs) if secs > MAX_WATCHER_POLL_SECS => {
            bail!("--poll-secs must be between 0 and {MAX_WATCHER_POLL_SECS} seconds")
        }
        other => other,
    };
    let provider = match args.provider {
        Some(raw) => raw.trim().to_owned(),
        None => existing.map(|w| w.provider.clone()).unwrap_or_default(),
    };
    let model = match args.model {
        Some(raw) => raw.trim().to_owned(),
        None => existing.map(|w| w.model.clone()).unwrap_or_default(),
    };
    let effort = match args.effort {
        Some(raw) => raw.trim().to_owned(),
        None => existing.map(|w| w.effort.clone()).unwrap_or_default(),
    };
    let routing = match args.route {
        Some(raw) => parse_watcher_routing(&raw)?,
        None => existing.map_or(WatcherRouting::NotifyChiefIfActionable, |w| w.routing),
    };
    let target_project = match args.project {
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => Some(project(state, &raw)?.id.clone()),
        None => existing.and_then(|w| w.target_project.clone()),
    };
    let enabled = args
        .enabled
        .unwrap_or_else(|| existing.is_none_or(|w| w.enabled));

    let mut stdin_reader = Some(read_stdin);
    let instructions = if let Some(raw) = args.instructions {
        Some(raw.trim().to_owned())
    } else if args.instructions_stdin {
        let reader = stdin_reader.take().expect("stdin not consumed yet");
        Some(reader()?.trim().to_owned())
    } else {
        None
    };
    let secret = if let Some(env_name) = args.secret_env {
        let value = require_env(&env_name, &get_env)?;
        validate_header_value(&value, "watcher secret")?;
        Some(Secret::new(value))
    } else if args.secret_stdin {
        let reader = stdin_reader.take().expect("stdin not consumed yet");
        let value = reader()?;
        let value = value.trim_end_matches(['\r', '\n']);
        if value.is_empty() {
            bail!("watcher secret from stdin cannot be empty");
        }
        validate_header_value(value, "watcher secret")?;
        Some(Secret::new(value))
    } else {
        None
    };

    let bot_id = match args.bot {
        Some(raw) if raw.trim().is_empty() => Some(String::new()),
        Some(raw) => Some(find_bot_cli(state, &raw)?.id.clone()),
        None => None,
    };
    let evaluator_agent = match args.evaluator_agent {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Some(String::new())
            } else if let Some(found) = state
                .settings
                .agents
                .iter()
                .find(|a| a.id == trimmed || a.name.eq_ignore_ascii_case(trimmed))
            {
                Some(found.id.clone())
            } else if state.settings.agents.is_empty() {
                Some(trimmed.to_owned())
            } else {
                bail!("unknown evaluator agent profile '{trimmed}'")
            }
        }
        None => None,
    };

    Ok(Plan::Send {
        command: AnyCommand::Connectors(connectors::Command::UpsertWatcher(Box::new(
            WatcherConfig {
                id,
                name: name.clone(),
                enabled,
                source,
                connector,
                filter,
                events,
                channels,
                debounce_secs,
                poll_secs,
                provider,
                model,
                effort,
                routing,
                update_active_agents: args.update_active_agents,
                target_project,
                bot_id,
                evaluator_agent,
                summarize: args.summarize,
                instructions,
                secret,
            },
        ))),
        done: format!("Watcher {name} saved."),
    })
}

fn set_watcher_enabled_plan(
    state: &WorkspaceState,
    wanted: &str,
    enabled: bool,
) -> anyhow::Result<Plan> {
    let found = find_watcher(state, wanted)?;
    let verb = if enabled { "enabled" } else { "paused" };
    Ok(Plan::Send {
        command: AnyCommand::Connectors(connectors::Command::SetWatcherEnabled {
            id: found.id.clone(),
            enabled,
        }),
        done: format!("Watcher {} {verb}.", found.name),
    })
}

fn split_filter_keyword<'a>(input: &'a str, needle_lower: &str) -> Vec<&'a str> {
    let lower = input.to_ascii_lowercase();
    let mut parts = Vec::new();
    let mut start = 0;
    let mut cursor = 0;
    while let Some(rel) = lower[cursor..].find(needle_lower) {
        let at = cursor + rel;
        let part = input[start..at].trim();
        if !part.is_empty() {
            parts.push(part);
        }
        cursor = at + needle_lower.len();
        start = cursor;
    }
    let tail = input[start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    if parts.is_empty() { vec![input] } else { parts }
}

fn filter_has_channel_selector(filter: &str) -> bool {
    let trimmed = filter.trim();
    if trimmed.is_empty() {
        return false;
    }
    for branch in split_filter_keyword(trimmed, " or ") {
        for raw_term in split_filter_keyword(branch, " and ") {
            let term = raw_term
                .trim()
                .trim_start_matches('(')
                .trim_end_matches(')')
                .trim();
            let Some((key, val)) = term.split_once("==").or_else(|| term.split_once(':')) else {
                continue;
            };
            let key_lower = key.trim().to_ascii_lowercase();
            if !matches!(
                key_lower.as_str(),
                "channel" | "channel_name" | "event.channel" | "event.channel_name"
            ) {
                continue;
            }
            if parse_single_watcher_channel(val).is_ok() {
                return true;
            }
        }
    }
    false
}

fn parse_watcher_events(source: WatcherSource, raw: &str) -> anyhow::Result<Vec<String>> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim().to_ascii_lowercase();
        if trimmed.is_empty() {
            continue;
        }
        let canonical = match source {
            WatcherSource::Slack => match trimmed.as_str() {
                "dm" | "dms" | "im" | "direct_message" | "direct_messages" => {
                    connectors::SLACK_EVENT_DM.to_owned()
                }
                "mention" | "mentions" | "app_mention" | "@mention" | "@mentions" => {
                    connectors::SLACK_EVENT_MENTION.to_owned()
                }
                "channel_messages" | "channel_message" | "channel" | "channels" => {
                    connectors::SLACK_EVENT_CHANNEL_MESSAGES.to_owned()
                }
                other => {
                    bail!(
                        "unknown Slack watcher event {other:?}; use dm, mention, or channel_messages"
                    )
                }
            },
            WatcherSource::Github | WatcherSource::Sentry | WatcherSource::Webhook => {
                if trimmed.len() > 64
                    || !trimmed.bytes().all(|b| {
                        b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':')
                    })
                {
                    bail!("invalid watcher event {trimmed:?}");
                }
                trimmed
            }
        };
        if !out.contains(&canonical) {
            out.push(canonical);
        }
        if out.len() > 20 {
            bail!("at most 20 events can be configured per watcher");
        }
    }
    Ok(out)
}

fn parse_single_watcher_channel(raw: &str) -> anyhow::Result<String> {
    let trimmed = raw.trim().trim_matches(|c| matches!(c, '"' | '\'')).trim();
    if trimmed.is_empty() {
        bail!(
            "invalid Slack channel {raw:?}; use a channel name like #general or channel ID like C0123ABC"
        );
    }
    if let Some(inner) = trimmed.strip_prefix("<#").and_then(|s| s.strip_suffix('>')) {
        let id = inner.split('|').next().unwrap_or("").trim();
        if id.len() >= 5
            && (id.starts_with('C') || id.starts_with('G'))
            && id
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            && id.bytes().any(|b| b.is_ascii_digit())
        {
            Ok(id.to_owned())
        } else {
            bail!(
                "invalid Slack channel {trimmed:?}; use a channel name like #general or channel ID like C0123ABC"
            );
        }
    } else if let Some(rest) = trimmed.strip_prefix('#') {
        let name = rest.trim();
        if name.is_empty()
            || name.len() > 80
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            bail!(
                "invalid Slack channel {trimmed:?}; use a channel name like #general or channel ID like C0123ABC"
            );
        }
        Ok(format!("#{}", name.to_ascii_lowercase()))
    } else if trimmed.len() >= 5
        && trimmed.starts_with('D')
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && trimmed.bytes().any(|b| b.is_ascii_digit())
    {
        bail!(
            "invalid Slack channel {trimmed:?}; use --events dm for direct messages instead of a DM ID"
        );
    } else if trimmed.len() >= 5
        && (trimmed.starts_with('C') || trimmed.starts_with('G'))
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && trimmed.bytes().any(|b| b.is_ascii_digit())
    {
        Ok(trimmed.to_owned())
    } else if trimmed.len() <= 80
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        Ok(format!("#{}", trimmed.to_ascii_lowercase()))
    } else {
        bail!(
            "invalid Slack channel {trimmed:?}; use a channel name like #general or channel ID like C0123ABC"
        );
    }
}

fn parse_watcher_channels(raw: &str) -> anyhow::Result<Vec<String>> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim().trim_matches(|c| matches!(c, '"' | '\'')).trim();
        if trimmed.is_empty() {
            continue;
        }
        let canonical = parse_single_watcher_channel(trimmed)?;
        if !out
            .iter()
            .any(|e: &String| e.eq_ignore_ascii_case(&canonical))
        {
            out.push(canonical);
        }
        if out.len() > 20 {
            bail!("at most 20 channels can be configured per watcher");
        }
    }
    Ok(out)
}

fn parse_watcher_source(raw: &str) -> anyhow::Result<WatcherSource> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "webhook" => Ok(WatcherSource::Webhook),
        "github" => Ok(WatcherSource::Github),
        "sentry" => Ok(WatcherSource::Sentry),
        "slack" => Ok(WatcherSource::Slack),
        other => bail!("unknown watcher source {other:?}; use webhook, github, sentry or slack"),
    }
}

fn parse_watcher_routing(raw: &str) -> anyhow::Result<WatcherRouting> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "notify_chief_if_actionable" | "if_actionable" | "actionable" => {
            Ok(WatcherRouting::NotifyChiefIfActionable)
        }
        "always_notify_chief" | "always" => Ok(WatcherRouting::AlwaysNotifyChief),
        "dispatch_to_project" | "dispatch" => Ok(WatcherRouting::DispatchToProject),
        "notify_bot" | "bot" => Ok(WatcherRouting::NotifyBot),
        other => bail!(
            "unknown watcher route {other:?}; use notify_bot, notify_chief_if_actionable, always_notify_chief or dispatch_to_project"
        ),
    }
}

fn parse_toggle_state(raw: &str) -> anyhow::Result<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "on" | "enable" | "enabled" | "true" => Ok(true),
        "off" | "disable" | "disabled" | "pause" | "paused" | "false" => Ok(false),
        other => bail!("unknown toggle state {other:?}; use on or off"),
    }
}

fn find_watcher<'a>(state: &'a WorkspaceState, wanted: &str) -> anyhow::Result<&'a Watcher> {
    let watchers = &state.connectors.watchers;
    watchers
        .iter()
        .find(|w| w.id == wanted)
        .or_else(|| {
            watchers
                .iter()
                .find(|w| w.name.eq_ignore_ascii_case(wanted))
        })
        .with_context(|| format!("there is no watcher {wanted}; see mh watcher list"))
}

fn watcher_source_name(source: WatcherSource) -> &'static str {
    match source {
        WatcherSource::Webhook => "webhook",
        WatcherSource::Github => "github",
        WatcherSource::Sentry => "sentry",
        WatcherSource::Slack => "slack",
    }
}

fn watcher_status_name(status: WatcherStatus) -> &'static str {
    match status {
        WatcherStatus::Idle => "idle",
        WatcherStatus::Debouncing => "debouncing",
        WatcherStatus::Evaluating => "evaluating",
        WatcherStatus::Dismissed => "dismissed",
        WatcherStatus::Escalated => "escalated",
        WatcherStatus::Error => "error",
    }
}

fn watcher_routing_name(routing: WatcherRouting) -> &'static str {
    match routing {
        WatcherRouting::NotifyChiefIfActionable => "notify_chief_if_actionable",
        WatcherRouting::AlwaysNotifyChief => "always_notify_chief",
        WatcherRouting::DispatchToProject => "dispatch_to_project",
        WatcherRouting::NotifyBot => "notify_bot",
    }
}

fn format_watcher(watcher: &Watcher) -> String {
    let enabled = if watcher.enabled { "enabled" } else { "paused" };
    let source = watcher_source_name(watcher.source);
    let status = watcher_status_name(watcher.status);
    let routing = watcher_routing_name(watcher.routing);
    let poll = if watcher.poll_secs == 0 {
        "poll:off".to_owned()
    } else {
        format!("poll:{}s", watcher.poll_secs)
    };
    let mut parts = vec![
        watcher.id.clone(),
        watcher.name.clone(),
        enabled.to_owned(),
        source.to_owned(),
        status.to_owned(),
        format!("{}s", watcher.debounce_secs),
        poll,
    ];
    if !watcher.provider.is_empty() || !watcher.model.is_empty() {
        let mut target = if watcher.model.is_empty() {
            watcher.provider.clone()
        } else if watcher.provider.is_empty() {
            watcher.model.clone()
        } else {
            format!("{}/{}", watcher.provider, watcher.model)
        };
        if !watcher.effort.is_empty() {
            target.push_str(&format!(" ({})", watcher.effort));
        }
        parts.push(target);
    }
    parts.push(format!("route:{routing}"));
    if !watcher.update_active_agents {
        parts.push("active_agents:off".to_owned());
    }
    if let Some(agent_id) = watcher.routed_agent.as_deref().filter(|a| !a.is_empty()) {
        parts.push(format!("routed_agent:{agent_id}"));
    }
    if let Some(project) = watcher.target_project.as_deref().filter(|p| !p.is_empty()) {
        parts.push(format!("project:#{project}"));
    }
    if !watcher.events.is_empty() {
        parts.push(format!("events:{}", watcher.events.join(",")));
    }
    if !watcher.channels.is_empty() {
        parts.push(format!("channels:{}", watcher.channels.join(",")));
    } else if watcher.source == WatcherSource::Slack
        && watcher
            .events
            .iter()
            .any(|e| e == connectors::SLACK_EVENT_CHANNEL_MESSAGES)
        && !filter_has_channel_selector(&watcher.filter)
    {
        parts.push("channels:all".to_owned());
    }
    if !watcher.filter.is_empty() {
        parts.push(format!("filter:{}", watcher.filter));
    }
    let instructions = watcher.instructions.trim();
    if !instructions.is_empty() {
        let flat: String = instructions
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let preview = if flat.chars().count() > 80 {
            let head: String = flat.chars().take(77).collect();
            format!("{head}...")
        } else {
            flat
        };
        parts.push(format!("instructions:{preview}"));
    }
    parts.push(if watcher.has_secret {
        "secret:set".to_owned()
    } else {
        "secret:none".to_owned()
    });
    parts.join("  ")
}

fn format_watchers(watchers: &[Watcher]) -> String {
    if watchers.is_empty() {
        return "No watchers configured yet. Create one with `mh watcher save` or Settings > Connectors > Watchers.".to_owned();
    }
    watchers
        .iter()
        .map(format_watcher)
        .collect::<Vec<_>>()
        .join("\n")
}

fn format_watcher_detail(state: &WorkspaceState, watcher: &Watcher) -> String {
    let mut lines = vec![
        format!("id: {}", watcher.id),
        format!("name: {}", watcher.name),
        format!(
            "enabled: {}",
            if watcher.enabled { "true" } else { "false" }
        ),
        format!("source: {}", watcher_source_name(watcher.source)),
        format!("connector: {}", watcher.connector),
        format!("status: {}", watcher_status_name(watcher.status)),
        format!("routing: {}", watcher_routing_name(watcher.routing)),
        format!(
            "update_active_agents: {}",
            if watcher.update_active_agents {
                "on"
            } else {
                "off"
            }
        ),
        format!("debounce: {}s", watcher.debounce_secs),
        format!(
            "poll: {}",
            if watcher.poll_secs == 0 {
                "off".to_owned()
            } else {
                format!("{}s", watcher.poll_secs)
            }
        ),
    ];
    if !watcher.provider.is_empty() || !watcher.model.is_empty() {
        let mut target = if watcher.model.is_empty() {
            watcher.provider.clone()
        } else if watcher.provider.is_empty() {
            watcher.model.clone()
        } else {
            format!("{}/{}", watcher.provider, watcher.model)
        };
        if !watcher.effort.is_empty() {
            target.push_str(&format!(" ({})", watcher.effort));
        }
        lines.push(format!("triage: {target}"));
    }
    if let Some(project) = watcher.target_project.as_deref().filter(|p| !p.is_empty()) {
        lines.push(format!("project: #{project}"));
    }
    if !watcher.events.is_empty() {
        lines.push(format!("events: {}", watcher.events.join(", ")));
    }
    if !watcher.channels.is_empty() {
        lines.push(format!("channels: {}", watcher.channels.join(", ")));
    }
    if !watcher.filter.is_empty() {
        lines.push(format!("filter: {}", watcher.filter));
    }
    if let Some(dest) = watcher.escalated_to.as_deref().filter(|d| !d.is_empty()) {
        lines.push(format!("escalated_to: #{dest}"));
    }
    if let Some(agent_id) = watcher.routed_agent.as_deref().filter(|a| !a.is_empty()) {
        let label = state
            .agents
            .agents
            .iter()
            .find(|a| a.id == agent_id)
            .map(|a| format!("{} ({})", a.name, a.id))
            .unwrap_or_else(|| agent_id.to_owned());
        lines.push(format!("routed_agent: {label}"));
    }
    if let Some(summary) = watcher.last_summary.as_deref().filter(|s| !s.is_empty()) {
        lines.push(format!("last_summary: {summary}"));
    }
    if !watcher.instructions.trim().is_empty() {
        lines.push(format!("instructions: {}", watcher.instructions.trim()));
    }
    lines.push(format!(
        "secret: {}",
        if watcher.has_secret { "set" } else { "none" }
    ));

    if watcher.update_active_agents {
        let target_project = watcher
            .target_project
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| p.trim_start_matches('#'));
        let mut candidates: Vec<&Agent> = state
            .agents
            .agents
            .iter()
            .filter(|a| {
                !a.is_bot()
                    && a.parent.is_none()
                    && !a.archived
                    && matches!(a.status, Status::Planning | Status::Running)
                    && target_project.is_none_or(|target| {
                        let resolved = find_project(&state.settings.projects, target)
                            .map(|p| p.id.as_str())
                            .unwrap_or(target);
                        a.folder.eq_ignore_ascii_case(resolved)
                            || a.folder.eq_ignore_ascii_case(target)
                    })
            })
            .collect();
        candidates.sort_by(|a, b| {
            b.started_at
                .cmp(&a.started_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        if candidates.is_empty() {
            lines.push("active_candidates: none".to_owned());
        } else {
            let total = candidates.len();
            lines.push(format!("active_candidates ({total}):"));
            for agent in candidates.into_iter().take(20) {
                let st = match agent.status {
                    Status::Planning => "planning",
                    Status::Running => "running",
                    _ => "active",
                };
                let title = agent.task.lines().next().unwrap_or("").trim();
                lines.push(format!(
                    "  {}  {}  #{}  {}  {}",
                    agent.id, agent.name, agent.folder, st, title
                ));
            }
            if total > 20 {
                lines.push(format!("  ... and {} more", total - 20));
            }
        }
    } else {
        lines.push("active_candidates: disabled".to_owned());
    }

    lines.join("\n")
}

pub fn added_connector<'a>(
    state: &'a WorkspaceState,
    before: &[String],
    name: &str,
) -> Option<&'a Server> {
    let fresh: Vec<_> = state
        .connectors
        .servers
        .iter()
        .filter(|s| !before.contains(&s.id))
        .collect();
    fresh
        .iter()
        .copied()
        .find(|s| s.name.eq_ignore_ascii_case(name))
        .or_else(|| fresh.first().copied())
}

fn full_state(state: &WorkspaceState, now: i64) -> String {
    let mut sections = Vec::new();
    sections.push(format!(
        "Projects ({}):\n{}",
        state.settings.projects.len(),
        projects(state)
    ));
    sections.push(format!(
        "Deployed agents:\n{}",
        status(state, now, true, false)
    ));
    let bot_groups: Vec<_> = state.agents.bot_groups().collect();
    let groups = if bot_groups.is_empty() {
        "none".to_owned()
    } else {
        bot_groups
            .iter()
            .map(|g| {
                format!(
                    "{} ({}, {} members, chief {})",
                    g.name,
                    g.id,
                    g.members.len(),
                    g.chief.as_deref().unwrap_or("none")
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    sections.push(format!("Groups ({}): {groups}", bot_groups.len()));
    let bots_list: Vec<&Agent> = state.agents.bots().collect();
    let bots = if bots_list.is_empty() {
        "none".to_owned()
    } else {
        bots_list
            .iter()
            .map(|b| {
                let paused = if b.is_bot_paused() { ", paused" } else { "" };
                format!(
                    "{} ({}, #{}, {}{paused})",
                    b.name, b.id, b.folder, b.provider
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    sections.push(format!("Bots ({}): {bots}", bots_list.len()));
    let tasks = if state.agents.scheduled_tasks.is_empty() {
        "none".to_owned()
    } else {
        state
            .agents
            .scheduled_tasks
            .iter()
            .map(|t| {
                let st = if t.enabled { "active" } else { "paused" };
                format!("{} ({}, {st})", t.name, t.id)
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    sections.push(format!(
        "Recurring tasks ({}): {tasks}",
        state.agents.scheduled_tasks.len()
    ));
    let journeys = if state.journeys.journeys.is_empty() {
        "none".to_owned()
    } else {
        state
            .journeys
            .journeys
            .iter()
            .map(|j| format!("{} ({})", j.id, j.title))
            .collect::<Vec<_>>()
            .join(", ")
    };
    sections.push(format!(
        "Journeys ({}): {journeys}",
        state.journeys.journeys.len()
    ));
    let watchers = if state.connectors.watchers.is_empty() {
        "none".to_owned()
    } else {
        state
            .connectors
            .watchers
            .iter()
            .map(|w| {
                let enabled = if w.enabled { "enabled" } else { "paused" };
                format!(
                    "{} ({}, {}, {})",
                    w.name,
                    w.id,
                    enabled,
                    watcher_status_name(w.status)
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    sections.push(format!(
        "Watchers ({}): {watchers}",
        state.connectors.watchers.len()
    ));
    sections.push(format!("Providers:\n{}", format_providers(state)));
    sections.join("\n\n")
}

fn journey(verb: JourneyVerb, state: &WorkspaceState) -> anyhow::Result<Plan> {
    let (command, done) = match verb {
        JourneyVerb::List => {
            if state.journeys.journeys.is_empty() {
                return Ok(Plan::Print("There are no journeys.".into()));
            }
            let out = state
                .journeys
                .journeys
                .iter()
                .map(|j| format!("{}  {}  ({} screens)", j.id, j.title, j.screens.len()))
                .collect::<Vec<_>>()
                .join("\n");
            return Ok(Plan::Print(out));
        }
        JourneyVerb::Remove { id } => (
            journeys::Command::Remove { journey: id },
            "Journey removed.",
        ),
        JourneyVerb::Publish { id, file } => return Ok(Plan::Publish { id, file }),
        JourneyVerb::Comments { id, all } => {
            return comments(&state.journeys, &id, all).map(Plan::Print);
        }
        JourneyVerb::Reply { id, comment, text } => (
            journeys::Command::Reply {
                journey: id,
                comment,
                body: text,
            },
            "Reply published. The owner sees it below the comment.",
        ),
        JourneyVerb::Resolve { id, comment } => (
            journeys::Command::Resolve {
                journey: id,
                comment,
            },
            "Comment resolved.",
        ),
        JourneyVerb::Reopen { id, comment } => (
            journeys::Command::Reopen {
                journey: id,
                comment,
            },
            "Comment reopened.",
        ),
        JourneyVerb::SendComments { id } => (
            journeys::Command::SendComments { journey: id },
            "Journey comments sent.",
        ),
    };
    Ok(Plan::Send {
        command: AnyCommand::Journeys(command),
        done: done.to_owned(),
    })
}

fn open_gate(agent: String, gate: GateArgs) -> Command {
    let facts =
        |texts: Vec<String>, warn| texts.into_iter().map(move |text| GateFact { text, warn });
    Command::OpenGate(Box::new(GateRequest {
        agent,
        title: gate.title,
        summary: gate.summary,
        facts: facts(gate.fact, false)
            .chain(facts(gate.warn, true))
            .collect(),
        paths: gate.path,
    }))
}

fn attach(agent: String, evidence: EvidenceArgs) -> anyhow::Result<Command> {
    let shot = |file: &Path, label, caption| -> anyhow::Result<ShotFile> {
        let file: PathBuf = file
            .canonicalize()
            .with_context(|| format!("{} does not exist", file.display()))?;
        Ok(ShotFile {
            file: file.display().to_string(),
            label,
            caption,
        })
    };
    Ok(Command::AttachEvidence(Box::new(EvidenceRequest {
        agent,
        title: evidence.title,
        summary: evidence.summary,
        before: evidence
            .before
            .map(|file| shot(&file, evidence.before_label, evidence.before_caption))
            .transpose()?,
        after: shot(
            &evidence.after,
            evidence.after_label,
            evidence.after_caption,
        )?,
        notes: evidence.note,
    })))
}

fn named<'a>(state: &'a WorkspaceState, wanted: &str) -> anyhow::Result<&'a Agent> {
    let agents = &state.agents.agents;
    agents
        .iter()
        .find(|agent| agent.id == wanted)
        .or_else(|| {
            agents
                .iter()
                .find(|agent| agent.name.to_lowercase() == wanted.to_lowercase())
        })
        .with_context(|| format!("there is no agent {wanted}"))
}

fn member_id(state: &WorkspaceState, wanted: &str) -> String {
    if let Some(bot) = state
        .agents
        .bots()
        .find(|bot| bot.id == wanted)
        .or_else(|| {
            state
                .agents
                .bots()
                .find(|bot| bot.name.eq_ignore_ascii_case(wanted))
        })
    {
        return bot.id.clone();
    }
    let agents = &state.agents.agents;
    agents
        .iter()
        .find(|agent| agent.id == wanted)
        .or_else(|| {
            agents
                .iter()
                .find(|agent| agent.name.eq_ignore_ascii_case(wanted))
        })
        .map_or_else(|| wanted.to_owned(), |agent| agent.id.clone())
}

fn answer(agent: &Agent) -> String {
    match agent.answer.as_str() {
        "" => format!("{} has not answered yet.", agent.name),
        answer => answer.to_owned(),
    }
}

fn decided<'a>(
    state: &'a WorkspaceState,
    wanted: &str,
    gate: Option<&str>,
) -> anyhow::Result<&'a Agent> {
    let agent = named(state, wanted)?;
    if let (Some(Inspector::Gate(open)), None) = (&agent.inspector, gate) {
        bail!(
            "{} has \"{}\" open. If that is the one the owner decided on, repeat with --gate {}",
            agent.name,
            open.title,
            open.id
        );
    }
    Ok(agent)
}

fn project<'a>(state: &'a WorkspaceState, folder: &str) -> anyhow::Result<&'a Project> {
    find_project(&state.settings.projects, folder)
        .with_context(|| format!("there is no folder {folder}; see mh projects"))
}

fn projects(state: &WorkspaceState) -> String {
    let projects = &state.settings.projects;
    if projects.is_empty() {
        return "There are no project folders. The owner adds them in Settings > Projects."
            .to_owned();
    }
    let line = |p: &Project| format!("#{}  {}  {}", p.id, p.name, p.path);
    projects.iter().map(line).collect::<Vec<_>>().join("\n")
}

fn status(state: &WorkspaceState, now: i64, all: bool, finished_only: bool) -> String {
    let agents = &state.agents;
    if agents.agents.is_empty() {
        return "There are no deployed agents.".to_owned();
    }
    let finished_count = agents
        .top_level()
        .filter(|a| !a.is_active_in_panel())
        .count();
    let mut lines = Vec::new();
    for agent in agents.top_level() {
        let active = agent.is_active_in_panel();
        let include = if finished_only {
            !active
        } else if all {
            true
        } else {
            active
        };
        if !include {
            continue;
        }
        lines.push(row(agent, now));
        for nested in agents.subagents(&agent.id) {
            lines.push(format!("  {}", row(nested, now)));
        }
    }
    if lines.is_empty() {
        if finished_only {
            return "There are no finished agents.".to_owned();
        }
        return format!(
            "No active deployed agents. ({finished_count} finished persisted; use `mh status --all` or `mh status --finished` to list, `mh resume NAME [text]` to recover/resume)"
        );
    }
    if !all && !finished_only && finished_count > 0 {
        lines.push(format!(
            "\n({finished_count} finished agent(s) persisted; use `mh status --all` or `mh status --finished` to list, `mh resume NAME [text]` to recover/resume)"
        ));
    }
    lines.join("\n")
}

fn row(agent: &Agent, now: i64) -> String {
    let status = match agent.status {
        Status::Planning => "planning",
        Status::Running => "running",
        Status::Gate => "gate",
        Status::Done => "done",
        Status::Failed => "failed",
    };
    let took = elapsed(agent.finished_at.unwrap_or(now) - agent.started_at);
    let mut parts = vec![
        agent.name.clone(),
        format!("#{}", agent.folder),
        status.to_owned(),
        took,
    ];
    if !agent.output.is_empty() {
        parts.push(agent.output.clone());
    }
    if let Some(gate) = agent.gate_id() {
        parts.push(format!("--gate {gate}"));
    }
    let task = agent.task.lines().next().unwrap_or("");
    parts.push(task.chars().take(80).collect());
    parts.join("  ")
}

fn format_activity_cli(activity: &mh_protocol::chat::ChiefActivity) -> String {
    use mh_protocol::chat::ActivityKind;
    let verb = match activity.kind {
        ActivityKind::Thinking => "thinking",
        ActivityKind::Reading => "reading",
        ActivityKind::Editing => "editing",
        ActivityKind::Searching => "searching",
        ActivityKind::Running => "running",
        ActivityKind::Browsing => "browsing",
        ActivityKind::Delegating => "delegating",
        ActivityKind::Replying => "replying",
    };
    match activity.target.as_deref().filter(|t| !t.trim().is_empty()) {
        Some(target) => format!("{verb} {target}"),
        None => verb.to_owned(),
    }
}

pub fn format_chat_history(
    page: &mh_protocol::history::HistoryPage<mh_protocol::chat::Message>,
) -> String {
    if page.messages.is_empty() {
        return if page.total > 0 {
            "No older messages before that cursor.".to_owned()
        } else {
            "No messages in Chief chat yet.".to_owned()
        };
    }
    let mut lines = Vec::with_capacity(page.messages.len() + 1);
    if page.has_more
        && let Some(first) = page.messages.first()
    {
        let older = (page.total as usize).saturating_sub(page.messages.len());
        lines.push(format!(
            "({older} older messages; use --before {} or --all)",
            first.id
        ));
    }
    for m in &page.messages {
        let who = match m.role {
            mh_protocol::chat::Role::Owner => "owner",
            mh_protocol::chat::Role::Chief => "chief",
        };
        lines.push(format_chat_line(who, &m.text, &m.attachments));
    }
    lines.join("\n")
}

pub fn format_agent_history(
    name: &str,
    page: &mh_protocol::history::HistoryPage<mh_protocol::agents::AgentMessage>,
) -> String {
    if page.messages.is_empty() {
        return if page.total > 0 {
            "No older messages before that cursor.".to_owned()
        } else {
            format!("No messages with {name} yet.")
        };
    }
    let mut lines = Vec::with_capacity(page.messages.len() + 1);
    if page.has_more
        && let Some(first) = page.messages.first()
    {
        let older = (page.total as usize).saturating_sub(page.messages.len());
        lines.push(format!(
            "({older} older messages; use --before {} or --all)",
            first.id
        ));
    }
    for m in &page.messages {
        if let Some(rn) = &m.scheduled_run {
            lines.push(format!("[scheduled: {} ({:?})]", rn.task_name, rn.status));
        } else if let Some(ac) = &m.agent_completion {
            let status = match ac.status {
                mh_protocol::agents::RunStatus::Done => "done",
                mh_protocol::agents::RunStatus::Failed => "failed",
                mh_protocol::agents::RunStatus::Running => "running",
            };
            let mut meta = vec![ac.agent_id.clone()];
            if !ac.folder.trim().is_empty() {
                meta.push(format!("#{}", ac.folder.trim()));
            }
            meta.push(status.to_owned());
            if let Some(ms) = ac.duration_ms {
                let secs = ms / 1000;
                let dur = if secs == 0 {
                    "<1s".to_owned()
                } else if secs >= 3600 {
                    format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60)
                } else {
                    elapsed(ms as i64)
                };
                meta.push(dur);
            }
            if let Some(pr) = ac.pr_number {
                meta.push(format!("PR #{pr}"));
            }
            let task_line = ac
                .task
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or("");
            let summary_clean: String = ac.summary.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut tail = String::new();
            if !task_line.is_empty() {
                tail.push_str(" — ");
                tail.push_str(task_line);
            }
            if !summary_clean.is_empty() {
                if tail.is_empty() {
                    tail.push_str(" — ");
                } else {
                    tail.push_str(" | ");
                }
                tail.push_str(&summary_clean);
            }
            lines.push(format!(
                "[agent finished: {} ({}){}]",
                ac.agent_name,
                meta.join(", "),
                tail
            ));
        } else {
            let who = match m.sender {
                mh_protocol::agents::AgentMessageSender::Owner => "owner",
                mh_protocol::agents::AgentMessageSender::Chief => "chief",
                mh_protocol::agents::AgentMessageSender::Agent => name,
            };
            lines.push(format_chat_line(who, &m.text, &m.attachments));
        }
    }
    lines.join("\n")
}

pub fn format_group_history(
    name: &str,
    page: &mh_protocol::history::HistoryPage<mh_protocol::agents::GroupMessage>,
) -> String {
    if page.messages.is_empty() {
        return if page.total > 0 {
            "No older messages before that cursor.".to_owned()
        } else {
            format!("Group {name} has no messages yet.")
        };
    }
    let mut lines = Vec::with_capacity(page.messages.len() + 1);
    if page.has_more
        && let Some(first) = page.messages.first()
    {
        let older = (page.total as usize).saturating_sub(page.messages.len());
        lines.push(format!(
            "({older} older messages; use --before {} or --all)",
            first.id
        ));
    }
    for m in &page.messages {
        let who = match &m.sender {
            mh_protocol::agents::GroupSender::Owner => "Owner",
            mh_protocol::agents::GroupSender::Chief => "Chief",
            mh_protocol::agents::GroupSender::Agent { name, .. } => name.as_str(),
        };
        lines.push(format_chat_line(who, &m.text, &m.attachments));
    }
    lines.join("\n")
}

pub fn format_agent_diff(name: &str, diff: &mh_protocol::history::AgentDiffResponse) -> String {
    if diff.files.is_empty() {
        return format!("{name} has no diff files ({}).", diff.kind);
    }
    let mut out = Vec::new();
    out.push(format!(
        "{name} {} diff ({} files{})",
        diff.kind,
        diff.files.len(),
        if diff.truncated { ", truncated" } else { "" }
    ));
    for file in &diff.files {
        out.push(format!(
            "--- {} (+{} -{}) ---",
            file.path, file.additions, file.deletions
        ));
        for line in &file.lines {
            let prefix = match line.kind {
                mh_protocol::agents::LineKind::Add => "+",
                mh_protocol::agents::LineKind::Del => "-",
                mh_protocol::agents::LineKind::Context => " ",
                mh_protocol::agents::LineKind::Hunk => "",
            };
            out.push(format!("{prefix}{}", line.text));
        }
    }
    out.join("\n")
}

pub fn format_agent_activity(
    name: &str,
    activity: &mh_protocol::history::AgentActivityResponse,
    now: i64,
) -> String {
    let plural =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut out = Vec::new();
    out.push(format!(
        "{name} activity — {}, {}, {}",
        plural(activity.tool_calls.len(), "tool call", "tool calls"),
        plural(
            activity.thinking.len(),
            "thinking segment",
            "thinking segments"
        ),
        plural(activity.subagents_count as usize, "subagent", "subagents"),
    ));
    if !activity.thinking.is_empty() {
        out.push("Thinking:".to_owned());
        for seg in &activity.thinking {
            let dur = elapsed(seg.finished_at.unwrap_or(now) - seg.started_at);
            let state = if seg.active { "thinking" } else { "done" };
            let excerpt: String = seg
                .text
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(200)
                .collect();
            out.push(format!("  - [{state} {dur}] {excerpt}"));
        }
    }
    if !activity.tool_calls.is_empty() {
        out.push("Tool calls:".to_owned());
        for tc in &activity.tool_calls {
            let status = match tc.status {
                mh_protocol::history::ToolCallStatus::Running => "running",
                mh_protocol::history::ToolCallStatus::Done => "done",
                mh_protocol::history::ToolCallStatus::Failed => "failed",
            };
            let dur = elapsed(tc.finished_at.unwrap_or(now) - tc.started_at);
            let target = tc
                .target
                .as_deref()
                .or_else(|| tc.targets.first().map(String::as_str))
                .map(|t| format!(" ({t})"))
                .unwrap_or_default();
            let detail = tc
                .detail
                .as_deref()
                .map(|d| format!(" — {d}"))
                .unwrap_or_default();
            let output = if tc.status == mh_protocol::history::ToolCallStatus::Failed {
                tc.output
                    .as_deref()
                    .map(|o| {
                        let snippet: String = o
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .chars()
                            .take(140)
                            .collect();
                        format!(" [error: {snippet}]")
                    })
                    .unwrap_or_default()
            } else {
                String::new()
            };
            out.push(format!(
                "  - [{status} {dur}] {}{}{}{}",
                tc.title, target, detail, output
            ));
        }
    }
    out.join("\n")
}

fn subagents_list(
    state: &WorkspaceState,
    wanted: Option<&str>,
    chief_only: bool,
    now: i64,
) -> anyhow::Result<String> {
    let mut lines = Vec::new();
    let show_chief = chief_only || wanted.is_none();
    if show_chief {
        for sub in &state.chat.chief_subagents {
            let status = match sub.status {
                mh_protocol::chat::SubagentRunStatus::Running => "running",
                mh_protocol::chat::SubagentRunStatus::Done => "done",
                mh_protocol::chat::SubagentRunStatus::Failed => "failed",
            };
            let dur = elapsed(sub.finished_at.unwrap_or(now) - sub.started_at);
            let act = sub
                .activity
                .as_ref()
                .map(|a| format!("  {}", format_activity_cli(a)))
                .unwrap_or_default();
            lines.push(format!("chief  {}  {}  {}{}", sub.name, status, dur, act));
        }
    }
    if !chief_only {
        let parents: Vec<&Agent> = match wanted {
            Some(name) => vec![named(state, name)?],
            None => state
                .agents
                .agents
                .iter()
                .filter(|a| a.parent.is_none())
                .collect(),
        };
        for parent in parents {
            for sub in state.agents.subagents(&parent.id) {
                let status = match sub.status {
                    Status::Planning => "planning",
                    Status::Running => "running",
                    Status::Gate => "gate",
                    Status::Done => "done",
                    Status::Failed => "failed",
                };
                let dur = elapsed(sub.finished_at.unwrap_or(now) - sub.started_at);
                let act = sub
                    .activity
                    .as_ref()
                    .map(|a| format!("  {}", format_activity_cli(a)))
                    .unwrap_or_default();
                let task = sub.task.lines().next().unwrap_or("");
                lines.push(format!(
                    "{}  {}  {}  {}  {}{}",
                    parent.name, sub.name, status, dur, task, act
                ));
            }
        }
    }
    if lines.is_empty() {
        return Ok("No active or recorded subagents.".to_owned());
    }
    Ok(lines.join("\n"))
}

fn elapsed(ms: i64) -> String {
    let seconds = ms.max(0) / 1000;
    match seconds / 60 {
        0 => format!("{seconds}s"),
        minutes => format!("{minutes}m {:02}s", seconds % 60),
    }
}

fn entries(state: &WorkspaceState, folder: &str, store: Store) -> anyhow::Result<String> {
    let folder = &project(state, folder)?.id;
    let found: Vec<_> = state
        .learning
        .entries
        .iter()
        .filter(|entry| entry.store == store && entry.folder == *folder)
        .map(|entry| format!("- {}: {}", entry.category.id(), entry.text))
        .collect();
    Ok(if found.is_empty() {
        format!("#{folder} has no entries yet.")
    } else {
        found.join("\n")
    })
}

pub fn deployed<'a>(state: &'a WorkspaceState, before: &[String], task: &str) -> Option<&'a Agent> {
    let agents = state.agents.agents.iter();
    agents
        .filter(|agent| !before.contains(&agent.id))
        .find(|agent| {
            task.trim_start()
                .starts_with(agent.task.trim_end_matches("..."))
        })
}

fn classify_media_kind(name: &str, mime: &str) -> Option<&'static str> {
    let essence = mime
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if essence.starts_with("image/") && essence != "image/tiff" {
        return Some("image");
    }
    if essence.starts_with("video/") {
        return Some("video");
    }
    if essence.starts_with("audio/") {
        return Some("audio");
    }
    if essence == "application/pdf" {
        return Some("pdf");
    }
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "avif" | "heic" | "heif" => Some("image"),
        "mp4" | "webm" | "mov" | "m4v" | "mkv" | "avi" => Some("video"),
        "mp3" | "m4a" | "wav" | "ogg" | "flac" | "aac" => Some("audio"),
        "pdf" => Some("pdf"),
        _ => None,
    }
}

fn extract_file_urls(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i + 8 <= bytes.len() {
        if bytes[i..i + 7].eq_ignore_ascii_case(b"file://") {
            let mut end = i + 7;
            while end < bytes.len() {
                let ch = text[end..].chars().next().unwrap_or(' ');
                if ch.is_whitespace() || matches!(ch, ')' | ']' | '>' | '"' | '\'' | '`') {
                    break;
                }
                end += ch.len_utf8();
            }
            let raw = text[i..end].trim_end_matches(['.', ',', ';', ':', '!', '?']);
            let rest = raw
                .get(7..)
                .unwrap_or("")
                .strip_prefix("localhost")
                .unwrap_or(raw.get(7..).unwrap_or(""));
            let path_part = rest.split(['#', '?']).next().unwrap_or(rest);
            if path_part.starts_with('/') {
                let decoded = percent_encoding::percent_decode_str(path_part)
                    .decode_utf8_lossy()
                    .into_owned();
                if !out.contains(&decoded) {
                    out.push(decoded);
                }
            }
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

fn md_fence_open(line: &str) -> Option<(char, usize)> {
    let mut spaces = 0usize;
    for b in line.bytes() {
        if b == b' ' {
            spaces += 1;
            if spaces > 3 {
                return None;
            }
        } else if b == b'\t' {
            return None;
        } else {
            break;
        }
    }
    let rest = &line[spaces..];
    let ch = rest.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let count = rest.chars().take_while(|c| *c == ch).count();
    if count < 3 {
        return None;
    }
    if ch == '`' && rest[count..].contains('`') {
        return None;
    }
    Some((ch, count))
}

fn md_fence_close(line: &str, open: (char, usize)) -> bool {
    let mut spaces = 0usize;
    for b in line.bytes() {
        if b == b' ' {
            spaces += 1;
            if spaces > 3 {
                return false;
            }
        } else if b == b'\t' {
            return false;
        } else {
            break;
        }
    }
    let trimmed = line[spaces..].trim_end();
    trimmed.chars().count() >= open.1 && trimmed.chars().all(|c| c == open.0)
}

fn sanitize_tsv_field(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c == '\t' || c == '\r' || c == '\n' || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

fn is_valid_remote_image_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("https://") {
        r
    } else if let Some(r) = lower.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = authority.split(':').next().unwrap_or("");
    !host.is_empty()
}

fn extract_remote_markdown_images(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    for line in text.split('\n') {
        if let Some(open) = fence {
            if md_fence_close(line, open) {
                fence = None;
            }
            continue;
        }
        if let Some(open) = md_fence_open(line) {
            fence = Some(open);
            continue;
        }
        let lb = line.as_bytes();
        let mut i = 0usize;
        let mut in_code = 0usize;
        while i < lb.len() {
            if lb[i] == b'`' {
                let ticks = lb[i..].iter().take_while(|&&b| b == b'`').count();
                if in_code == 0 {
                    in_code = ticks;
                } else if in_code == ticks {
                    in_code = 0;
                }
                i += ticks;
                continue;
            }
            if in_code > 0 {
                i += 1;
                continue;
            }
            if lb[i] == b'!' && lb.get(i + 1) == Some(&b'[') {
                let mut j = i + 2;
                let mut depth = 0usize;
                let mut bracket_end = None;
                while j < lb.len() {
                    match lb[j] {
                        b'\\' => j += 2,
                        b'[' => {
                            depth += 1;
                            j += 1;
                        }
                        b']' => {
                            if depth == 0 {
                                bracket_end = Some(j);
                                break;
                            }
                            depth -= 1;
                            j += 1;
                        }
                        _ => j += 1,
                    }
                }
                if let Some(be) = bracket_end
                    && lb.get(be + 1) == Some(&b'(')
                {
                    let mut u_start = be + 2;
                    while u_start < lb.len() && lb[u_start].is_ascii_whitespace() {
                        u_start += 1;
                    }
                    let angle = lb.get(u_start) == Some(&b'<');
                    if angle {
                        u_start += 1;
                    }
                    let mut k = u_start;
                    let mut parens = 0usize;
                    let mut u_end = None;
                    while k < lb.len() {
                        let b = lb[k];
                        if angle {
                            if b == b'>' {
                                u_end = Some(k);
                                break;
                            }
                            k += 1;
                        } else if b == b'(' {
                            parens += 1;
                            k += 1;
                        } else if b == b')' {
                            if parens == 0 {
                                u_end = Some(k);
                                break;
                            }
                            parens -= 1;
                            k += 1;
                        } else if b.is_ascii_whitespace() {
                            u_end = Some(k);
                            break;
                        } else {
                            k += 1;
                        }
                    }
                    if let Some(ue) = u_end {
                        let mut close = if angle { ue + 1 } else { ue };
                        while close < lb.len() && lb[close] != b')' {
                            if lb[close] == b'\\' {
                                close += 2;
                                continue;
                            }
                            close += 1;
                        }
                        if lb.get(close) == Some(&b')') {
                            let raw_url = line[u_start..ue].trim();
                            if is_valid_remote_image_url(raw_url)
                                && !out.iter().any(|(_, existing)| existing == raw_url)
                            {
                                let alt = sanitize_tsv_field(&line[i + 2..be]);
                                let label = if !alt.is_empty()
                                    && !alt.to_ascii_lowercase().starts_with("http://")
                                    && !alt.to_ascii_lowercase().starts_with("https://")
                                {
                                    alt
                                } else {
                                    sanitize_tsv_field(
                                        raw_url
                                            .split(['?', '#'])
                                            .next()
                                            .unwrap_or(raw_url)
                                            .rsplit('/')
                                            .find(|s| !s.is_empty())
                                            .unwrap_or("image"),
                                    )
                                };
                                out.push((label, sanitize_tsv_field(raw_url)));
                            }
                            i = close + 1;
                            continue;
                        }
                    }
                }
            }
            i += 1;
        }
    }
    out
}

fn push_message_media(
    rows: &mut Vec<String>,
    scope: &str,
    msg_id: &str,
    text: &str,
    attachments: &[mh_protocol::chat::Attachment],
) {
    for a in attachments {
        let kind = classify_media_kind(&a.name, &a.mime).unwrap_or("file");
        rows.push(format!(
            "{scope}\t{msg_id}\tattachment\t{kind}\t{}\t{}\t{}B",
            a.name, a.path, a.size
        ));
    }
    for path in extract_file_urls(text) {
        let name = path.rsplit('/').next().unwrap_or(&path);
        if let Some(kind) = classify_media_kind(name, "") {
            rows.push(format!(
                "{scope}\t{msg_id}\tfile_url\t{kind}\t{name}\t{path}"
            ));
        }
    }
    for (name, url) in extract_remote_markdown_images(text) {
        rows.push(format!(
            "{scope}\t{msg_id}\tremote_image\timage\t{name}\t{url}"
        ));
    }
}

fn list_chat_media(state: &WorkspaceState, filter: Option<&str>) -> String {
    let filter = filter.map(str::trim).filter(|f| !f.is_empty());
    let mut rows = Vec::new();
    let include = |scope: &str| filter.is_none_or(|f| f.eq_ignore_ascii_case(scope));

    if include("chief") {
        for msg in &state.chat.messages {
            push_message_media(&mut rows, "chief", &msg.id, &msg.text, &msg.attachments);
        }
    }
    for group in state.agents.bot_groups() {
        let scope = format!("group:{}", group.id);
        if include(&scope) {
            for msg in &group.messages {
                push_message_media(&mut rows, &scope, &msg.id, &msg.text, &msg.attachments);
            }
        }
    }
    for agent in &state.agents.agents {
        let scope = format!("agent:{}", agent.id);
        if include(&scope) {
            for msg in &agent.messages {
                push_message_media(&mut rows, &scope, &msg.id, &msg.text, &msg.attachments);
            }
        }
    }
    if rows.is_empty() {
        return "No chat media found.".to_owned();
    }
    rows.join("\n")
}

#[cfg(test)]
mod tests {
    use clap::Parser;
    use mh_protocol::agents::{AgentAvatar, Gate};
    use mh_protocol::learning::{Category, Entry, EntryStatus};

    use super::*;
    use crate::args::Cli;

    fn state() -> WorkspaceState {
        let mut state = WorkspaceState::default();
        state.settings.projects.push(Project {
            id: "shield".to_owned(),
            name: "Shield".to_owned(),
            path: "~/code/shield".to_owned(),
            instructions: String::new(),
        });
        state.agents.agents.push(Agent {
            id: "nori-1".to_owned(),
            name: "Nori".to_owned(),
            folder: "shield".to_owned(),
            provider: "openai".to_owned(),
            model: None,
            effort: None,
            task: "RLS migration policies\nmore".to_owned(),
            status: Status::Gate,
            started_at: 0,
            finished_at: None,
            progress: None,
            output: "SQL review".to_owned(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: AgentAvatar {
                shape: "bean".to_owned(),
                color: "menta".to_owned(),
                expression: None,
            },
            inspector: Some(Inspector::Gate(Gate {
                id: "g-7".to_owned(),
                title: "Políticas RLS".to_owned(),
                summary: String::new(),
                facts: Vec::new(),
                files: Vec::new(),
                requested_at: 0,
                diff_omitted: false,
            })),
            profile_id: None,
            group: None,
            activity: None,
            plan: Vec::new(),
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
            archived: false,
            recovered: false,
            tool_count: 0,
            thinking_count: 0,
            activity_rev: 0,
            bot: None,
        });
        state.learning.entries.push(Entry {
            id: "e".to_owned(),
            store: Store::Memorias,
            folder: "shield".to_owned(),
            category: Category::AvoidedMistake,
            text: "Agregar política DELETE".to_owned(),
            agent: None,
            at: 0,
            status: EntryStatus::Saved,
        });
        state
    }

    fn run_in(state: &WorkspaceState, me: Option<&str>, args: &[&str]) -> anyhow::Result<Plan> {
        let cli = Cli::try_parse_from(std::iter::once(&"mh").chain(args))?;
        plan(cli.verb, state, me, 165_000)
    }

    fn run(me: Option<&str>, args: &[&str]) -> anyhow::Result<Plan> {
        run_in(&state(), me, args)
    }

    fn agents_command(plan: Plan) -> Command {
        match plan {
            Plan::Send {
                command: AnyCommand::Agents(command),
                ..
            }
            | Plan::Dispatch {
                command: AnyCommand::Agents(command),
                ..
            } => command,
            other => panic!("no command: {other:?}"),
        }
    }

    #[test]
    fn a_dispatch_carries_the_folder_the_task_and_who_asked() {
        let plan = run(
            Some("chief"),
            &["dispatch", "#shield", "arregla RLS", "--provider", "google"],
        );
        assert_eq!(
            agents_command(plan.unwrap()),
            Command::Dispatch {
                project: "shield".to_owned(),
                task: "arregla RLS".to_owned(),
                provider: Some("google".to_owned()),
                model: None,
                effort: None,
                agent_profile: None,
                name: None,
                avatar: None,
                parent: Some("chief".to_owned()),
            }
        );
    }

    #[test]
    fn a_dispatch_parses_optional_name_and_avatar_overrides() {
        let full = run(
            Some("chief"),
            &[
                "dispatch",
                "#shield",
                "Audit RLS policies",
                "--name",
                "  RLS   Audit ",
                "--avatar",
                "shield:teal:focused",
            ],
        );
        assert_eq!(
            agents_command(full.unwrap()),
            Command::Dispatch {
                project: "shield".to_owned(),
                task: "Audit RLS policies".to_owned(),
                provider: None,
                model: None,
                effort: None,
                agent_profile: None,
                name: Some("RLS Audit".to_owned()),
                avatar: Some(Box::new(AgentAvatar {
                    shape: "shield".to_owned(),
                    color: "#a3e0df".to_owned(),
                    expression: Some("focused".to_owned()),
                })),
                parent: Some("chief".to_owned()),
            }
        );

        let shape_only = run(
            Some("chief"),
            &["dispatch", "#shield", "Polish footer", "--avatar", "flower"],
        );
        assert_eq!(
            agents_command(shape_only.unwrap()),
            Command::Dispatch {
                project: "shield".to_owned(),
                task: "Polish footer".to_owned(),
                provider: None,
                model: None,
                effort: None,
                agent_profile: None,
                name: None,
                avatar: Some(Box::new(AgentAvatar {
                    shape: "flower".to_owned(),
                    color: String::new(),
                    expression: None,
                })),
                parent: Some("chief".to_owned()),
            }
        );

        let bad_shape = run(
            Some("chief"),
            &["dispatch", "#shield", "Test", "--avatar", "unknown-shape"],
        )
        .unwrap_err();
        assert!(bad_shape.to_string().contains("unknown avatar shape"));

        let bad_color = run(
            Some("chief"),
            &["dispatch", "#shield", "Test", "--avatar", "shield:magenta"],
        )
        .unwrap_err();
        assert!(bad_color.to_string().contains("unknown avatar color"));

        let bad_expr = run(
            Some("chief"),
            &[
                "dispatch",
                "#shield",
                "Test",
                "--avatar",
                "shield:#8fb3f5:laser",
            ],
        )
        .unwrap_err();
        assert!(bad_expr.to_string().contains("unknown avatar expression"));

        let empty_name = run(
            Some("chief"),
            &["dispatch", "#shield", "Test", "--name", "   "],
        )
        .unwrap_err();
        assert!(empty_name.to_string().contains("--name cannot be empty"));
    }

    #[test]
    fn a_dispatch_reads_raw_task_from_stdin_when_dash_is_passed() {
        let cli = Cli::try_parse_from(["mh", "dispatch", "#shield", "-"]).unwrap();
        let raw = "Run `swift test` on `ssh mac` and keep $HOME intact\n";
        let built = plan_with_io(
            cli.verb,
            &state(),
            Some("chief"),
            0,
            |_| None,
            || Ok(raw.to_owned()),
        )
        .unwrap();
        assert_eq!(
            agents_command(built),
            Command::Dispatch {
                project: "shield".to_owned(),
                task: raw.to_owned(),
                provider: None,
                model: None,
                effort: None,
                agent_profile: None,
                name: None,
                avatar: None,
                parent: Some("chief".to_owned()),
            }
        );

        let cli = Cli::try_parse_from(["mh", "dispatch", "#shield", "-"]).unwrap();
        let err = plan_with_io(
            cli.verb,
            &state(),
            Some("chief"),
            0,
            |_| None,
            || Ok("   \n".to_owned()),
        )
        .unwrap_err();
        assert!(err.to_string().contains("cannot be empty"), "{err}");
    }

    #[test]
    fn a_dispatch_to_an_unknown_folder_says_where_to_look() {
        for folder in ["#shild", "@shield"] {
            let refused = run(Some("chief"), &["dispatch", folder, "x"]).unwrap_err();
            assert!(refused.to_string().contains("mh projects"), "{refused}");
        }
    }

    #[test]
    fn deployed_agents_and_bots_can_dispatch() {
        let dispatched = run(Some("nori-1"), &["dispatch", "#shield", "subtask"]).unwrap();
        assert!(matches!(dispatched, Plan::Dispatch { .. }));

        let mut group_state = state();
        group_state.agents.groups.push(mh_protocol::agents::Group {
            id: "grp".to_owned(),
            name: "Grp".to_owned(),
            members: vec!["nori-1".to_owned()],
            chief: Some("nori-1".to_owned()),
            rules: String::new(),
            project: Some("shield".to_owned()),
            is_bot_group: false,
            notifications: true,
            pinned: false,
            created_at: 0,
            updated_at: 0,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
        });
        group_state.agents.agents[0].group = Some("grp".to_owned());
        assert!(
            run_in(
                &group_state,
                Some("nori-1"),
                &["dispatch", "#shield", "child"],
            )
            .is_ok()
        );
        assert!(run(None, &["dispatch", "#shield", "top-level"]).is_ok());
        assert!(run(Some("chief"), &["dispatch", "#shield", "top-level"]).is_ok());
    }

    #[test]
    fn saved_agent_subcommand_and_dispatch_flag_are_removed() {
        assert!(Cli::try_parse_from(["mh", "agent", "list"]).is_err());
        assert!(
            Cli::try_parse_from([
                "mh", "dispatch", "#shield", "fix bug", "--agent", "reviewer"
            ])
            .is_err()
        );
        let cmd = agents_command(run(Some("chief"), &["dispatch", "#shield", "fix bug"]).unwrap());
        assert!(matches!(
            cmd,
            Command::Dispatch {
                agent_profile: None,
                ..
            }
        ));

        let mut legacy = state();
        legacy
            .settings
            .agents
            .push(mh_protocol::settings::AgentProfile {
                id: "reviewer".into(),
                name: "Reviewer".into(),
                ..Default::default()
            });
        let Plan::Print(summary) = run_in(&legacy, Some("chief"), &["state"]).unwrap() else {
            panic!("expected state print");
        };
        assert!(!summary.contains("Saved agents"), "{summary}");
    }

    #[test]
    fn a_dispatch_names_its_own_agent_among_the_new_ones() {
        let mut state = state();
        let mut add = |id: &str, task: &str| {
            let agent = Agent {
                id: id.to_owned(),
                task: task.to_owned(),
                ..state.agents.agents[0].clone()
            };
            state.agents.agents.push(agent);
        };
        add("other-2", "another task");
        add("mine-3", "arregla RLS");
        let before = ["nori-1".to_owned()];
        assert_eq!(
            deployed(&state, &before, " arregla RLS\n").unwrap().id,
            "mine-3"
        );
        assert!(deployed(&state, &before, "RLS migration policies\nmore").is_none());
    }

    #[test]
    fn only_a_deployed_agent_reports() {
        for me in [None, Some("chief")] {
            for args in [&["pr"][..], &["report", "x"], &["gate", "x"]] {
                assert!(run(me, args).is_err(), "{me:?} {args:?}");
            }
        }
        let command = agents_command(run(Some("tito-1"), &["report", "--progress", "40"]).unwrap());
        assert_eq!(
            command,
            Command::Report {
                agent: "tito-1".to_owned(),
                progress: Some(40),
                output: None
            }
        );
        assert!(run(Some("tito-1"), &["report"]).is_err());
    }

    #[test]
    fn a_gate_keeps_plain_facts_and_warnings_apart() {
        let args = [
            "gate",
            "RLS",
            "--fact",
            "2 tablas",
            "--warn",
            "1 eliminada",
            "--path",
            "a.sql",
        ];
        let Command::OpenGate(gate) = agents_command(run(Some("nori-1"), &args).unwrap()) else {
            panic!("no gate");
        };
        let shown: Vec<_> = gate
            .facts
            .iter()
            .map(|f| (f.text.as_str(), f.warn))
            .collect();
        assert_eq!(shown, [("2 tablas", false), ("1 eliminada", true)]);
        assert_eq!(gate.paths, ["a.sql"]);
    }

    #[test]
    fn a_decision_needs_the_gate_the_owner_saw() {
        let refused = run(Some("chief"), &["approve", "nori"])
            .unwrap_err()
            .to_string();
        assert!(
            refused.contains("Políticas RLS") && refused.contains("--gate g-7"),
            "{refused}"
        );
        let approved = run(Some("chief"), &["approve", "nori", "--gate", "g-7"]).unwrap();
        assert_eq!(
            agents_command(approved),
            Command::ApproveGate {
                agent: "nori-1".to_owned(),
                gate: Some("g-7".to_owned())
            }
        );
        assert!(run(None, &["changes", "nobody", "x"]).is_err());
    }

    #[test]
    fn deployed_agents_are_not_blocked_from_decision_or_management_commands() {
        for args in [
            &["approve", "nori", "--gate", "g-7"][..],
            &["changes", "nori", "x", "--gate", "g-7"],
            &["stop", "nori"],
            &["dismiss", "nori"],
        ] {
            assert!(run(Some("nori-1"), args).is_ok(), "{args:?}");
            assert!(run(Some("chief"), args).is_ok() && run(None, args).is_ok());
        }
    }

    #[test]
    fn an_answer_is_read_whole() {
        let mut state = state();
        let read = |state: &WorkspaceState| {
            let cli = Cli::try_parse_from(["mh", "answer", "nori"]).unwrap();
            plan(cli.verb, state, Some("chief"), 0).unwrap()
        };
        let none = "Nori has not answered yet.".to_owned();
        assert_eq!(read(&state), Plan::Print(none));
        let whole = "| a | b |\n".repeat(200);
        state.agents.agents[0].answer.clone_from(&whole);
        assert_eq!(read(&state), Plan::Print(whole));
        assert!(run(None, &["answer", "nobody"]).is_err());
    }

    #[test]
    fn the_lists_are_short_and_readable() {
        let shown = |args: &[&str]| match run(None, args).unwrap() {
            Plan::Print(text) => text,
            other => panic!("{other:?}"),
        };
        assert_eq!(shown(&["projects"]), "#shield  Shield  ~/code/shield");
        assert_eq!(
            shown(&["status"]),
            "Nori  #shield  gate  2m 45s  SQL review  --gate g-7  RLS migration policies"
        );
        assert_eq!(
            shown(&["memories", "#shield"]),
            "- avoided_mistake: Agregar política DELETE"
        );
        assert_eq!(shown(&["wiki", "Shield"]), "#shield has no entries yet.");
        assert!(run(None, &["memories", "#shild"]).is_err());
        assert_eq!(
            run(
                None,
                &[
                    "memory",
                    "add",
                    "#shield",
                    "Keep RLS strict",
                    "--category",
                    "decision",
                ]
            )
            .unwrap(),
            Plan::Send {
                command: AnyCommand::Learning(learning::Command::Add {
                    store: Store::Memorias,
                    folder: "shield".into(),
                    category: Category::Decision,
                    text: "Keep RLS strict".into(),
                }),
                done: "Memory saved.".into(),
            }
        );
        assert_eq!(
            run(None, &["wiki", "add", "#shield", "Feed path"]).unwrap(),
            Plan::Send {
                command: AnyCommand::Learning(learning::Command::Add {
                    store: Store::Wiki,
                    folder: "shield".into(),
                    category: Category::Lesson,
                    text: "Feed path".into(),
                }),
                done: "Wiki entry saved.".into(),
            }
        );
        assert!(
            run(
                None,
                &["memory", "add", "#shield", "x", "--category", "bad"]
            )
            .is_err()
        );
    }

    #[test]
    fn a_reply_and_a_resolve_name_the_journey_and_the_comment() {
        for me in [None, Some("chief"), Some("tito-1")] {
            let sent = |args: &[&str]| match run(me, args).unwrap() {
                Plan::Send {
                    command: AnyCommand::Journeys(command),
                    ..
                } => command,
                other => panic!("no command: {other:?}"),
            };
            assert_eq!(
                sent(&["journey", "reply", "sign-in", "c-1", "Done"]),
                journeys::Command::Reply {
                    journey: "sign-in".to_owned(),
                    comment: "c-1".to_owned(),
                    body: "Done".to_owned(),
                }
            );
            assert_eq!(
                sent(&["journey", "resolve", "sign-in", "c-1"]),
                journeys::Command::Resolve {
                    journey: "sign-in".to_owned(),
                    comment: "c-1".to_owned(),
                }
            );
        }
    }

    #[test]
    fn evidence_must_exist_and_travels_with_an_absolute_path() {
        assert!(
            run(
                Some("tito-1"),
                &["evidence", "x", "--after", "/nonexistent.png"]
            )
            .is_err()
        );
        let Command::AttachEvidence(evidence) = agents_command(
            run(Some("tito-1"), &["evidence", "x", "--after", "Cargo.toml"]).unwrap(),
        ) else {
            panic!("no evidence");
        };
        assert!(Path::new(&evidence.after.file).is_absolute());
    }

    #[test]
    fn saving_a_group_always_creates_bot_group_and_preserves_chief() {
        let without_chief = agents_command(
            run(
                None,
                &["group", "save", "Mango Harness", "--member", "Nori"],
            )
            .unwrap(),
        );
        assert_eq!(
            without_chief,
            Command::UpsertGroup {
                id: None,
                name: "Mango Harness".to_owned(),
                members: vec!["nori-1".to_owned()],
                chief: None,
                rules: None,
                project: None,
                is_bot_group: true,
                notifications: None,
            }
        );
        let created = agents_command(
            run(
                None,
                &[
                    "group",
                    "save",
                    "Mango Harness",
                    "--chief",
                    "Nori",
                    "--member",
                    "Nori",
                    "--member",
                    "builder",
                ],
            )
            .unwrap(),
        );
        assert_eq!(
            created,
            Command::UpsertGroup {
                id: None,
                name: "Mango Harness".to_owned(),
                members: vec!["nori-1".to_owned(), "builder".to_owned()],
                chief: Some("nori-1".to_owned()),
                rules: None,
                project: None,
                is_bot_group: true,
                notifications: None,
            }
        );
        let mut state = state();
        state.agents.groups.push(mh_protocol::agents::Group {
            id: "mango".to_owned(),
            name: "Mango Harness".to_owned(),
            members: vec!["nori-1".to_owned(), "builder".to_owned()],
            chief: Some("nori-1".to_owned()),
            rules: String::new(),
            project: None,
            is_bot_group: true,
            notifications: true,
            pinned: false,
            created_at: 0,
            updated_at: 0,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
        });
        state.agents.groups.push(mh_protocol::agents::Group {
            id: "legacy-deployed".to_owned(),
            name: "Legacy Deployed".to_owned(),
            members: vec!["nori-1".to_owned()],
            chief: Some("nori-1".to_owned()),
            rules: String::new(),
            project: None,
            is_bot_group: false,
            notifications: true,
            pinned: false,
            created_at: 0,
            updated_at: 0,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
        });
        let preserved = agents_command(
            run_in(
                &state,
                None,
                &[
                    "group",
                    "save",
                    "Mango Harness",
                    "--id",
                    "mango",
                    "--member",
                    "Nori",
                    "--member",
                    "builder",
                ],
            )
            .unwrap(),
        );
        assert_eq!(
            preserved,
            Command::UpsertGroup {
                id: Some("mango".to_owned()),
                name: "Mango Harness".to_owned(),
                members: vec!["nori-1".to_owned(), "builder".to_owned()],
                chief: Some("nori-1".to_owned()),
                rules: None,
                project: None,
                is_bot_group: true,
                notifications: None,
            }
        );
        let chief_dropped = agents_command(
            run_in(
                &state,
                None,
                &[
                    "group",
                    "save",
                    "Mango Harness",
                    "--id",
                    "mango",
                    "--member",
                    "builder",
                ],
            )
            .unwrap(),
        );
        assert_eq!(
            chief_dropped,
            Command::UpsertGroup {
                id: Some("mango".to_owned()),
                name: "Mango Harness".to_owned(),
                members: vec!["builder".to_owned()],
                chief: None,
                rules: None,
                project: None,
                is_bot_group: true,
                notifications: None,
            }
        );
        let shown = match run_in(&state, None, &["group", "list"]).unwrap() {
            Plan::Print(text) => text,
            other => panic!("{other:?}"),
        };
        assert!(shown.contains("chief: nori-1"), "{shown}");
        assert!(!shown.contains("Legacy Deployed"), "{shown}");
    }

    #[test]
    fn group_chiefs_bots_and_members_can_use_group_commands() {
        let mut state = state();
        state
            .agents
            .agents
            .iter_mut()
            .find(|a| a.id == "nori-1")
            .unwrap()
            .group = Some("mango".to_owned());
        state.agents.groups.push(mh_protocol::agents::Group {
            id: "mango".to_owned(),
            name: "Mango Harness".to_owned(),
            members: vec!["nori-1".to_owned(), "builder".to_owned()],
            chief: Some("nori-1".to_owned()),
            rules: String::new(),
            project: None,
            is_bot_group: true,
            notifications: true,
            pinned: false,
            created_at: 0,
            updated_at: 0,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
        });
        let sent =
            agents_command(run_in(&state, Some("nori-1"), &["send", "Nori", "hola"]).unwrap());
        assert_eq!(
            sent,
            Command::SendMessage {
                agent: "nori-1".to_owned(),
                text: "hola".to_owned(),
                attachments: Vec::new(),
                reply_to: None,
            }
        );
        let group_sent = agents_command(
            run_in(
                &state,
                Some("nori-1"),
                &["group", "send", "Mango Harness", "hola"],
            )
            .unwrap(),
        );
        assert_eq!(
            group_sent,
            Command::SendGroupMessage {
                group: "mango".to_owned(),
                text: "hola".to_owned(),
                attachments: Vec::new(),
                reply_to: None,
            }
        );
        assert!(matches!(
            run_in(
                &state,
                Some("nori-1"),
                &["group", "messages", "Mango Harness"]
            )
            .unwrap(),
            Plan::Print(_)
        ));
        assert!(
            run_in(
                &state,
                Some("nori-1"),
                &[
                    "group", "save", "Mango", "--id", "mango", "--chief", "Nori", "--member",
                    "Nori"
                ],
            )
            .is_ok()
        );
        assert!(run_in(&state, Some("builder"), &["send", "Nori", "hola"]).is_ok());

        // Bot supervisor (Nora) with agent.group = None in a bot group can list, read, and send.
        let mut bot_state = state;
        for (id, name) in [
            ("bot-nora", "Nora"),
            ("bot-teo", "Teo"),
            ("bot-pulso", "Pulso"),
            ("bot-enlace", "Enlace"),
        ] {
            let mut bot = bot_state.agents.agents[0].clone();
            bot.id = id.to_owned();
            bot.name = name.to_owned();
            bot.group = None;
            bot.bot = Some(mh_protocol::agents::BotConfig::default());
            bot_state.agents.agents.push(bot);
        }
        bot_state.agents.groups.push(mh_protocol::agents::Group {
            id: "nougat-contenido".to_owned(),
            name: "Nougat Contenido".to_owned(),
            members: vec![
                "bot-nora".to_owned(),
                "bot-teo".to_owned(),
                "bot-pulso".to_owned(),
                "bot-enlace".to_owned(),
            ],
            chief: Some("bot-nora".to_owned()),
            rules: String::new(),
            project: Some("shield".to_owned()),
            is_bot_group: true,
            notifications: true,
            pinned: false,
            created_at: 0,
            updated_at: 0,
            messages: vec![mh_protocol::agents::GroupMessage {
                id: "gm-1".to_owned(),
                sender: mh_protocol::agents::GroupSender::Owner,
                text: "Armen el plan semanal".to_owned(),
                at: 1,
                attachments: Vec::new(),
                error: None,
                scheduled_run: None,
                reply_to: None,
            }],
            total_messages: 0,
            has_more_messages: false,
        });
        assert!(matches!(
            run_in(&bot_state, Some("bot-nora"), &["group", "list"]).unwrap(),
            Plan::Print(out) if out.contains("Nougat Contenido")
        ));
        assert!(matches!(
            run_in(
                &bot_state,
                Some("bot-nora"),
                &["group", "messages", "Nougat Contenido"]
            )
            .unwrap(),
            Plan::Print(out) if out.contains("Armen el plan semanal")
        ));
        let sent_by_nora = agents_command(
            run_in(
                &bot_state,
                Some("bot-nora"),
                &[
                    "group",
                    "send",
                    "Nougat Contenido",
                    "@Teo @Pulso @Enlace revisen plan-semanal.md",
                ],
            )
            .unwrap(),
        );
        assert_eq!(
            sent_by_nora,
            Command::SendGroupMessage {
                group: "nougat-contenido".to_owned(),
                text: "@Teo @Pulso @Enlace revisen plan-semanal.md".to_owned(),
                attachments: Vec::new(),
                reply_to: None,
            }
        );
        let sent_reply = agents_command(
            run_in(
                &bot_state,
                Some("bot-nora"),
                &["send", "Nori", "en eso", "--reply-to", "am-1"],
            )
            .unwrap(),
        );
        assert_eq!(
            sent_reply,
            Command::SendMessage {
                agent: "nori-1".to_owned(),
                text: "en eso".to_owned(),
                attachments: Vec::new(),
                reply_to: Some("am-1".to_owned()),
            }
        );
        let bot_reply = agents_command(
            run_in(
                &bot_state,
                Some("chief"),
                &["bot", "send", "Nora", "listo", "--reply-to", " am-2 "],
            )
            .unwrap(),
        );
        assert_eq!(
            bot_reply,
            Command::SendMessage {
                agent: "bot-nora".to_owned(),
                text: "listo".to_owned(),
                attachments: Vec::new(),
                reply_to: Some("am-2".to_owned()),
            }
        );
        let group_reply = agents_command(
            run_in(
                &bot_state,
                Some("chief"),
                &[
                    "group",
                    "send",
                    "Nougat Contenido",
                    "revisado",
                    "--reply-to",
                    "gm-1",
                ],
            )
            .unwrap(),
        );
        assert_eq!(
            group_reply,
            Command::SendGroupMessage {
                group: "nougat-contenido".to_owned(),
                text: "revisado".to_owned(),
                attachments: Vec::new(),
                reply_to: Some("gm-1".to_owned()),
            }
        );
    }

    fn connector_state() -> WorkspaceState {
        let mut state = state();
        state.connectors.servers.push(Server {
            id: "slack".to_owned(),
            name: "Slack".to_owned(),
            endpoint: "mcp.slack.com/mcp".to_owned(),
            added: false,
            transport: Transport::Remote,
            connected: true,
            exposed: true,
            summary: String::new(),
            tools: vec![
                connectors::Tool {
                    name: "slack_send_message".to_owned(),
                    description: "Send a Slack message".to_owned(),
                    enabled: true,
                    blocked: false,
                },
                connectors::Tool {
                    name: "slack_read_channel".to_owned(),
                    description: String::new(),
                    enabled: false,
                    blocked: false,
                },
            ],
            authorization_url: Some("https://slack.example/auth?state=secret-state".to_owned()),
            credentials: vec![connectors::Credential::Token],
            missing: Vec::new(),
        });
        state.connectors.servers.push(Server {
            id: "postgres".to_owned(),
            name: "Postgres".to_owned(),
            endpoint: "stdio · postgres-mcp".to_owned(),
            added: true,
            transport: Transport::Stdio,
            connected: false,
            exposed: false,
            summary: String::new(),
            tools: Vec::new(),
            authorization_url: None,
            credentials: vec![connectors::Credential::Variable("DATABASE_URI".to_owned())],
            missing: Vec::new(),
        });
        state
    }

    fn run_connector(
        state: &WorkspaceState,
        me: Option<&str>,
        args: &[&str],
        envs: &[(&str, &str)],
        stdin: &str,
    ) -> anyhow::Result<Plan> {
        let cli = Cli::try_parse_from(std::iter::once(&"mh").chain(args))?;
        let env_map: BTreeMap<String, String> = envs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let stdin_value = stdin.to_owned();
        plan_with_io(
            cli.verb,
            state,
            me,
            165_000,
            |name| env_map.get(name).cloned(),
            move || Ok(stdin_value),
        )
    }

    #[test]
    fn connector_list_shows_status_without_secrets_or_auth_urls() {
        let Plan::Print(out) = run_connector(
            &connector_state(),
            Some("chief"),
            &["connector", "list"],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected print plan");
        };
        assert!(out.contains("slack  Slack  remote  connected  exposed  mcp.slack.com/mcp"));
        assert!(
            out.contains("postgres  Postgres  stdio  disconnected  hidden  stdio · postgres-mcp")
        );
        assert!(!out.contains("secret-state"), "{out}");
        assert!(!out.contains("slack.example"), "{out}");

        let Plan::Print(empty) = run_connector(
            &WorkspaceState::default(),
            None,
            &["connector", "list"],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected print plan");
        };
        assert_eq!(empty, "No connectors configured.");

        let Plan::Print(tools_out) = run_connector(
            &connector_state(),
            Some("chief"),
            &["connector", "tools", "slack"],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected tools list output");
        };
        assert_eq!(
            tools_out,
            "slack_send_message  enabled  Send a Slack message\nslack_read_channel  disabled"
        );

        let Plan::Send { command, done } = run_connector(
            &connector_state(),
            Some("chief"),
            &["connector", "disable-tool", "slack", "slack_send_message"],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected disable-tool send");
        };
        assert_eq!(
            command,
            AnyCommand::Connectors(connectors::Command::SetToolEnabled {
                server: "slack".to_owned(),
                tool: "slack_send_message".to_owned(),
                enabled: false,
            })
        );
        assert_eq!(done, "Tool slack_send_message disabled on Slack.");

        let Plan::Send { command, done } = run_connector(
            &connector_state(),
            None,
            &["connector", "enable-tool", "slack", "slack_read_channel"],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected enable-tool send");
        };
        assert_eq!(
            command,
            AnyCommand::Connectors(connectors::Command::SetToolEnabled {
                server: "slack".to_owned(),
                tool: "slack_read_channel".to_owned(),
                enabled: true,
            })
        );
        assert_eq!(done, "Tool slack_read_channel enabled on Slack.");
        assert!(
            run_connector(
                &connector_state(),
                Some("chief"),
                &["connector", "enable-tool", "slack", "missing"],
                &[],
                "",
            )
            .is_err()
        );
    }

    #[test]
    fn connector_commands_are_allowed_for_all_callers() {
        let state = connector_state();
        for args in [
            &["connector", "list"][..],
            &[
                "connector",
                "add",
                "Docs",
                "--url",
                "https://mcp.example.com/mcp",
            ],
            &["connector", "connect", "slack"],
            &["connector", "expose", "postgres"],
            &["connector", "hide", "slack"],
            &["connector", "tools", "slack"],
            &["connector", "enable-tool", "slack", "slack_send_message"],
            &["connector", "disable-tool", "slack", "slack_send_message"],
            &["connector", "remove", "postgres"],
        ] {
            assert!(run_connector(&state, Some("nori-1"), args, &[], "").is_ok());
            assert!(run_connector(&state, Some("chief"), args, &[], "").is_ok());
            assert!(run_connector(&state, None, args, &[], "").is_ok());
        }
    }

    #[test]
    fn connector_add_remote_and_stdio_parse_credentials_safely() {
        let remote = run_connector(
            &connector_state(),
            Some("chief"),
            &[
                "connector",
                "add",
                "Example API",
                "--url",
                "https://mcp.example.com/mcp",
                "--token-env",
                "API_TOKEN",
                "--header-env",
                "X-Tenant=TENANT_KEY",
                "--client-id",
                "cid-123",
                "--client-secret-env",
                "OAUTH_SECRET",
                "--exposed",
                "false",
            ],
            &[
                ("API_TOKEN", "super-secret-token"),
                ("TENANT_KEY", "super-secret-header"),
                ("OAUTH_SECRET", "super-secret-client"),
            ],
            "",
        )
        .unwrap();
        let debug = format!("{remote:?}");
        for leak in [
            "super-secret-token",
            "super-secret-header",
            "super-secret-client",
        ] {
            assert!(!debug.contains(leak), "{debug}");
        }
        let Plan::AddConnector {
            command:
                AnyCommand::Connectors(connectors::Command::AddServer {
                    name,
                    target,
                    credentials,
                }),
            exposed,
            ..
        } = remote
        else {
            panic!("expected AddConnector");
        };
        assert_eq!(name.as_deref(), Some("Example API"));
        assert_eq!(target, "https://mcp.example.com/mcp");
        assert!(!exposed);
        assert_eq!(
            credentials.token.as_ref().map(Secret::expose),
            Some("super-secret-token")
        );
        assert_eq!(
            credentials.headers.get("x-tenant").map(Secret::expose),
            Some("super-secret-header")
        );
        assert_eq!(credentials.client_id.as_deref(), Some("cid-123"));
        assert_eq!(
            credentials.client_secret.as_ref().map(Secret::expose),
            Some("super-secret-client")
        );

        let stdio = run_connector(
            &connector_state(),
            None,
            &[
                "connector",
                "add",
                "Local DB",
                "--command",
                "postgres-mcp",
                "--arg",
                "--access-mode=restricted",
                "--arg",
                "it's quoted",
                "--var-env",
                "DATABASE_URI=DB_URL",
            ],
            &[("DB_URL", "postgres://user:pass@localhost/db")],
            "",
        )
        .unwrap();
        let Plan::AddConnector {
            command:
                AnyCommand::Connectors(connectors::Command::AddServer {
                    name,
                    target,
                    credentials,
                }),
            exposed,
            ..
        } = stdio
        else {
            panic!("expected AddConnector");
        };
        assert_eq!(name.as_deref(), Some("Local DB"));
        assert_eq!(
            target,
            "postgres-mcp --access-mode=restricted 'it'\\''s quoted'"
        );
        assert!(exposed);
        assert_eq!(
            credentials
                .variables
                .get("DATABASE_URI")
                .map(Secret::expose),
            Some("postgres://user:pass@localhost/db")
        );

        let from_stdin = run_connector(
            &connector_state(),
            None,
            &["connector", "connect", "slack", "--token-stdin"],
            &[],
            "stdin-token\r\n",
        )
        .unwrap();
        let Plan::Send {
            command:
                AnyCommand::Connectors(connectors::Command::Connect {
                    server,
                    credentials,
                }),
            ..
        } = from_stdin
        else {
            panic!("expected Connect");
        };
        assert_eq!(server, "slack");
        assert_eq!(
            credentials.token.as_ref().map(Secret::expose),
            Some("stdin-token")
        );
    }

    #[test]
    fn connector_flags_and_urls_are_validated_without_leaking_secrets() {
        let state = connector_state();
        for bad in [
            &["connector", "add", "NoTarget"][..],
            &[
                "connector",
                "add",
                "Both",
                "--url",
                "https://mcp.example.com/mcp",
                "--command",
                "npx",
            ],
            &[
                "connector",
                "add",
                "ArgOnly",
                "--url",
                "https://mcp.example.com/mcp",
                "--arg",
                "foo",
            ],
            &[
                "connector",
                "add",
                "RemoteVar",
                "--url",
                "https://mcp.example.com/mcp",
                "--var-env",
                "FOO=BAR",
            ],
            &[
                "connector",
                "add",
                "StdioToken",
                "--command",
                "server",
                "--token-env",
                "API_TOKEN",
            ],
            &[
                "connector",
                "add",
                "StdioHeader",
                "--command",
                "server",
                "--header-env",
                "X-Key=API_TOKEN",
            ],
            &["connector", "add", "EnvCmd", "--command", "TOKEN=inline"],
            &[
                "connector",
                "add",
                "InlineCreds",
                "--url",
                "https://user:inline-pass@mcp.example.com/mcp",
            ],
            &[
                "connector",
                "add",
                "BadScheme",
                "--url",
                "ftp://mcp.example.com/mcp",
            ],
            &[
                "connector",
                "add",
                "BadHeader",
                "--url",
                "https://mcp.example.com/mcp",
                "--header-env",
                "Bad Header=API_TOKEN",
            ],
            &[
                "connector",
                "add",
                "BadPair",
                "--url",
                "https://mcp.example.com/mcp",
                "--header-env",
                "NO_EQUALS",
            ],
            &[
                "connector",
                "add",
                "MissingEnv",
                "--url",
                "https://mcp.example.com/mcp",
                "--token-env",
                "UNSET_VAR",
            ],
            &[
                "connector",
                "connect",
                "postgres",
                "--token-env",
                "API_TOKEN",
            ],
            &["connector", "connect", "slack", "--var-env", "DB=API_TOKEN"],
            &["connector", "connect", "unknown"],
        ] {
            let err = run_connector(&state, None, bad, &[("API_TOKEN", "secret-val")], "")
                .unwrap_err()
                .to_string();
            assert!(!err.contains("inline-pass"), "{bad:?}: {err}");
            assert!(!err.contains("secret-val"), "{bad:?}: {err}");
        }
    }

    #[test]
    fn connector_remove_and_disconnect_alias_distinguish_custom_and_catalog() {
        let state = connector_state();
        let custom =
            run_connector(&state, None, &["connector", "remove", "postgres"], &[], "").unwrap();
        assert_eq!(
            custom,
            Plan::Send {
                command: AnyCommand::Connectors(connectors::Command::Disconnect {
                    server: "postgres".to_owned(),
                }),
                done: "Connector Postgres removed.".to_owned(),
            }
        );
        let catalog =
            run_connector(&state, None, &["connector", "disconnect", "Slack"], &[], "").unwrap();
        assert_eq!(
            catalog,
            Plan::Send {
                command: AnyCommand::Connectors(connectors::Command::Disconnect {
                    server: "slack".to_owned(),
                }),
                done: "Connector Slack disconnected.".to_owned(),
            }
        );
    }

    #[test]
    fn added_connector_prefers_matching_name_among_new_servers() {
        let mut state = connector_state();
        let before: Vec<_> = state
            .connectors
            .servers
            .iter()
            .map(|s| s.id.clone())
            .collect();
        state.connectors.servers.push(Server {
            id: "other".to_owned(),
            name: "Other".to_owned(),
            ..state.connectors.servers[0].clone()
        });
        state.connectors.servers.push(Server {
            id: "docs".to_owned(),
            name: "Docs".to_owned(),
            ..state.connectors.servers[0].clone()
        });
        assert_eq!(added_connector(&state, &before, "docs").unwrap().id, "docs");
    }

    fn watcher_state() -> WorkspaceState {
        let mut state = state();
        state.connectors.watchers.push(Watcher {
            id: "sentry-prod".to_owned(),
            name: "Sentry Prod".to_owned(),
            enabled: true,
            source: WatcherSource::Sentry,
            connector: "sentry".to_owned(),
            filter: "level:fatal".to_owned(),
            debounce_secs: 45,
            provider: "anthropic".to_owned(),
            model: "claude-haiku-4.5".to_owned(),
            effort: "low".to_owned(),
            routing: WatcherRouting::DispatchToProject,
            target_project: Some("shield".to_owned()),
            instructions: "Draft reply in Slack if no bug fix is needed.".to_owned(),
            has_secret: true,
            status: WatcherStatus::Idle,
            ..Watcher::default()
        });
        state
    }

    #[test]
    fn watcher_list_formats_status_without_secrets_and_handles_empty() {
        let Plan::Print(out) = run_connector(
            &watcher_state(),
            Some("chief"),
            &["watcher", "list"],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected print plan");
        };
        assert!(out.contains("sentry-prod  Sentry Prod  enabled  sentry  idle  45s  poll:30s"));
        assert!(out.contains("anthropic/claude-haiku-4.5 (low)"));
        assert!(out.contains("route:dispatch_to_project"));
        assert!(out.contains("project:#shield"));
        assert!(out.contains("filter:level:fatal"));
        assert!(out.contains("instructions:Draft reply in Slack if no bug fix is needed."));
        assert!(out.contains("secret:set"));

        let Plan::Print(empty) = run_connector(
            &WorkspaceState::default(),
            None,
            &["watcher", "list"],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected print plan");
        };
        assert!(empty.contains("No watchers configured yet"), "{empty}");

        let mut off_state = watcher_state();
        off_state.connectors.watchers[0].poll_secs = 0;
        let Plan::Print(off_out) =
            run_connector(&off_state, None, &["watcher", "list"], &[], "").unwrap()
        else {
            panic!("expected print plan");
        };
        assert!(off_out.contains("poll:off"), "{off_out}");
    }

    #[test]
    fn watcher_save_supports_poll_secs_flag_zero_and_omit() {
        let state = watcher_state();

        // Explicit --poll-secs sets poll_secs.
        let Plan::Send {
            command: AnyCommand::Connectors(connectors::Command::UpsertWatcher(cfg)),
            ..
        } = run_connector(
            &state,
            Some("chief"),
            &[
                "watcher",
                "save",
                "slack-winlabs",
                "WinLabs Slack",
                "--source",
                "slack",
                "--connector",
                "winlabs-slack",
                "--poll-secs",
                "45",
            ],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected UpsertWatcher");
        };
        assert_eq!(cfg.poll_secs, Some(45));

        // --poll-secs 0 disables polling explicitly.
        let Plan::Send {
            command: AnyCommand::Connectors(connectors::Command::UpsertWatcher(cfg)),
            ..
        } = run_connector(
            &state,
            None,
            &[
                "watcher",
                "save",
                "sentry-prod",
                "Sentry Prod",
                "--poll-secs",
                "0",
            ],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected UpsertWatcher");
        };
        assert_eq!(cfg.poll_secs, Some(0));

        // Omitting --poll-secs sends None so the daemon preserves existing or uses default 30.
        let Plan::Send {
            command: AnyCommand::Connectors(connectors::Command::UpsertWatcher(cfg)),
            ..
        } = run_connector(
            &state,
            None,
            &["watcher", "save", "sentry-prod", "Sentry Prod"],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected UpsertWatcher");
        };
        assert_eq!(cfg.poll_secs, None);

        // Slack watcher with first-class --events and --channels flags normalizes and sends them.
        let Plan::Send {
            command: AnyCommand::Connectors(connectors::Command::UpsertWatcher(cfg)),
            ..
        } = run_connector(
            &state,
            Some("chief"),
            &[
                "watcher",
                "save",
                "comsec-slack",
                "Comsec Slack",
                "--source",
                "slack",
                "--connector",
                "comsec-slack",
                "--events",
                "dm,mention,channel_messages",
                "--channels",
                "comsec-shield, C0CBBSM0WB0",
            ],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected UpsertWatcher");
        };
        assert_eq!(cfg.source, WatcherSource::Slack);
        assert_eq!(cfg.connector, "comsec-slack");
        assert_eq!(
            cfg.events,
            Some(vec![
                "dm".into(),
                "mention".into(),
                "channel_messages".into()
            ])
        );
        assert_eq!(
            cfg.channels,
            Some(vec!["#comsec-shield".into(), "C0CBBSM0WB0".into()])
        );

        // Saving Slack channel_messages without channels (empty or omitted) monitors all accessible channels.
        for ok_args in [
            &[
                "watcher",
                "save",
                "all-ch",
                "All Channels",
                "--source",
                "slack",
                "--connector",
                "comsec-slack",
                "--events",
                "dm,channel_messages",
                "--channels",
                "",
            ][..],
            &[
                "watcher",
                "save",
                "no-ch",
                "No Ch",
                "--source",
                "slack",
                "--events",
                "channel_messages",
            ],
            &[
                "watcher",
                "save",
                "loose-filter",
                "Loose Filter",
                "--source",
                "slack",
                "--events",
                "channel_messages",
                "--filter",
                "keyword:channel",
            ],
        ] {
            let Plan::Send {
                command: AnyCommand::Connectors(connectors::Command::UpsertWatcher(cfg)),
                ..
            } = run_connector(&state, None, ok_args, &[], "").unwrap()
            else {
                panic!("expected UpsertWatcher for {ok_args:?}");
            };
            assert!(
                cfg.events
                    .as_deref()
                    .is_some_and(|e| e.iter().any(|x| x == "channel_messages")),
                "{ok_args:?}"
            );
            assert!(
                cfg.channels.as_deref().unwrap_or(&[]).is_empty(),
                "{ok_args:?}"
            );
        }

        // Validation still catches unknown Slack events and DM IDs in --channels.
        for bad in [
            &[
                "watcher",
                "save",
                "bad-ev",
                "Bad",
                "--source",
                "slack",
                "--events",
                "reactions",
            ][..],
            &[
                "watcher",
                "save",
                "bad-ch",
                "Bad Ch",
                "--source",
                "slack",
                "--channels",
                "D0DM00001",
            ],
        ] {
            assert!(
                run_connector(&state, None, bad, &[], "").is_err(),
                "expected error for {bad:?}"
            );
        }

        // `mh watcher list` displays `channels:all` for Slack channel_messages with no explicit channels
        // or channel filter, explicit channels when configured, and omits channels when channel_messages is off.
        let mut list_state = watcher_state();
        list_state.connectors.watchers = vec![
            Watcher {
                id: "all-slack".into(),
                name: "All Slack".into(),
                enabled: true,
                source: WatcherSource::Slack,
                events: vec!["dm".into(), "channel_messages".into()],
                channels: Vec::new(),
                debounce_secs: 30,
                ..Watcher::default()
            },
            Watcher {
                id: "comsec-slack".into(),
                name: "Comsec Slack".into(),
                enabled: true,
                source: WatcherSource::Slack,
                events: vec!["dm".into(), "channel_messages".into()],
                channels: vec!["#comsec-shield".into()],
                debounce_secs: 30,
                ..Watcher::default()
            },
            Watcher {
                id: "paradigm-slack".into(),
                name: "Paradigm Slack".into(),
                enabled: true,
                source: WatcherSource::Slack,
                events: vec!["dm".into(), "mention".into()],
                channels: Vec::new(),
                debounce_secs: 30,
                ..Watcher::default()
            },
            Watcher {
                id: "filter-slack".into(),
                name: "Filter Slack".into(),
                enabled: true,
                source: WatcherSource::Slack,
                events: vec!["channel_messages".into()],
                channels: Vec::new(),
                filter: "event.channel:#comsec-shield".into(),
                debounce_secs: 30,
                ..Watcher::default()
            },
        ];
        let Plan::Print(list_out) =
            run_connector(&list_state, None, &["watcher", "list"], &[], "").unwrap()
        else {
            panic!("expected Print");
        };
        let lines: Vec<&str> = list_out.lines().collect();
        assert_eq!(lines.len(), 4);
        assert!(
            lines[0].contains("events:dm,channel_messages") && lines[0].contains("channels:all"),
            "{}",
            lines[0]
        );
        assert!(
            lines[1].contains("channels:#comsec-shield") && !lines[1].contains("channels:all"),
            "{}",
            lines[1]
        );
        assert!(
            lines[2].contains("events:dm,mention") && !lines[2].contains("channels:"),
            "{}",
            lines[2]
        );
        assert!(
            lines[3].contains("filter:event.channel:#comsec-shield")
                && !lines[3].contains("channels:all"),
            "{}",
            lines[3]
        );

        // Clearing an existing watcher's explicit channels with `--channels ""` sends Some([])
        // and flips `mh watcher list` to `channels:all`.
        let Plan::Send {
            command: AnyCommand::Connectors(connectors::Command::UpsertWatcher(cleared)),
            ..
        } = run_connector(
            &list_state,
            None,
            &[
                "watcher",
                "save",
                "comsec-slack",
                "Comsec Slack",
                "--events",
                "dm,channel_messages",
                "--channels",
                "",
            ],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected UpsertWatcher");
        };
        assert_eq!(
            cleared.events,
            Some(vec!["dm".into(), "channel_messages".into()])
        );
        assert_eq!(cleared.channels, Some(Vec::new()));

        // filter_has_channel_selector matches runtime single-selector semantics (rejects commas & DM IDs).
        assert!(filter_has_channel_selector("event.channel:#comsec-shield"));
        assert!(filter_has_channel_selector(
            "keyword:urgent AND event.channel == C0C9XKG44CX"
        ));
        assert!(!filter_has_channel_selector("event.channel:#a,#b"));
        assert!(!filter_has_channel_selector("event.channel:D0DM00001"));
        assert!(!filter_has_channel_selector("keyword:channel"));

        // `mh watcher save --help` documents empty --channels behavior.
        use clap::CommandFactory;
        let mut cmd = crate::args::Cli::command();
        let save_help = cmd
            .find_subcommand_mut("watcher")
            .unwrap()
            .find_subcommand_mut("save")
            .unwrap()
            .render_long_help()
            .to_string();
        assert!(
            save_help.contains("all accessible public and private channels"),
            "{save_help}"
        );

        // Passing --events "" resets to empty vec; omitting --events/--channels sends None.
        let Plan::Send {
            command: AnyCommand::Connectors(connectors::Command::UpsertWatcher(reset_cfg)),
            ..
        } = run_connector(
            &state,
            None,
            &[
                "watcher",
                "save",
                "comsec-slack",
                "Comsec Slack",
                "--source",
                "slack",
                "--events",
                "",
                "--channels",
                "",
            ],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected UpsertWatcher");
        };
        assert_eq!(reset_cfg.events, Some(Vec::new()));
        assert_eq!(reset_cfg.channels, Some(Vec::new()));

        let Plan::Send {
            command: AnyCommand::Connectors(connectors::Command::UpsertWatcher(omit_cfg)),
            ..
        } = run_connector(
            &state,
            None,
            &["watcher", "save", "sentry-prod", "Sentry Prod"],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected UpsertWatcher");
        };
        assert_eq!(omit_cfg.events, None);
        assert_eq!(omit_cfg.channels, None);
    }

    #[test]
    fn watcher_save_supports_instructions_flag_stdin_preserve_and_clear() {
        let state = watcher_state();

        // Explicit --instructions sets instructions.
        let Plan::Send { command, .. } = run_connector(
            &state,
            Some("chief"),
            &[
                "watcher",
                "save",
                "slack-ops",
                "Slack Ops",
                "--instructions",
                "Leave a draft when no fix is needed.",
            ],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected send plan");
        };
        let AnyCommand::Connectors(connectors::Command::UpsertWatcher(cfg)) = command else {
            panic!("expected UpsertWatcher");
        };
        assert_eq!(
            cfg.instructions.as_deref(),
            Some("Leave a draft when no fix is needed.")
        );

        // --instructions-stdin reads multiline instructions from stdin.
        let Plan::Send { command, .. } = run_connector(
            &state,
            None,
            &[
                "watcher",
                "save",
                "slack-ops",
                "Slack Ops",
                "--instructions-stdin",
            ],
            &[],
            "Line 1\nLine 2\n",
        )
        .unwrap() else {
            panic!("expected send plan");
        };
        let AnyCommand::Connectors(connectors::Command::UpsertWatcher(cfg)) = command else {
            panic!("expected UpsertWatcher");
        };
        assert_eq!(cfg.instructions.as_deref(), Some("Line 1\nLine 2"));

        // Updating an existing watcher without --instructions sends None so the daemon preserves stored instructions.
        let Plan::Send { command, .. } = run_connector(
            &state,
            Some("chief"),
            &["watcher", "save", "sentry-prod", "Sentry Prod"],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected send plan");
        };
        let AnyCommand::Connectors(connectors::Command::UpsertWatcher(cfg)) = command else {
            panic!("expected UpsertWatcher");
        };
        assert_eq!(cfg.instructions, None);

        // Passing --instructions "" clears instructions.
        let Plan::Send { command, .. } = run_connector(
            &state,
            Some("chief"),
            &[
                "watcher",
                "save",
                "sentry-prod",
                "Sentry Prod",
                "--instructions",
                "",
            ],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected send plan");
        };
        let AnyCommand::Connectors(connectors::Command::UpsertWatcher(cfg)) = command else {
            panic!("expected UpsertWatcher");
        };
        assert_eq!(cfg.instructions.as_deref(), Some(""));
    }

    #[test]
    fn watcher_commands_allow_owner_and_chief_and_block_deployed_agents() {
        let state = watcher_state();
        for args in [
            &["watcher", "list"][..],
            &[
                "watcher",
                "save",
                "gh-ci",
                "GitHub CI",
                "--source",
                "github",
                "--filter",
                "check:failed",
                "--debounce",
                "30",
                "--provider",
                "anthropic",
                "--model",
                "claude-haiku-4.5",
                "--effort",
                "low",
            ],
            &["watcher", "toggle", "sentry-prod", "off"],
            &["watcher", "enable", "sentry-prod"],
            &["watcher", "disable", "sentry-prod"],
            &["watcher", "remove", "sentry-prod"],
        ] {
            assert!(run_connector(&state, Some("nori-1"), args, &[], "").is_ok());
            assert!(run_connector(&state, Some("chief"), args, &[], "").is_ok());
            assert!(run_connector(&state, None, args, &[], "").is_ok());
        }
    }

    #[test]
    fn watcher_save_builds_config_reads_secrets_safely_and_preserves_existing_fields() {
        let state = watcher_state();
        let created = run_connector(
            &state,
            Some("chief"),
            &[
                "watcher",
                "save",
                "gh-bugs",
                "GitHub Bugs",
                "--source",
                "github",
                "--filter",
                "label:bug OR check:failed",
                "--debounce",
                "60",
                "--provider",
                "google",
                "--model",
                "gemini-flash",
                "--effort",
                "low",
                "--project",
                "#shield",
                "--route",
                "dispatch_to_project",
                "--enabled",
                "false",
                "--secret-env",
                "WH_SECRET",
            ],
            &[("WH_SECRET", "top-secret-hmac")],
            "",
        )
        .unwrap();
        let debug = format!("{created:?}");
        assert!(!debug.contains("top-secret-hmac"), "{debug}");
        let Plan::Send {
            command: AnyCommand::Connectors(connectors::Command::UpsertWatcher(cfg)),
            done,
        } = created
        else {
            panic!("expected UpsertWatcher");
        };
        assert_eq!(done, "Watcher GitHub Bugs saved.");
        assert_eq!(cfg.id, "gh-bugs");
        assert_eq!(cfg.name, "GitHub Bugs");
        assert!(!cfg.enabled);
        assert_eq!(cfg.source, WatcherSource::Github);
        assert_eq!(cfg.filter, "label:bug OR check:failed");
        assert_eq!(cfg.debounce_secs, 60);
        assert_eq!(cfg.provider, "google");
        assert_eq!(cfg.model, "gemini-flash");
        assert_eq!(cfg.effort, "low");
        assert_eq!(cfg.routing, WatcherRouting::DispatchToProject);
        assert_eq!(cfg.target_project.as_deref(), Some("shield"));
        assert_eq!(
            cfg.secret.as_ref().map(Secret::expose),
            Some("top-secret-hmac")
        );

        let updated = run_connector(
            &state,
            None,
            &[
                "watcher",
                "save",
                "sentry-prod",
                "Sentry Production",
                "--secret-stdin",
            ],
            &[],
            "stdin-watcher-secret\n",
        )
        .unwrap();
        let Plan::Send {
            command: AnyCommand::Connectors(connectors::Command::UpsertWatcher(cfg)),
            ..
        } = updated
        else {
            panic!("expected UpsertWatcher");
        };
        assert_eq!(cfg.source, WatcherSource::Sentry);
        assert_eq!(cfg.filter, "level:fatal");
        assert_eq!(cfg.debounce_secs, 45);
        assert_eq!(cfg.provider, "anthropic");
        assert_eq!(cfg.target_project.as_deref(), Some("shield"));
        assert!(cfg.enabled);
        assert_eq!(
            cfg.secret.as_ref().map(Secret::expose),
            Some("stdin-watcher-secret")
        );
    }

    #[test]
    fn watcher_show_and_update_active_agents_flag_work_and_list_eligible_candidates() {
        let mut state = watcher_state();
        state.connectors.watchers[0].routed_agent = Some("brisa-1".to_owned());
        state.connectors.watchers[0].last_summary = Some("MED-412 stacktrace received".to_owned());
        state.connectors.watchers[0].status = WatcherStatus::Escalated;
        state.agents.agents = vec![
            Agent {
                id: "brisa-1".into(),
                name: "Brisa".into(),
                folder: "shield".into(),
                provider: "anthropic".into(),
                model: None,
                effort: None,
                task: "Fix MED-412 login\nDetails".into(),
                status: Status::Running,
                started_at: 200,
                finished_at: None,
                progress: None,
                output: String::new(),
                answer: String::new(),
                approved: false,
                parent: None,
                avatar: mh_protocol::agents::AgentAvatar {
                    shape: "brisa".into(),
                    color: "#a3e0df".into(),
                    expression: None,
                },
                inspector: None,
                profile_id: None,
                group: None,
                activity: None,
                plan: Vec::new(),
                archived: false,
                recovered: false,
                messages: Vec::new(),
                total_messages: 0,
                has_more_messages: false,
                tool_count: 0,
                thinking_count: 0,
                activity_rev: 0,
                bot: None,
            },
            Agent {
                id: "tito-2".into(),
                name: "Tito".into(),
                folder: "shield".into(),
                provider: "anthropic".into(),
                model: None,
                effort: None,
                task: "Gated migration".into(),
                status: Status::Gate,
                started_at: 210,
                finished_at: None,
                progress: None,
                output: String::new(),
                answer: String::new(),
                approved: false,
                parent: None,
                avatar: mh_protocol::agents::AgentAvatar {
                    shape: "tito".into(),
                    color: "#a3e0df".into(),
                    expression: None,
                },
                inspector: None,
                profile_id: None,
                group: None,
                activity: None,
                plan: Vec::new(),
                archived: false,
                recovered: false,
                messages: Vec::new(),
                total_messages: 0,
                has_more_messages: false,
                tool_count: 0,
                thinking_count: 0,
                activity_rev: 0,
                bot: None,
            },
        ];

        // `mh watcher list` displays `routed_agent:<id>`.
        let Plan::Print(list_out) =
            run_connector(&state, Some("chief"), &["watcher", "list"], &[], "").unwrap()
        else {
            panic!("expected print");
        };
        assert!(list_out.contains("routed_agent:brisa-1"), "{list_out}");

        // `mh watcher show` (and alias `inspect`) prints full config + active running candidates only.
        for sub in ["show", "inspect"] {
            let Plan::Print(detail) = run_connector(
                &state,
                Some("chief"),
                &["watcher", sub, "sentry-prod"],
                &[],
                "",
            )
            .unwrap() else {
                panic!("expected print");
            };
            assert!(detail.contains("update_active_agents: on"), "{detail}");
            assert!(detail.contains("routed_agent: Brisa (brisa-1)"), "{detail}");
            assert!(detail.contains("active_candidates (1):"), "{detail}");
            assert!(
                detail.contains("brisa-1  Brisa  #shield  running  Fix MED-412 login"),
                "{detail}"
            );
            assert!(
                !detail.contains("tito-2"),
                "gated agent must be excluded: {detail}"
            );
        }

        // `--update-active-agents false` sets Some(false); omitting it sends None.
        let Plan::Send {
            command: AnyCommand::Connectors(connectors::Command::UpsertWatcher(cfg)),
            ..
        } = run_connector(
            &state,
            Some("chief"),
            &[
                "watcher",
                "save",
                "sentry-prod",
                "Sentry Prod",
                "--update-active-agents",
                "false",
            ],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected UpsertWatcher");
        };
        assert_eq!(cfg.update_active_agents, Some(false));

        let Plan::Send {
            command: AnyCommand::Connectors(connectors::Command::UpsertWatcher(cfg2)),
            ..
        } = run_connector(
            &state,
            Some("chief"),
            &["watcher", "save", "sentry-prod", "Sentry Prod"],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected UpsertWatcher");
        };
        assert_eq!(cfg2.update_active_agents, None);
    }

    #[test]
    fn watcher_toggle_remove_and_validation_work_cleanly() {
        let state = watcher_state();
        assert_eq!(
            run_connector(
                &state,
                Some("chief"),
                &["watcher", "toggle", "Sentry Prod", "off"],
                &[],
                "",
            )
            .unwrap(),
            Plan::Send {
                command: AnyCommand::Connectors(connectors::Command::SetWatcherEnabled {
                    id: "sentry-prod".to_owned(),
                    enabled: false,
                }),
                done: "Watcher Sentry Prod paused.".to_owned(),
            }
        );
        assert_eq!(
            run_connector(&state, None, &["watcher", "enable", "sentry-prod"], &[], "").unwrap(),
            Plan::Send {
                command: AnyCommand::Connectors(connectors::Command::SetWatcherEnabled {
                    id: "sentry-prod".to_owned(),
                    enabled: true,
                }),
                done: "Watcher Sentry Prod enabled.".to_owned(),
            }
        );
        assert_eq!(
            run_connector(&state, None, &["watcher", "remove", "sentry-prod"], &[], "").unwrap(),
            Plan::Send {
                command: AnyCommand::Connectors(connectors::Command::RemoveWatcher {
                    id: "sentry-prod".to_owned(),
                }),
                done: "Watcher Sentry Prod removed.".to_owned(),
            }
        );

        for bad in [
            &["watcher", "save", "w1", "W1", "--source", "jira"][..],
            &["watcher", "save", "w1", "W1", "--route", "nowhere"],
            &["watcher", "save", "w1", "W1", "--debounce", "0"],
            &["watcher", "save", "w1", "W1", "--debounce", "9999"],
            &["watcher", "save", "w1", "W1", "--poll-secs", "9999"],
            &["watcher", "save", "w1", "W1", "--project", "#unknown"],
            &["watcher", "save", "w1", "W1", "--secret-env", "MISSING"],
            &["watcher", "save", "w1", "W1", "--secret-stdin"],
            &["watcher", "toggle", "sentry-prod", "maybe"],
            &["watcher", "toggle", "missing", "on"],
            &["watcher", "remove", "missing"],
        ] {
            let err = run_connector(&state, None, bad, &[("WH_SECRET", "never-leak")], "")
                .unwrap_err()
                .to_string();
            assert!(!err.contains("never-leak"), "{bad:?}: {err}");
        }
    }

    #[test]
    fn provider_cli_lists_updates_refreshes_and_blocks_deployed_agents() {
        let mut state = WorkspaceState::default();
        state.settings.providers.push(ProviderConfig {
            id: "zcode".into(),
            enabled: true,
            command: String::new(),
            default_model: "builtin:zai-coding-plan\\GLM-5.3".into(),
            default_effort: "high".into(),
        });
        state.providers.providers.push(providers::Provider {
            id: "zcode".into(),
            label: "ZCode".into(),
            available: true,
            models: vec!["builtin:zai-coding-plan\\GLM-5.3".into()],
            model_names: BTreeMap::new(),
            efforts: vec!["low".into(), "high".into(), "max".into()],
            model_efforts: BTreeMap::new(),
            commands: Vec::new(),
            usage: Some(providers::Usage {
                used_pct: 35,
                window: "5 h".into(),
                resets_at: None,
                windows: Vec::new(),
            }),
            unavailable_reason: None,
        });

        let listed = run_connector(&state, Some("chief"), &["provider", "list"], &[], "").unwrap();
        let Plan::Print(text) = listed else {
            panic!("expected print");
        };
        assert!(text.contains("zcode"), "{text}");
        assert!(text.contains("available"), "{text}");
        assert!(text.contains("usage=35% (5 h)"), "{text}");

        state.providers.providers.push(providers::Provider {
            id: "opencode".into(),
            label: "OpenCode".into(),
            available: true,
            models: vec![
                "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0".into(),
                "amazon-bedrock/us.anthropic.claude-fable-5-opus-20250601-v1:0".into(),
            ],
            model_names: BTreeMap::from([
                (
                    "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0".into(),
                    "Amazon Bedrock / Claude Fable 5 Sonnet (20250514)".into(),
                ),
                (
                    "amazon-bedrock/us.anthropic.claude-fable-5-opus-20250601-v1:0".into(),
                    "Amazon Bedrock / Claude Fable 5 Opus (20250601)".into(),
                ),
            ]),
            efforts: Vec::new(),
            model_efforts: BTreeMap::new(),
            commands: Vec::new(),
            usage: None,
            unavailable_reason: None,
        });
        let models_out = run_connector(
            &state,
            Some("chief"),
            &["provider", "models", "opencode"],
            &[],
            "",
        )
        .unwrap();
        let Plan::Print(models_text) = models_out else {
            panic!("expected print");
        };
        assert!(
            models_text.contains("Amazon Bedrock / Claude Fable 5 Sonnet (20250514)"),
            "{models_text}"
        );
        assert!(
            models_text.contains("Amazon Bedrock / Claude Fable 5 Opus (20250601)"),
            "{models_text}"
        );
        let all_models =
            run_connector(&state, Some("chief"), &["provider", "models"], &[], "").unwrap();
        let Plan::Print(all_models_text) = all_models else {
            panic!("expected print");
        };
        assert!(all_models_text.contains("zcode"), "{all_models_text}");
        assert!(all_models_text.contains("opencode"), "{all_models_text}");
        let missing = run_connector(
            &state,
            Some("chief"),
            &["provider", "models", "nonexistent"],
            &[],
            "",
        )
        .unwrap();
        assert_eq!(
            missing,
            Plan::Print("Provider 'nonexistent' not found.".into())
        );

        let updated = run_connector(
            &state,
            None,
            &[
                "provider",
                "set",
                "ZCode",
                "--enabled",
                "false",
                "--model",
                "GLM-5-Turbo",
                "--effort",
                "max",
            ],
            &[],
            "",
        )
        .unwrap();
        assert_eq!(
            updated,
            Plan::Send {
                command: AnyCommand::Settings(settings::Command::SetProvider(ProviderConfig {
                    id: "zcode".into(),
                    enabled: false,
                    command: String::new(),
                    default_model: "GLM-5-Turbo".into(),
                    default_effort: "max".into(),
                })),
                done: "Provider zcode updated.".into(),
            }
        );

        let legacy_alias = run_connector(
            &state,
            Some("chief"),
            &["provider", "set", "Fireworks", "--enabled", "true"],
            &[],
            "",
        )
        .unwrap();
        assert_eq!(
            legacy_alias,
            Plan::Send {
                command: AnyCommand::Settings(settings::Command::SetProvider(ProviderConfig {
                    id: "opencode".into(),
                    enabled: true,
                    command: String::new(),
                    default_model: String::new(),
                    default_effort: String::new(),
                })),
                done: "Provider opencode updated.".into(),
            }
        );

        let refreshed = run_connector(&state, None, &["provider", "refresh"], &[], "").unwrap();
        assert_eq!(
            refreshed,
            Plan::Send {
                command: AnyCommand::Providers(providers::Command::RefreshUsage),
                done: "Provider refresh requested.".into(),
            }
        );

        let full = run_connector(&state, Some("chief"), &["state"], &[], "").unwrap();
        let Plan::Print(summary) = full else {
            panic!("expected print");
        };
        assert!(summary.contains("Providers:\nzcode"), "{summary}");

        for args in [
            &["provider", "list"][..],
            &["provider", "refresh"],
            &["provider", "set", "zcode", "--enabled", "true"],
        ] {
            assert!(
                run_connector(&state, Some("nico"), args, &[], "").is_ok(),
                "{args:?}"
            );
        }
        assert!(run_connector(&state, None, &["provider", "set", "zcode"], &[], "").is_err());
    }

    #[test]
    fn provider_models_formats_per_model_efforts_when_known() {
        let mut state = WorkspaceState::default();
        state.providers.providers.push(providers::Provider {
            id: "opencode".into(),
            label: "OpenCode".into(),
            available: true,
            models: vec![
                "opencode/hy4-flash-free".into(),
                "opencode/deepseek-v4.1-flash-free".into(),
                "opencode/big-pickle".into(),
                "opencode/unprobed-model".into(),
            ],
            model_names: BTreeMap::from([(
                "opencode/hy4-flash-free".into(),
                "OpenCode / Hy4 Flash Free".into(),
            )]),
            efforts: vec!["none".into(), "high".into()],
            model_efforts: BTreeMap::from([
                (
                    "opencode/hy4-flash-free".into(),
                    vec!["high".into(), "default".into(), "none".into()],
                ),
                (
                    "opencode/deepseek-v4.1-flash-free".into(),
                    vec!["max".into(), "low".into(), "high".into()],
                ),
                ("opencode/big-pickle".into(), Vec::new()),
            ]),
            commands: Vec::new(),
            usage: None,
            unavailable_reason: None,
        });

        let out = run_connector(
            &state,
            Some("chief"),
            &["provider", "models", "opencode"],
            &[],
            "",
        )
        .unwrap();
        let Plan::Print(text) = out else {
            panic!("expected print");
        };
        assert_eq!(
            text,
            [
                "opencode  opencode/hy4-flash-free  OpenCode / Hy4 Flash Free  efforts=none,high",
                "opencode  opencode/deepseek-v4.1-flash-free  efforts=low,high,max",
                "opencode  opencode/big-pickle  efforts=-",
                "opencode  opencode/unprobed-model",
            ]
            .join("\n")
        );
    }

    #[test]
    fn provider_list_formats_unavailable_reasons_and_sanitizes_output() {
        let mk = |id: &str,
                  available: bool,
                  unavailable_reason: Option<providers::UnavailableReason>| {
            providers::Provider {
                id: id.into(),
                label: id.into(),
                available,
                models: Vec::new(),
                model_names: BTreeMap::new(),
                efforts: Vec::new(),
                model_efforts: BTreeMap::new(),
                commands: Vec::new(),
                usage: None,
                unavailable_reason: unavailable_reason.map(Box::new),
            }
        };

        let mut state = WorkspaceState::default();
        state.providers.providers = vec![
            mk(
                "ready",
                true,
                Some(providers::UnavailableReason::new(
                    providers::UnavailableCode::NotInstalled,
                )),
            ),
            mk(
                "openai",
                false,
                Some(providers::UnavailableReason::new(
                    providers::UnavailableCode::NotSupported,
                )),
            ),
            mk(
                "opencode",
                false,
                Some(providers::UnavailableReason::new(
                    providers::UnavailableCode::NotInstalled,
                )),
            ),
            mk(
                "google",
                false,
                Some(providers::UnavailableReason::old_cli("1.0.0", "1.6.1")),
            ),
            mk(
                "off",
                false,
                Some(providers::UnavailableReason::new(
                    providers::UnavailableCode::Disabled,
                )),
            ),
            mk(
                "signin",
                false,
                Some(providers::UnavailableReason::new(
                    providers::UnavailableCode::SignInRequired,
                )),
            ),
            mk(
                "slow",
                false,
                Some(providers::UnavailableReason::new(
                    providers::UnavailableCode::TimedOut,
                )),
            ),
            mk(
                "refused-clean",
                false,
                Some(providers::UnavailableReason::with_message(
                    providers::UnavailableCode::Refused,
                    "account quota reached",
                )),
            ),
            mk(
                "refused-dirty",
                false,
                Some(providers::UnavailableReason::with_message(
                    providers::UnavailableCode::Refused,
                    "acpx rejected ACP handshake",
                )),
            ),
            mk("legacy", false, None),
        ];
        state.settings.providers.push(ProviderConfig {
            id: "off".into(),
            enabled: false,
            command: String::new(),
            default_model: String::new(),
            default_effort: String::new(),
        });
        state.settings.providers.push(ProviderConfig {
            id: "zcode".into(),
            enabled: false,
            command: String::new(),
            default_model: String::new(),
            default_effort: String::new(),
        });

        let listed = run_connector(&state, Some("chief"), &["provider", "list"], &[], "").unwrap();
        let Plan::Print(text) = listed else {
            panic!("expected print");
        };

        let lower = text.to_ascii_lowercase();
        assert!(!lower.contains("acp"), "{text}");
        assert!(!lower.contains("acpx"), "{text}");

        let line = |id: &str| -> &str {
            text.lines()
                .find(|l| l.starts_with(&format!("{id}  ")))
                .unwrap_or_else(|| panic!("missing line for {id} in:\n{text}"))
        };

        assert_eq!(line("ready"), "ready  enabled  available");
        assert_eq!(line("legacy"), "legacy  enabled  unavailable");
        assert_eq!(
            line("zcode"),
            "zcode  disabled  unavailable  (turned off in Settings)"
        );

        for (id, enabled, expected_summary) in [
            (
                "openai",
                "enabled",
                "not yet supported (CLI cannot take session rules yet)",
            ),
            ("opencode", "enabled", "CLI not installed"),
            ("google", "enabled", "CLI v1.0.0 is too old (needs v1.6.1+)"),
            ("off", "disabled", "turned off in Settings"),
            ("signin", "enabled", "sign in with its CLI"),
            (
                "slow",
                "enabled",
                "did not respond in time; check CLI sign-in",
            ),
            (
                "refused-clean",
                "enabled",
                "provider refused request: account quota reached",
            ),
            ("refused-dirty", "enabled", "provider refused the request"),
        ] {
            assert_eq!(
                line(id),
                format!("{id}  {enabled}  unavailable  ({expected_summary})"),
                "{id}"
            );
        }
    }

    #[test]
    fn media_list_reports_attachments_and_file_urls_for_all_callers() {
        let mut state = WorkspaceState::default();
        state.chat.messages.push(mh_protocol::chat::Message {
            id: "m1".into(),
            role: mh_protocol::chat::Role::Chief,
            text: "Preview: ![](file:///home/user/mockups/sheet.png) and file:///home/user/spec.pdf\n![Colony\tFlow 1](https://cdn.example.com/7.png/600x900bb.jpg)\n`![ignored](https://cdn.example.com/ignored.png)`\n```md\n~~~\n![fenced](https://cdn.example.com/fenced.png)\n```\n```inline```\n![after-inline](https://cdn.example.com/after.png)\n![bad](https:///no-host.png)".into(),
            at: 1,
            routed: Vec::new(),
            reply_to: None,
            audio: None,
            error: None,
            attachments: vec![mh_protocol::chat::Attachment {
                id: "a1.mp4".into(),
                kind: mh_protocol::chat::AttachmentKind::Video,
                name: "demo.mp4".into(),
                mime: "video/mp4".into(),
                size: 4096,
                path: "/v1/chat/attachments/a1.mp4".into(),
            }],
        });
        let Plan::Print(out) =
            run_connector(&state, Some("chief"), &["media", "list"], &[], "").unwrap()
        else {
            panic!("expected print");
        };
        assert!(
            out.contains("chief\tm1\tattachment\tvideo\tdemo.mp4"),
            "{out}"
        );
        assert!(
            out.contains("chief\tm1\tfile_url\timage\tsheet.png"),
            "{out}"
        );
        assert!(out.contains("chief\tm1\tfile_url\tpdf\tspec.pdf"), "{out}");
        assert!(
            out.contains(
                "chief\tm1\tremote_image\timage\tColony Flow 1\thttps://cdn.example.com/7.png/600x900bb.jpg"
            ),
            "{out}"
        );
        assert!(
            out.contains(
                "chief\tm1\tremote_image\timage\tafter-inline\thttps://cdn.example.com/after.png"
            ),
            "{out}"
        );
        assert!(!out.contains("ignored.png"), "{out}");
        assert!(!out.contains("fenced.png"), "{out}");
        assert!(!out.contains("no-host.png"), "{out}");
        assert!(run_connector(&state, Some("nico"), &["media", "list"], &[], "").is_ok());
    }

    #[test]
    fn bot_task_and_bot_group_cli_commands_and_permissions() {
        let mut state = WorkspaceState::default();
        for (id, name) in [("bot-sol", "Sol"), ("bot-vera", "Vera")] {
            state.agents.agents.push(mh_protocol::agents::Agent {
                id: id.into(),
                name: name.into(),
                folder: "sonata".into(),
                provider: "google".into(),
                model: Some("gemini-3-pro".into()),
                effort: Some("high".into()),
                task: String::new(),
                status: mh_protocol::agents::Status::Done,
                started_at: 1,
                finished_at: Some(1),
                progress: None,
                output: String::new(),
                answer: String::new(),
                approved: false,
                parent: None,
                avatar: mh_protocol::agents::AgentAvatar {
                    shape: "flower".into(),
                    color: "#b494f0".into(),
                    expression: None,
                },
                inspector: None,
                profile_id: None,
                group: None,
                activity: None,
                plan: Vec::new(),
                archived: false,
                recovered: false,
                messages: Vec::new(),
                total_messages: 0,
                has_more_messages: false,
                tool_count: 0,
                thinking_count: 0,
                activity_rev: 0,
                bot: Some(mh_protocol::agents::BotConfig {
                    role: "Analyst".into(),
                    ..Default::default()
                }),
            });
        }
        state
            .agents
            .scheduled_tasks
            .push(mh_protocol::agents::ScheduledTask {
                id: "task-1".into(),
                name: "Morning recap".into(),
                prompt: "Summarize yesterday".into(),
                target: mh_protocol::agents::TaskTarget::Bot {
                    bot_id: "bot-sol".into(),
                },
                agent_profile: None,
                schedule: mh_protocol::agents::TaskSchedule::default(),
                enabled: true,
                notify: true,
                next_run_at: Some(100),
                last_run_at: None,
                runs: Vec::new(),
                created_at: 1,
                updated_at: 1,
            });
        let Plan::Print(bot_list) =
            run_connector(&state, Some("chief"), &["bot", "list"], &[], "").unwrap()
        else {
            panic!("expected bot list");
        };
        assert!(
            bot_list.contains("bot-sol") && bot_list.contains("Sol"),
            "{bot_list}"
        );

        let Plan::Send { command, .. } = run_connector(
            &state,
            Some("chief"),
            &[
                "bot",
                "save",
                "Nova",
                "--role",
                "QA lead",
                "--project",
                "sonata",
                "--provider",
                "anthropic",
                "--model",
                "claude-sonnet-4.5",
                "--effort",
                "high",
            ],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected UpsertBot");
        };
        assert!(matches!(command, AnyCommand::Agents(Command::UpsertBot(_))));

        // Bots can manage their own and other bots' memories without permission blocks.
        let own_mem = run_connector(
            &state,
            Some("bot-sol"),
            &["bot", "memory", "add", "bot-sol", "Track activation weekly"],
            &[],
            "",
        );
        assert!(own_mem.is_ok(), "{own_mem:?}");
        assert!(
            run_connector(
                &state,
                Some("bot-sol"),
                &["bot", "memory", "add", "bot-vera", "Cross-bot write"],
                &[],
                "",
            )
            .is_ok()
        );

        let Plan::Send {
            command: task_cmd, ..
        } = run_connector(
            &state,
            Some("chief"),
            &[
                "task",
                "save",
                "Weekly pulse",
                "--bot",
                "bot-sol",
                "--prompt",
                "Summarize metrics",
                "--preset",
                "weekdays",
                "--hour",
                "9",
                "--minute",
                "0",
            ],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected UpsertScheduledTask");
        };
        assert!(matches!(
            task_cmd,
            AnyCommand::Agents(Command::UpsertScheduledTask(_))
        ));

        // Monthly task accepts multiple days up to 31, sorts/dedups them, and rejects 0 or >31.
        let Plan::Send {
            command: monthly_cmd,
            ..
        } = run_connector(
            &state,
            Some("chief"),
            &[
                "task",
                "save",
                "Payroll",
                "--bot",
                "bot-sol",
                "--prompt",
                "Prepare payroll",
                "--preset",
                "monthly",
                "--days",
                "30,15,30,31",
                "--hour",
                "9",
                "--minute",
                "30",
            ],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected UpsertScheduledTask");
        };
        let AnyCommand::Agents(Command::UpsertScheduledTask(monthly_input)) = monthly_cmd else {
            panic!("expected UpsertScheduledTask");
        };
        assert_eq!(monthly_input.schedule.preset, SchedulePreset::Monthly);
        assert_eq!(monthly_input.schedule.days, vec![15, 30, 31]);

        assert!(
            run_connector(
                &state,
                Some("chief"),
                &[
                    "task", "save", "Bad zero", "--bot", "bot-sol", "--prompt", "x", "--preset",
                    "monthly", "--days", "0,15",
                ],
                &[],
                "",
            )
            .is_err()
        );
        assert!(
            run_connector(
                &state,
                Some("chief"),
                &[
                    "task", "save", "Bad 32", "--bot", "bot-sol", "--prompt", "x", "--preset",
                    "monthly", "--days", "15,32",
                ],
                &[],
                "",
            )
            .is_err()
        );
        let non_numeric = run_connector(
            &state,
            Some("chief"),
            &[
                "task", "save", "Bad text", "--bot", "bot-sol", "--prompt", "x", "--preset",
                "monthly", "--days", "abc",
            ],
            &[],
            "",
        )
        .unwrap_err();
        assert!(
            format!("{non_numeric:#}").contains("day of month"),
            "{non_numeric:#}"
        );
        assert!(
            run_connector(
                &state,
                Some("chief"),
                &[
                    "task",
                    "save",
                    "Bad monthly interval",
                    "--bot",
                    "bot-sol",
                    "--prompt",
                    "x",
                    "--preset",
                    "monthly",
                    "--days",
                    "15",
                    "--interval-hours",
                    "4",
                ],
                &[],
                "",
            )
            .is_err()
        );
        assert!(
            run_connector(
                &state,
                Some("chief"),
                &[
                    "task",
                    "save",
                    "Bad weekly day",
                    "--bot",
                    "bot-sol",
                    "--prompt",
                    "x",
                    "--preset",
                    "weekly",
                    "--days",
                    "7",
                ],
                &[],
                "",
            )
            .is_err()
        );
        let Plan::Send {
            command: default_monthly_cmd,
            ..
        } = run_connector(
            &state,
            Some("chief"),
            &[
                "task",
                "save",
                "Default monthly",
                "--bot",
                "bot-sol",
                "--prompt",
                "x",
                "--preset",
                "monthly",
            ],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected UpsertScheduledTask");
        };
        let AnyCommand::Agents(Command::UpsertScheduledTask(default_monthly_input)) =
            default_monthly_cmd
        else {
            panic!("expected UpsertScheduledTask");
        };
        assert_eq!(default_monthly_input.schedule.days, vec![1]);

        let mut state_with_monthly = state.clone();
        state_with_monthly
            .agents
            .scheduled_tasks
            .push(mh_protocol::agents::ScheduledTask {
                id: "task-monthly".into(),
                name: "Payroll".into(),
                prompt: "Prepare payroll".into(),
                target: mh_protocol::agents::TaskTarget::Bot {
                    bot_id: "bot-sol".into(),
                },
                agent_profile: None,
                schedule: TaskSchedule {
                    preset: SchedulePreset::Monthly,
                    days: vec![15, 30],
                    hour: 9,
                    minute: 0,
                    interval_hours: None,
                    window_start_hour: None,
                    window_end_hour: None,
                    timezone: "CDMX".into(),
                },
                enabled: true,
                notify: true,
                next_run_at: Some(200),
                last_run_at: None,
                runs: Vec::new(),
                created_at: 1,
                updated_at: 1,
            });
        let Plan::Print(task_list) = run_connector(
            &state_with_monthly,
            Some("chief"),
            &["task", "list"],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected task list");
        };
        assert!(task_list.contains("monthly(15,30)"), "{task_list}");

        let Plan::Send {
            command: grp_cmd, ..
        } = run_connector(
            &state,
            Some("chief"),
            &[
                "group",
                "save",
                "Ops",
                "--member",
                "bot-sol",
                "--member",
                "bot-vera",
                "--bot-group",
            ],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected UpsertGroup");
        };
        assert!(matches!(
            grp_cmd,
            AnyCommand::Agents(Command::UpsertGroup {
                is_bot_group: true,
                ..
            })
        ));

        let Plan::Print(summary) =
            run_connector(&state, Some("chief"), &["state"], &[], "").unwrap()
        else {
            panic!("expected state print");
        };
        assert!(
            summary.contains("Bots (2):") && summary.contains("Recurring tasks (1):"),
            "{summary}"
        );
        assert!(
            run_connector(&state, Some("nico"), &["task", "list"], &[], "").is_ok(),
            "agents and bots can list recurring tasks"
        );

        let Plan::Send {
            command: pin_bot, ..
        } = run_connector(&state, Some("chief"), &["bot", "pin", "bot-sol"], &[], "").unwrap()
        else {
            panic!("expected SetBotPinned");
        };
        assert_eq!(
            pin_bot,
            AnyCommand::Agents(Command::SetBotPinned {
                id: "bot-sol".into(),
                pinned: true,
            })
        );
        state.agents.groups.push(mh_protocol::agents::Group {
            id: "bot-group-growth".into(),
            name: "Growth".into(),
            members: vec!["bot-sol".into()],
            chief: None,
            rules: String::new(),
            project: Some("sonata".into()),
            is_bot_group: true,
            notifications: true,
            pinned: false,
            created_at: 1,
            updated_at: 1,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
        });
        let Plan::Send {
            command: pin_grp, ..
        } = run_connector(&state, Some("chief"), &["group", "pin", "Growth"], &[], "").unwrap()
        else {
            panic!("expected SetGroupPinned");
        };
        assert_eq!(
            pin_grp,
            AnyCommand::Agents(Command::SetGroupPinned {
                id: "bot-group-growth".into(),
                pinned: true,
            })
        );
        let Plan::Send {
            command: unpin_bot, ..
        } = run_connector(&state, Some("chief"), &["bot", "unpin", "bot-sol"], &[], "").unwrap()
        else {
            panic!("expected SetBotPinned false");
        };
        assert_eq!(
            unpin_bot,
            AnyCommand::Agents(Command::SetBotPinned {
                id: "bot-sol".into(),
                pinned: false,
            })
        );
        let Plan::Send {
            command: unpin_grp, ..
        } = run_connector(
            &state,
            Some("chief"),
            &["group", "unpin", "Growth"],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected SetGroupPinned false");
        };
        assert_eq!(
            unpin_grp,
            AnyCommand::Agents(Command::SetGroupPinned {
                id: "bot-group-growth".into(),
                pinned: false,
            })
        );
        let Plan::Send {
            command: mute_grp,
            done: mute_done,
        } = run_connector(
            &state,
            Some("chief"),
            &["group", "notifications", "Growth", "off"],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected UpsertGroup notifications off");
        };
        assert_eq!(mute_done, "Notifications for group Growth muted.");
        assert!(matches!(
            mute_grp,
            AnyCommand::Agents(Command::UpsertGroup {
                id: Some(ref id),
                is_bot_group: true,
                notifications: Some(false),
                ..
            }) if id == "bot-group-growth"
        ));

        let Plan::SendWithAttachments {
            command: bot_att_cmd,
            files: bot_files,
            ..
        } = run_connector(
            &state,
            Some("chief"),
            &["bot", "send", "bot-sol", "--attach", "/tmp/report.pdf"],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected SendWithAttachments for bot send");
        };
        assert_eq!(bot_files, vec![PathBuf::from("/tmp/report.pdf")]);
        assert_eq!(
            bot_att_cmd,
            AnyCommand::Agents(Command::SendMessage {
                agent: "bot-sol".into(),
                text: String::new(),
                attachments: Vec::new(),
                reply_to: None,
            })
        );

        let Plan::SendWithAttachments {
            command: grp_att_cmd,
            files: grp_files,
            ..
        } = run_connector(
            &state,
            Some("chief"),
            &[
                "group",
                "send",
                "Growth",
                "check",
                "--attach",
                "/tmp/shot.png",
            ],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected SendWithAttachments for group send");
        };
        assert_eq!(grp_files, vec![PathBuf::from("/tmp/shot.png")]);
        assert_eq!(
            grp_att_cmd,
            AnyCommand::Agents(Command::SendGroupMessage {
                group: "bot-group-growth".into(),
                text: "check".into(),
                attachments: Vec::new(),
                reply_to: None,
            })
        );

        state.agents.groups[0]
            .messages
            .push(mh_protocol::agents::GroupMessage {
                id: "gm-1".into(),
                sender: mh_protocol::agents::GroupSender::Owner,
                text: "see".into(),
                at: 1,
                attachments: vec![mh_protocol::chat::Attachment {
                    id: "a1.png".into(),
                    kind: mh_protocol::chat::AttachmentKind::Image,
                    name: "shot.png".into(),
                    mime: "image/png".into(),
                    size: 100,
                    path: "/v1/chat/attachments/a1.png".into(),
                }],
                error: None,
                scheduled_run: None,
                reply_to: None,
            });
        let Plan::Print(grp_msgs) = run_connector(
            &state,
            Some("chief"),
            &["group", "messages", "Growth"],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected group messages print");
        };
        assert!(
            grp_msgs.contains("[attachments: shot.png]"),
            "expected attachments summary in group messages: {grp_msgs}"
        );

        // Add loose bot-vera to Growth and verify reorder / remove-bot CLI parity
        state.agents.groups[0].chief = Some("bot-sol".into());
        let Plan::Send {
            command: add_bot, ..
        } = run_connector(
            &state,
            Some("chief"),
            &["group", "add-bot", "Growth", "Vera", "--position", "0"],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected AssignBotToGroup");
        };
        assert_eq!(
            add_bot,
            AnyCommand::Agents(Command::AssignBotToGroup {
                bot: "bot-vera".into(),
                group: "bot-group-growth".into(),
                position: Some(0),
            })
        );

        // Removing Supervisor without --force is refused; with --force sends RemoveBotFromGroup
        assert!(
            run_connector(
                &state,
                Some("chief"),
                &["group", "remove-bot", "Growth", "Sol"],
                &[],
                "",
            )
            .is_err()
        );
        let Plan::Send {
            command: rm_bot, ..
        } = run_connector(
            &state,
            Some("chief"),
            &["group", "remove-bot", "Growth", "Sol", "--force"],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected RemoveBotFromGroup");
        };
        assert_eq!(
            rm_bot,
            AnyCommand::Agents(Command::RemoveBotFromGroup {
                bot: "bot-sol".into(),
                group: "bot-group-growth".into(),
            })
        );

        // Bot with no role in group leaves without --force
        state.agents.groups[0].members.push("bot-vera".into());
        assert!(
            run_connector(
                &state,
                Some("chief"),
                &["group", "remove-bot", "Growth", "Vera"],
                &[],
                "",
            )
            .is_ok()
        );

        // Reorder group members
        let Plan::Send {
            command: reorder_members,
            ..
        } = run_connector(
            &state,
            Some("chief"),
            &["group", "reorder-members", "Growth", "Vera", "Sol"],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected ReorderGroupMembers");
        };
        assert_eq!(
            reorder_members,
            AnyCommand::Agents(Command::ReorderGroupMembers {
                group: "bot-group-growth".into(),
                members: vec!["bot-vera".into(), "bot-sol".into()],
            })
        );

        // Reorder unpinned top-level items & reject cross-section
        state.agents.groups[0].members = vec!["bot-sol".into()];
        let Plan::Send {
            command: reorder_unpinned,
            ..
        } = run_connector(
            &state,
            Some("chief"),
            &["bot", "reorder", "Vera", "Growth"],
            &[],
            "",
        )
        .unwrap()
        else {
            panic!("expected ReorderBots");
        };
        assert_eq!(
            reorder_unpinned,
            AnyCommand::Agents(Command::ReorderBots {
                pinned: false,
                items: vec![
                    BotListItem::Bot {
                        id: "bot-vera".into()
                    },
                    BotListItem::Group {
                        id: "bot-group-growth".into()
                    },
                ],
            })
        );
        assert!(
            run_connector(
                &state,
                Some("chief"),
                &["bot", "reorder", "--pinned", "Vera"],
                &[],
                "",
            )
            .is_err(),
            "cannot reorder unpinned bot into pinned section"
        );
    }

    #[test]
    fn subagents_group_status_and_paginated_history_cli_commands_work() {
        use mh_protocol::agents::{BotConfig, Group};
        use mh_protocol::chat::{ActivityKind, ChiefActivity, ChiefSubagent, SubagentRunStatus};

        let mut state = state();
        state.chat.chief_busy = true;
        state.chat.chief_subagents = vec![ChiefSubagent {
            id: "chief-sub-1".into(),
            name: "Codebase Reviewer".into(),
            task: "Check protocol".into(),
            status: SubagentRunStatus::Running,
            activity: Some(ChiefActivity {
                kind: ActivityKind::Reading,
                target: Some("drawer.rs".into()),
            }),
            started_at: 1000,
            finished_at: None,
        }];
        // Add a subagent under nori-1
        state.agents.agents.push(Agent {
            id: "sub-duna".into(),
            name: "Duna".into(),
            folder: "shield".into(),
            provider: "openai".into(),
            model: None,
            effort: None,
            task: "Verify SQL migration".into(),
            status: Status::Running,
            started_at: 1200,
            finished_at: None,
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: Some("nori-1".into()),
            avatar: AgentAvatar {
                shape: "bean".into(),
                color: "menta".into(),
                expression: None,
            },
            inspector: None,
            profile_id: None,
            group: None,
            activity: Some(ChiefActivity {
                kind: ActivityKind::Searching,
                target: Some("policy.sql".into()),
            }),
            plan: Vec::new(),
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
            archived: false,
            recovered: false,
            tool_count: 0,
            thinking_count: 0,
            activity_rev: 0,
            bot: None,
        });
        // Add a bot group where Group Chief (bot-sol) is working and omitted from members
        state.agents.agents.push(Agent {
            id: "bot-sol".into(),
            name: "Sol".into(),
            folder: "shield".into(),
            provider: "anthropic".into(),
            model: None,
            effort: None,
            task: "Growth supervisor".into(),
            status: Status::Running,
            started_at: 1000,
            finished_at: None,
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: AgentAvatar {
                shape: "flower".into(),
                color: "#f59e0b".into(),
                expression: None,
            },
            inspector: None,
            profile_id: None,
            group: None,
            activity: Some(ChiefActivity {
                kind: ActivityKind::Thinking,
                target: Some("Coordinating launch".into()),
            }),
            plan: Vec::new(),
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
            archived: false,
            recovered: false,
            tool_count: 0,
            thinking_count: 0,
            activity_rev: 0,
            bot: Some(BotConfig {
                role: "Supervisor".into(),
                ..BotConfig::default()
            }),
        });
        state.agents.agents.push(Agent {
            id: "bot-vera".into(),
            name: "Vera".into(),
            folder: "shield".into(),
            provider: "anthropic".into(),
            model: None,
            effort: None,
            task: "Copy".into(),
            status: Status::Done,
            started_at: 1000,
            finished_at: Some(2000),
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: AgentAvatar {
                shape: "flower".into(),
                color: "#38bdf8".into(),
                expression: None,
            },
            inspector: None,
            profile_id: None,
            group: None,
            activity: None,
            plan: Vec::new(),
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
            archived: false,
            recovered: false,
            tool_count: 0,
            thinking_count: 0,
            activity_rev: 0,
            bot: Some(BotConfig {
                role: "Copy".into(),
                ..BotConfig::default()
            }),
        });
        state.agents.groups.push(Group {
            id: "bot-group-growth".into(),
            name: "Growth".into(),
            members: vec!["bot-vera".into()],
            chief: Some("bot-sol".into()),
            rules: String::new(),
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
            project: Some("shield".into()),
            is_bot_group: true,
            pinned: false,
            notifications: true,
            created_at: 0,
            updated_at: 0,
        });

        // mh subagents --chief
        let Plan::Print(chief_subs) =
            run_connector(&state, Some("chief"), &["subagents", "--chief"], &[], "").unwrap()
        else {
            panic!("expected Print for mh subagents --chief");
        };
        assert!(chief_subs.contains("Codebase Reviewer"), "{chief_subs}");
        assert!(chief_subs.contains("running"), "{chief_subs}");

        // mh subagents nori-1
        let Plan::Print(nori_subs) =
            run_connector(&state, Some("chief"), &["subagents", "nori-1"], &[], "").unwrap()
        else {
            panic!("expected Print for mh subagents nori-1");
        };
        assert!(nori_subs.contains("Duna"), "{nori_subs}");
        assert!(nori_subs.contains("running"), "{nori_subs}");

        // mh chat / mh messages / mh diff plan paginated/on-demand fetches
        assert_eq!(
            run_connector(&state, Some("chief"), &["chat", "--limit", "25"], &[], "").unwrap(),
            Plan::FetchChatHistory {
                before: None,
                limit: Some(25),
                all: false,
            }
        );
        assert_eq!(
            run_connector(
                &state,
                Some("chief"),
                &["messages", "nori-1", "--all"],
                &[],
                ""
            )
            .unwrap(),
            Plan::FetchAgentHistory {
                agent_id: "nori-1".into(),
                name: "Nori".into(),
                before: None,
                limit: None,
                all: true,
            }
        );
        assert_eq!(
            run_connector(&state, Some("chief"), &["diff", "nori-1"], &[], "").unwrap(),
            Plan::FetchAgentDiff {
                agent_id: "nori-1".into(),
                name: "Nori".into(),
            }
        );

        // mh group status Growth includes Group Chief (supervisor) even when omitted from members
        let Plan::Print(group_status) = run_connector(
            &state,
            Some("chief"),
            &["group", "status", "Growth"],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected Print for mh group status");
        };
        assert!(group_status.contains("Sol"), "{group_status}");
        assert!(group_status.contains("[supervisor]"), "{group_status}");
        assert!(group_status.contains("working"), "{group_status}");

        // mh group list and mh bot list surface live working indicators
        let Plan::Print(group_list) =
            run_connector(&state, Some("chief"), &["group", "list"], &[], "").unwrap()
        else {
            panic!("expected Print for mh group list");
        };
        assert!(group_list.contains("working"), "{group_list}");
        assert!(group_list.contains("Sol"), "{group_list}");

        let Plan::Print(bot_list) =
            run_connector(&state, Some("chief"), &["bot", "list"], &[], "").unwrap()
        else {
            panic!("expected Print for mh bot list");
        };
        assert!(bot_list.contains("working"), "{bot_list}");
    }

    #[test]
    fn bots_v2_cli_commands_plan_wiki_rules_learning_handoff_watchers_and_registry() {
        let mut state = WorkspaceState::default();
        for (id, name) in [("bot-sol", "Sol"), ("bot-vera", "Vera")] {
            state.agents.agents.push(mh_protocol::agents::Agent {
                id: id.into(),
                name: name.into(),
                folder: "sonata".into(),
                provider: "anthropic".into(),
                model: Some("claude-sonnet-4.5".into()),
                effort: Some("high".into()),
                task: String::new(),
                status: mh_protocol::agents::Status::Done,
                started_at: 1,
                finished_at: Some(2),
                progress: None,
                output: String::new(),
                answer: String::new(),
                approved: false,
                parent: None,
                avatar: mh_protocol::agents::AgentAvatar {
                    shape: "flower".into(),
                    color: "#b494f0".into(),
                    expression: None,
                },
                inspector: None,
                profile_id: None,
                group: None,
                activity: None,
                plan: Vec::new(),
                archived: false,
                recovered: false,
                messages: Vec::new(),
                total_messages: 0,
                has_more_messages: false,
                tool_count: 0,
                thinking_count: 0,
                activity_rev: 0,
                bot: Some(mh_protocol::agents::BotConfig {
                    role: "Growth".into(),
                    wiki: if id == "bot-sol" {
                        vec![mh_protocol::agents::BotWikiEntry {
                            id: "bw-1".into(),
                            title: "Activation funnel".into(),
                            content: "Track signups daily.".into(),
                            updated_by: Some("analyst".into()),
                            created_at: 1,
                            updated_at: 2,
                        }]
                    } else {
                        Vec::new()
                    },
                    ..Default::default()
                }),
            });
        }
        state
            .connectors
            .watchers
            .push(mh_protocol::connectors::Watcher {
                id: "w-sol".into(),
                name: "Stripe Alerts".into(),
                enabled: true,
                bot_id: Some("bot-sol".into()),
                ..Default::default()
            });
        state
            .providers
            .registry
            .push(mh_protocol::providers::RegistryEntry {
                id: "claude-code".into(),
                name: "Claude Code".into(),
                version: "1.4.2".into(),
                description: "Anthropic coding provider".into(),
                command: "claude".into(),
                installed: true,
                update_available: None,
            });

        let Plan::Print(wiki_list) = run_connector(
            &state,
            Some("chief"),
            &["bot", "wiki", "list", "Sol"],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected wiki list");
        };
        assert!(wiki_list.contains("Activation funnel"), "{wiki_list}");

        let Plan::Send { command, .. } = run_connector(
            &state,
            Some("chief"),
            &[
                "bot",
                "wiki",
                "add",
                "Sol",
                "Runbook",
                "Check cohorts daily",
            ],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected UpsertBotWiki");
        };
        assert!(matches!(
            command,
            mh_protocol::Command::Agents(mh_protocol::agents::Command::UpsertBotWiki {
                bot,
                title,
                ..
            }) if bot == "bot-sol" && title == "Runbook"
        ));

        let Plan::Send { command, .. } = run_connector(
            &state,
            Some("chief"),
            &[
                "bot",
                "rules",
                "Sol",
                "--set",
                "Always verify numbers",
                "--override-local",
                "true",
            ],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected SetBotRules");
        };
        assert!(matches!(
            command,
            mh_protocol::Command::Agents(mh_protocol::agents::Command::SetBotRules {
                id,
                override_local_setup: Some(true),
                ..
            }) if id == "bot-sol"
        ));

        let Plan::Print(bot_learning_info) =
            run_connector(&state, Some("chief"), &["bot", "learning", "Sol"], &[], "").unwrap()
        else {
            panic!("expected Print for mh bot learning Sol");
        };
        assert!(
            bot_learning_info.contains("(global)"),
            "{bot_learning_info}"
        );
        let err = run_connector(
            &state,
            Some("chief"),
            &["bot", "learning", "Sol", "off"],
            &[],
            "",
        )
        .unwrap_err();
        assert!(err.to_string().contains("mh learning"), "{err}");

        let save_err = run_connector(
            &state,
            Some("chief"),
            &[
                "bot",
                "save",
                "Sol",
                "--project",
                "sonata",
                "--provider",
                "anthropic",
                "--self-learning",
                "false",
            ],
            &[],
            "",
        )
        .unwrap_err();
        assert!(save_err.to_string().contains("mh learning"), "{save_err}");

        let Plan::Print(global_info) =
            run_connector(&state, Some("chief"), &["learning"], &[], "").unwrap()
        else {
            panic!("expected Print for mh learning");
        };
        assert!(global_info.contains("self_learning="), "{global_info}");

        let mut blank_state = state.clone();
        blank_state.settings.chief.self_learning.provider.clear();
        blank_state.settings.chief.self_learning.model.clear();
        let Plan::Print(default_info) =
            run_connector(&blank_state, Some("chief"), &["learning"], &[], "").unwrap()
        else {
            panic!("expected Print for mh learning with defaults");
        };
        assert!(
            default_info.contains("provider=(default), model=(default)"),
            "{default_info}"
        );

        let Plan::Send { command, .. } =
            run_connector(&state, Some("chief"), &["learning", "off"], &[], "").unwrap()
        else {
            panic!("expected SetChief for mh learning off");
        };
        assert!(matches!(
            command,
            mh_protocol::Command::Settings(mh_protocol::settings::Command::SetChief(chief))
                if !chief.self_learning.enabled
        ));

        let Plan::Send { command, .. } =
            run_connector(&state, Some("chief"), &["learning", "on"], &[], "").unwrap()
        else {
            panic!("expected SetChief for mh learning on");
        };
        assert!(matches!(
            command,
            mh_protocol::Command::Settings(mh_protocol::settings::Command::SetChief(chief))
                if chief.self_learning.enabled
        ));

        assert!(run_connector(&state, Some("chief"), &["learning", "maybe"], &[], "").is_err());

        // Inspecting per-bot learning shows global toggle, provider/model, and active reviews.
        state.settings.chief.self_learning.enabled = true;
        state.settings.chief.self_learning.provider = "google".into();
        state.settings.chief.self_learning.model = "gemini-3-flash".into();
        state
            .learning
            .active_tasks
            .push(learning::bot_chat_task_id("bot-sol"));
        let Plan::Print(bot_learn_status) =
            run_connector(&state, Some("chief"), &["bot", "learning", "Sol"], &[], "").unwrap()
        else {
            panic!("expected Print for mh bot learning Sol");
        };
        assert!(
            bot_learn_status.contains("learning=true"),
            "{bot_learn_status}"
        );
        assert!(
            bot_learn_status.contains("active_reviews=1"),
            "{bot_learn_status}"
        );
        assert!(
            bot_learn_status.contains("provider=google"),
            "{bot_learn_status}"
        );
        assert!(
            bot_learn_status.contains("model=gemini-3-flash"),
            "{bot_learn_status}"
        );

        let Plan::Print(bot_list_learning) =
            run_connector(&state, Some("chief"), &["bot", "list"], &[], "").unwrap()
        else {
            panic!("expected Print for mh bot list");
        };
        assert!(
            bot_list_learning.contains("[learning]"),
            "{bot_list_learning}"
        );

        let Plan::Send { command, .. } = run_connector(
            &state,
            Some("chief"),
            &["bot", "handoff", "Sol", "Vera", "Audit landing copy"],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected SendBotHandoff");
        };
        assert!(matches!(
            command,
            mh_protocol::Command::Agents(mh_protocol::agents::Command::SendBotHandoff {
                from_bot,
                to_bot,
                ..
            }) if from_bot == "bot-sol" && to_bot == "bot-vera"
        ));

        let Plan::Print(watcher_list) = run_connector(
            &state,
            Some("chief"),
            &["watcher", "list", "--bot", "Sol"],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected watcher list");
        };
        assert!(watcher_list.contains("Stripe Alerts"), "{watcher_list}");

        let Plan::Print(reg_list) = run_connector(
            &state,
            Some("chief"),
            &["provider", "registry", "list"],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected registry list");
        };
        assert!(reg_list.contains("Claude Code"), "{reg_list}");
        assert!(!reg_list.to_lowercase().contains("acp"), "{reg_list}");

        let Plan::Send { command, .. } = run_connector(
            &state,
            Some("chief"),
            &["provider", "registry", "sync"],
            &[],
            "",
        )
        .unwrap() else {
            panic!("expected SyncRegistry");
        };
        assert!(matches!(
            command,
            mh_protocol::Command::Providers(mh_protocol::providers::Command::SyncRegistry)
        ));
    }

    #[test]
    fn bot_agents_and_completion_notices_are_inspectable_via_cli() {
        let mut st = state();
        let mut bot = st.agents.agents[0].clone();
        bot.id = "bot-ops".to_owned();
        bot.name = "Ops".to_owned();
        bot.parent = None;
        bot.bot = Some(mh_protocol::agents::BotConfig::default());
        bot.messages = vec![mh_protocol::agents::AgentMessage {
            id: "ac-1".to_owned(),
            sender: mh_protocol::agents::AgentMessageSender::Chief,
            text: String::new(),
            at: 2_000,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            agent_completion: Some(mh_protocol::agents::AgentCompletionNotice {
                agent_id: "nori-1".to_owned(),
                agent_name: "Nori".to_owned(),
                folder: "shield".to_owned(),
                task: "Audit balances".to_owned(),
                status: mh_protocol::agents::RunStatus::Done,
                duration_ms: Some(42_000),
                pr_number: Some(482),
                pr_url: Some("https://github.com/org/shield/pull/482".to_owned()),
                summary: "All balances verified.".to_owned(),
                at: 2_000,
            }),
            reply_to: None,
        }];
        st.agents.agents[0].parent = Some("bot-ops".to_owned());
        st.agents.agents.push(bot);

        let Plan::Print(agents_out) =
            run_in(&st, Some("chief"), &["bot", "agents", "Ops"]).unwrap()
        else {
            panic!("expected bot agents output");
        };
        assert!(agents_out.contains("nori-1"), "{agents_out}");
        assert!(agents_out.contains("Nori"), "{agents_out}");

        let Plan::Print(msgs_out) =
            run_in(&st, Some("chief"), &["bot", "messages", "Ops"]).unwrap()
        else {
            panic!("expected bot messages output");
        };
        assert!(msgs_out.contains("[agent finished: Nori"), "{msgs_out}");
        assert!(msgs_out.contains("PR #482"), "{msgs_out}");
        assert!(msgs_out.contains("All balances verified."), "{msgs_out}");

        // Archived deployed agents are hidden without --all and shown with --all.
        st.agents.agents[0].archived = true;
        let Plan::Print(empty_out) = run_in(&st, Some("chief"), &["bot", "agents", "Ops"]).unwrap()
        else {
            panic!("expected empty bot agents output");
        };
        assert!(
            empty_out.contains("no active deployed agents"),
            "{empty_out}"
        );
        let Plan::Print(all_out) =
            run_in(&st, Some("chief"), &["bot", "agents", "Ops", "--all"]).unwrap()
        else {
            panic!("expected all bot agents output");
        };
        assert!(all_out.contains("nori-1"), "{all_out}");
    }

    #[test]
    fn status_filters_auto_archived_agents_while_finished_all_resume_answer_and_messages_work() {
        let mut st = state();
        // Keep Nori (Status::Gate, active) and add an auto-archived Done agent + Failed agent.
        let mut done = st.agents.agents[0].clone();
        done.id = "koda-done".to_owned();
        done.name = "Koda".to_owned();
        done.status = mh_protocol::agents::Status::Done;
        done.archived = true;
        done.recovered = false;
        done.finished_at = Some(120_000);
        done.output = "PR #219".to_owned();
        done.answer = "Finished cleanly with PR #219.".to_owned();
        done.inspector = None;
        done.messages = vec![mh_protocol::agents::AgentMessage {
            id: "am-1".to_owned(),
            sender: mh_protocol::agents::AgentMessageSender::Agent,
            text: "Finished cleanly with PR #219.".to_owned(),
            at: 120_000,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            agent_completion: None,
            reply_to: None,
        }];
        let mut failed = done.clone();
        failed.id = "rina-failed".to_owned();
        failed.name = "Rina".to_owned();
        failed.status = mh_protocol::agents::Status::Failed;
        failed.output = "Stopped".to_owned();
        st.agents.agents.push(done);
        st.agents.agents.push(failed);

        // Default `mh status` shows only active/gate agents + hint for archived ones.
        let Plan::Print(active_out) = run_in(&st, None, &["status"]).unwrap() else {
            panic!("expected print");
        };
        assert!(active_out.contains("Nori"), "{active_out}");
        assert!(!active_out.contains("Koda"), "{active_out}");
        assert!(!active_out.contains("Rina"), "{active_out}");
        assert!(active_out.contains("--finished"), "{active_out}");

        // `mh status --finished` lists only auto-archived agents.
        let Plan::Print(fin_out) = run_in(&st, None, &["status", "--finished"]).unwrap() else {
            panic!("expected print");
        };
        assert!(!fin_out.contains("Nori"), "{fin_out}");
        assert!(fin_out.contains("Koda"), "{fin_out}");
        assert!(fin_out.contains("Rina"), "{fin_out}");

        // `mh status --all` lists both active and archived agents.
        let Plan::Print(all_out) = run_in(&st, None, &["status", "--all"]).unwrap() else {
            panic!("expected print");
        };
        assert!(all_out.contains("Nori"), "{all_out}");
        assert!(all_out.contains("Koda"), "{all_out}");
        assert!(all_out.contains("Rina"), "{all_out}");

        // `mh answer`, `mh messages`, and `mh resume` all work on auto-archived agents.
        let Plan::Print(ans_out) = run_in(&st, None, &["answer", "koda-done"]).unwrap() else {
            panic!("expected print");
        };
        assert_eq!(ans_out, "Finished cleanly with PR #219.");

        let Plan::Print(msg_out) = run_in(&st, None, &["messages", "koda-done"]).unwrap() else {
            panic!("expected print");
        };
        assert!(
            msg_out.contains("Finished cleanly with PR #219."),
            "{msg_out}"
        );

        assert_eq!(
            run_in(&st, None, &["resume", "koda-done"]).unwrap(),
            Plan::Send {
                command: AnyCommand::Agents(mh_protocol::agents::Command::Resume {
                    agent: "koda-done".into(),
                    text: None,
                }),
                done: "Recovered Koda back into the active list.".into(),
            }
        );
        assert_eq!(
            run_in(&st, None, &["resume", "koda-done", "Add tests"]).unwrap(),
            Plan::Send {
                command: AnyCommand::Agents(mh_protocol::agents::Command::Resume {
                    agent: "koda-done".into(),
                    text: Some("Add tests".into()),
                }),
                done: "Resumed Koda with your message.".into(),
            }
        );
    }

    #[test]
    fn activity_command_fetches_for_deployed_agents_and_skips_bots() {
        let mut state = WorkspaceState::default();
        let milo = mh_protocol::agents::Agent {
            id: "milo".into(),
            name: "Milo".into(),
            folder: "proj".into(),
            provider: "anthropic".into(),
            model: None,
            effort: None,
            task: "Build".into(),
            status: mh_protocol::agents::Status::Running,
            started_at: 1,
            finished_at: None,
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: mh_protocol::agents::AgentAvatar {
                shape: "milo".into(),
                color: "mint".into(),

                expression: None,
            },
            inspector: None,
            profile_id: None,
            group: None,
            activity: None,
            plan: Vec::new(),
            archived: false,
            recovered: false,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
            tool_count: 1,
            thinking_count: 1,
            activity_rev: 3,
            bot: None,
        };
        let mut sol = milo.clone();
        sol.id = "bot-sol".into();
        sol.name = "Sol".into();
        sol.tool_count = 0;
        sol.thinking_count = 0;
        sol.activity_rev = 0;
        sol.bot = Some(mh_protocol::agents::BotConfig::default());
        state.agents.agents.push(milo);
        state.agents.agents.push(sol);

        let Plan::FetchAgentActivity { agent_id, name } =
            run_connector(&state, Some("chief"), &["activity", "milo"], &[], "").unwrap()
        else {
            panic!("expected FetchAgentActivity");
        };
        assert_eq!(agent_id, "milo");
        assert_eq!(name, "Milo");

        let Plan::Print(bot_msg) =
            run_connector(&state, Some("chief"), &["activity", "Sol"], &[], "").unwrap()
        else {
            panic!("expected Print notice for bot");
        };
        assert!(bot_msg.contains("bot"), "{bot_msg}");

        let formatted = format_agent_activity(
            "Milo",
            &mh_protocol::history::AgentActivityResponse {
                agent_id: "milo".into(),
                tool_calls: vec![mh_protocol::history::AgentToolCall {
                    id: "tc-1".into(),
                    kind: mh_protocol::chat::ActivityKind::Running,
                    title: "cargo test".into(),
                    target: Some("mh-daemon".into()),
                    targets: vec!["mh-daemon".into()],
                    detail: Some("cargo test -p mh-daemon".into()),
                    output: Some("12 passed".into()),
                    status: mh_protocol::history::ToolCallStatus::Done,
                    started_at: 1_000,
                    finished_at: Some(2_500),
                    after_message: None,
                }],
                thinking: vec![mh_protocol::history::AgentThinkingSegment {
                    id: "th-1".into(),
                    text: "Reviewing daemon history routes.".into(),
                    started_at: 500,
                    finished_at: Some(1_000),
                    active: false,
                    after_message: None,
                }],
                subagents_count: 2,
                revision: 3,
            },
            3_000,
        );
        assert!(formatted.contains("1 tool call, 1 thinking segment, 2 subagents"));
        assert!(formatted.contains("cargo test"));
        assert!(formatted.contains("Reviewing daemon history routes."));
    }
}
