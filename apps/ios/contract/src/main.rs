use std::collections::BTreeMap;
use std::{env, fs, path::Path};

use mh_protocol::{
    ClientMsg, Command, Event, PROTOCOL_VERSION, ServerMsg, WorkspaceState, agents, browser, chat,
    connectors, envelope::ClientKind, journeys, learning, providers, push, settings,
};
use serde::Serialize;

#[derive(Serialize)]
struct Messages {
    client: Vec<ClientMsg>,
    server: Vec<ServerMsg>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum DomainState {
    Chat(chat::State),
    Agents(agents::State),
    Providers(providers::State),
    Learning(learning::State),
    Connectors(connectors::State),
    Browser(browser::State),
    Settings(Box<settings::State>),
    Journeys(journeys::State),
}

impl DomainState {
    fn touched(event: &Event, state: &WorkspaceState) -> Self {
        let state = state.clone();
        match event {
            Event::Chat(_) => Self::Chat(state.chat),
            Event::Agents(_) => Self::Agents(state.agents),
            Event::Providers(_) => Self::Providers(state.providers),
            Event::Learning(_) => Self::Learning(state.learning),
            Event::Connectors(_) => Self::Connectors(state.connectors),
            Event::Browser(_) => Self::Browser(state.browser),
            Event::Settings(_) => Self::Settings(Box::new(state.settings)),
            Event::Journeys(_) => Self::Journeys(state.journeys),
        }
    }
}

#[derive(Serialize)]
struct Step {
    event: Event,
    state: DomainState,
}

#[derive(Serialize)]
struct Reducers {
    start: WorkspaceState,
    steps: Vec<Step>,
}

#[derive(Serialize)]
struct PushCase {
    name: String,
    open: push::Target,
    sender: push::Sender,
}

#[derive(Serialize)]
struct PushContract {
    cases: Vec<PushCase>,
}

fn s(text: &str) -> String {
    text.to_owned()
}

fn message(id: &str, role: chat::Role) -> chat::Message {
    chat::Message {
        id: s(id),
        role,
        text: s("Van en marcha"),
        at: 1_798_360_920_000,
        routed: vec![s("tito"), s("nori")],
        reply_to: Some(s("m0")),
        audio: Some(chat::Audio {
            duration_ms: 4_200,
            transcript: Some(s("hola")),
        }),
        error: None,
        attachments: vec![chat::Attachment {
            id: s("a1.png"),
            kind: chat::AttachmentKind::Image,
            name: s("screen.png"),
            mime: s("image/png"),
            size: 12_345,
            path: s("/v1/chat/attachments/a1.png"),
        }],
    }
}

fn bare_message(id: &str) -> chat::Message {
    chat::Message {
        id: s(id),
        role: chat::Role::Owner,
        text: s("#shield agrega la política"),
        at: 1_798_360_921_000,
        routed: vec![],
        reply_to: None,
        audio: Some(chat::Audio {
            duration_ms: 900,
            transcript: None,
        }),
        error: Some(s("sin conexión")),
        attachments: vec![],
    }
}

fn diff() -> agents::FileDiff {
    let line = |kind, old_no, new_no, text: &str| agents::DiffLine {
        kind,
        old_no,
        new_no,
        text: s(text),
    };
    agents::FileDiff {
        path: s("supabase/migrations/0042_audit.sql"),
        additions: 1,
        deletions: 1,
        lines: vec![
            line(agents::LineKind::Hunk, None, None, "@@ -1,2 +1,2 @@"),
            line(agents::LineKind::Context, Some(1), Some(1), "begin;"),
            line(agents::LineKind::Del, Some(2), None, "using (true)"),
            line(
                agents::LineKind::Add,
                None,
                Some(2),
                "using (org_id = auth.org())",
            ),
        ],
    }
}

fn pull_request(mergeable: Option<bool>) -> agents::PullRequest {
    agents::PullRequest {
        number: 219,
        title: s("Idempotent webhook retry"),
        url: s("https://example.test/pr/219"),
        branch: s("feat/webhook"),
        base: s("main"),
        additions: 84,
        deletions: 31,
        checks_passed: 9,
        checks_total: 9,
        mergeable,
        updated_at: 1_798_360_900_000,
        files: vec![diff()],
        diff_omitted: false,
    }
}

fn shot(label: &str) -> agents::Shot {
    agents::Shot {
        label: s(label),
        caption: s("Checkout a 390px"),
        path: s("/v1/agents/tito/shots/after.png"),
        width: 390,
        height: 844,
    }
}

fn agent(id: &str, status: agents::Status, inspector: Option<agents::Inspector>) -> Event {
    Event::Agents(agents::Event::AgentUpserted(Box::new(agents::Agent {
        id: s(id),
        name: s(id),
        folder: s("shield"),
        provider: s("openai"),
        model: inspector.is_some().then(|| s("gpt-5-mini")),
        effort: None,
        task: s("RLS migration policies"),
        status,
        started_at: 1_798_360_800_000,
        finished_at: (status == agents::Status::Done).then_some(1_798_360_900_000),
        progress: (status == agents::Status::Running).then_some(78),
        output: s("SQL review"),
        answer: match status {
            agents::Status::Done => s("## Listo\n\n- **RLS** activo\n\n¿Lo aplico en `main`?"),
            _ => String::new(),
        },
        approved: id == "brisa",
        parent: id.strip_prefix("sub-").map(s),
        avatar: agents::AgentAvatar {
            shape: s("shield"),
            color: s("teal"),
            expression: (id == "milo").then(|| s("focused")),
        },
        inspector,
        profile_id: None,
        group: (id == "brisa").then(|| s("mango-harness")),
        activity: None,
        plan: if id == "milo" {
            vec![
                agents::PlanStep {
                    title: s("Read workspace state"),
                    status: agents::PlanStepStatus::Completed,
                },
                agents::PlanStep {
                    title: s("Run tests"),
                    status: agents::PlanStepStatus::InProgress,
                },
                agents::PlanStep {
                    title: s("Open pull request"),
                    status: agents::PlanStepStatus::Pending,
                },
            ]
        } else {
            Vec::new()
        },
        messages: Vec::new(),
        total_messages: 0,
        has_more_messages: false,
        archived: status == agents::Status::Done,
        recovered: false,
        tool_count: 0,
        thinking_count: 0,
        activity_rev: 0,
        bot: None,
    })))
}

fn agent_events() -> Vec<Event> {
    use agents::{Inspector, Status};
    let gate = agents::Gate {
        id: s("g-1"),
        title: s("Políticas RLS para auditoría"),
        summary: s("Nori necesita tu aprobación"),
        facts: vec![agents::GateFact {
            text: s("1 política permisiva eliminada"),
            warn: true,
        }],
        files: vec![diff()],
        requested_at: 1_798_360_850_000,
        diff_omitted: false,
    };
    let visual = |before, pr| agents::VisualEvidence {
        title: s("Checkout móvil"),
        summary: s("CTA alineado"),
        before,
        after: shot("Después"),
        notes: vec![s("sin overflow horizontal")],
        pr,
        files_changed: 2,
        checks_passed: 14,
        checks_total: 14,
    };
    vec![
        agent("nori", Status::Gate, Some(Inspector::Gate(gate))),
        agent(
            "brisa",
            Status::Done,
            Some(Inspector::Pr(pull_request(None))),
        ),
        agent(
            "tito",
            Status::Done,
            Some(Inspector::Visual(Box::new(visual(
                Some(shot("Antes")),
                Some(pull_request(Some(true))),
            )))),
        ),
        agent(
            "kira",
            Status::Failed,
            Some(Inspector::Visual(Box::new(visual(None, None)))),
        ),
        agent(
            "milo",
            Status::Running,
            Some(Inspector::Task {
                note: s("Compilando"),
            }),
        ),
        agent("sub-milo", Status::Planning, None),
        Event::Agents(agents::Event::AgentProgress {
            id: s("milo"),
            status: Status::Running,
            progress: Some(81),
            output: s("81%"),
        }),
        Event::Agents(agents::Event::AgentActivityUpdated {
            id: s("milo"),
            tool_count: 3,
            thinking_count: 1,
            activity_rev: 4,
        }),
        agent("nori", Status::Running, None),
        Event::Agents(agents::Event::GroupUpserted(Box::new(agents::Group {
            id: s("mango-harness"),
            name: s("Mango Harness"),
            rules: s("Coordinate releases cleanly"),
            project: Some(s("mango-harness")),
            is_bot_group: false,
            notifications: true,
            pinned: false,
            members: vec![s("nori"), s("brisa")],
            chief: Some(s("nori")),
            created_at: 1_798_360_800_000,
            updated_at: 1_798_360_950_000,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
        }))),
        Event::Agents(agents::Event::GroupMessageUpserted {
            group: s("mango-harness"),
            message: Box::new(agents::GroupMessage {
                id: s("gm-1"),
                sender: agents::GroupSender::Owner,
                text: s("Check the PR before I merge"),
                at: 1_798_360_950_000,
                attachments: Vec::new(),
                error: None,
                scheduled_run: None,
                reply_to: Some(s("gm-0")),
            }),
        }),
        Event::Agents(agents::Event::AgentUpserted(Box::new(agents::Agent {
            id: s("bot-sol"),
            name: s("Sol"),
            folder: s("sonata"),
            provider: s("google"),
            model: Some(s("gemini-3-pro")),
            effort: Some(s("high")),
            task: s("Growth analyst"),
            status: Status::Done,
            started_at: 1_798_360_800_000,
            finished_at: Some(1_798_360_900_000),
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: agents::AgentAvatar {
                shape: s("flower"),
                color: s("#b494f0"),
                expression: None,
            },
            inspector: None,
            profile_id: None,
            group: None,
            activity: None,
            plan: Vec::new(),
            archived: false,
            recovered: false,
            messages: vec![agents::AgentMessage {
                id: s("ac-1"),
                sender: agents::AgentMessageSender::Chief,
                text: String::new(),
                at: 1_798_360_890_000,
                attachments: Vec::new(),
                error: None,
                scheduled_run: None,
                reply_to: Some(s("am-0")),
                agent_completion: Some(agents::AgentCompletionNotice {
                    agent_id: s("nori-1"),
                    agent_name: s("Nori"),
                    folder: s("sonata"),
                    task: s("Audit spend metrics"),
                    status: agents::RunStatus::Done,
                    duration_ms: Some(42_000),
                    pr_number: Some(482),
                    pr_url: Some(s("https://github.com/org/sonata/pull/482")),
                    summary: s("Spend metrics audited and PR opened."),
                    at: 1_798_360_890_000,
                }),
            }],
            total_messages: 0,
            has_more_messages: false,
            tool_count: 0,
            thinking_count: 0,
            activity_rev: 0,
            bot: Some(agents::BotConfig {
                role: s("Growth analyst"),
                soul: s("Direct and concise."),
                instructions: String::new(),
                rules: s("Never edit production without approval."),
                expression: s("neutral"),
                notifications: true,
                paused: false,
                pinned: true,
                self_learning: true,
                override_local_setup: true,
                memories: vec![agents::BotMemory {
                    id: s("bm-1"),
                    text: s("Sonata lives at sonata.bynougat.com"),
                    source: agents::MemorySource::Bot,
                    category: learning::Category::Lesson,
                    from_agent: Some(s("builder")),
                    created_at: 1_798_360_800_000,
                    updated_at: 1_798_360_800_000,
                }],
                wiki: vec![agents::BotWikiEntry {
                    id: s("bw-1"),
                    title: s("Funnel metrics"),
                    content: s("Track activation daily."),
                    updated_by: Some(s("analyst")),
                    created_at: 1_798_360_800_000,
                    updated_at: 1_798_360_800_000,
                }],
            }),
        }))),
        Event::Agents(agents::Event::ScheduledTaskUpserted(Box::new(
            agents::ScheduledTask {
                id: s("task-morning"),
                name: s("Morning recap"),
                prompt: s("Summarize yesterday's spend and signups."),
                target: agents::TaskTarget::Bot {
                    bot_id: s("bot-sol"),
                },
                agent_profile: Some(s("analyst")),
                schedule: agents::TaskSchedule {
                    preset: agents::SchedulePreset::Weekdays,
                    days: vec![0, 1, 2, 3, 4],
                    hour: 9,
                    minute: 0,
                    interval_hours: None,
                    window_start_hour: None,
                    window_end_hour: None,
                    timezone: s("America/Mexico_City"),
                },
                enabled: true,
                notify: true,
                next_run_at: Some(1_798_440_000_000),
                last_run_at: Some(1_798_360_800_000),
                runs: vec![agents::TaskRun {
                    id: s("run-1"),
                    started_at: 1_798_360_800_000,
                    finished_at: Some(1_798_360_872_000),
                    duration_ms: Some(72_000),
                    status: agents::RunStatus::Done,
                    excerpt: s("Spend $217.87, 4 signups."),
                    message_id: Some(s("am-1")),
                }],
                created_at: 1_798_360_000_000,
                updated_at: 1_798_360_872_000,
            },
        ))),
        Event::Agents(agents::Event::GroupUpserted(Box::new(agents::Group {
            id: s("bot-group-growth"),
            name: s("Growth"),
            rules: s("Only mentioned bots reply."),
            project: Some(s("sonata")),
            members: vec![s("bot-sol")],
            chief: Some(s("bot-sol")),
            is_bot_group: true,
            notifications: false,
            pinned: true,
            created_at: 1_798_360_800_000,
            updated_at: 1_798_360_800_000,
            messages: vec![agents::GroupMessage {
                id: s("gm-notice"),
                sender: agents::GroupSender::Chief,
                text: String::new(),
                at: 1_798_360_800_000,
                attachments: Vec::new(),
                error: None,
                scheduled_run: Some(agents::ScheduledRunNotice {
                    task_id: s("task-group-pulse"),
                    task_name: s("Daily pulse"),
                    run_id: s("run-grp-1"),
                    at: 1_798_360_800_000,
                    status: agents::RunStatus::Done,
                }),
                reply_to: None,
            }],
            total_messages: 0,
            has_more_messages: false,
        }))),
        Event::Agents(agents::Event::ScheduledTaskUpserted(Box::new(
            agents::ScheduledTask {
                id: s("task-group-pulse"),
                name: s("Daily pulse"),
                prompt: s("Post daily growth pulse."),
                target: agents::TaskTarget::Group {
                    group_id: s("bot-group-growth"),
                    assignees: vec![s("bot-sol")],
                },
                agent_profile: None,
                schedule: agents::TaskSchedule::default(),
                enabled: true,
                notify: true,
                next_run_at: Some(1_798_440_000_000),
                last_run_at: None,
                runs: Vec::new(),
                created_at: 1_798_360_000_000,
                updated_at: 1_798_360_000_000,
            },
        ))),
        Event::Agents(agents::Event::ScheduledTaskRemoved {
            id: s("task-morning"),
        }),
        Event::Agents(agents::Event::BotsOrderUpdated {
            pinned: true,
            items: vec![agents::BotListItem::Group {
                id: s("bot-group-growth"),
            }],
        }),
        Event::Agents(agents::Event::BotsOrderUpdated {
            pinned: false,
            items: vec![agents::BotListItem::Bot { id: s("bot-sol") }],
        }),
        Event::Agents(agents::Event::AgentRemoved { id: s("milo") }),
        Event::Agents(agents::Event::AgentRemoved { id: s("missing") }),
    ]
}

fn chat_events() -> Vec<Event> {
    use chat::Event as E;
    [
        E::ChiefBusy(true),
        E::ChiefActivity(Some(chat::ChiefActivity {
            kind: chat::ActivityKind::Editing,
            target: Some(s("instructions.md")),
        })),
        E::ChiefSubagents(vec![chat::ChiefSubagent {
            id: s("sub-1"),
            name: s("Reviewer"),
            task: s("Audit protocol"),
            status: chat::SubagentRunStatus::Running,
            activity: Some(chat::ChiefActivity {
                kind: chat::ActivityKind::Reading,
                target: Some(s("chat.rs")),
            }),
            started_at: 1_798_360_820_000,
            finished_at: None,
        }]),
        E::MessageUpserted(bare_message("m1")),
        E::MessageUpserted(message("m2", chat::Role::Chief)),
        E::TextAppended {
            id: s("m2"),
            text: s(", cada uno en su worktree"),
        },
        E::TextAppended {
            id: s("missing"),
            text: s("x"),
        },
        E::MessageUpserted(message("m1", chat::Role::Owner)),
        E::MessageRemoved { id: s("m1") },
        E::ChiefBusy(false),
    ]
    .map(Event::Chat)
    .into()
}

fn provider_events() -> Vec<Event> {
    let provider = |id: &str,
                    usage: Option<providers::Usage>,
                    unavailable_reason: Option<providers::UnavailableReason>| {
        Event::Providers(providers::Event::ProviderUpserted(Box::new(
            providers::Provider {
                id: s(id),
                label: s(id),
                available: usage.is_some(),
                models: vec![s("claude-haiku-4.5")],
                model_names: BTreeMap::from([(s("claude-haiku-4.5"), s("Claude Haiku 4.5"))]),
                efforts: vec![],
                model_efforts: BTreeMap::new(),
                commands: vec![providers::ProviderCommand {
                    name: s("compact"),
                    description: s("Compact the conversation"),
                    input_hint: Some(s("[instructions]")),
                }],
                usage,
                unavailable_reason: unavailable_reason.map(Box::new),
            },
        )))
    };
    let usage = |used_pct, resets_at| {
        Some(providers::Usage {
            used_pct,
            window: s("5 h"),
            resets_at,
            windows: Vec::new(),
        })
    };
    vec![
        provider("anthropic", usage(68, Some(1_798_372_920_000)), None),
        provider(
            "google",
            None,
            Some(providers::UnavailableReason::old_cli("1.0.0", "1.6.1")),
        ),
        provider(
            "openai",
            None,
            Some(providers::UnavailableReason::new(
                providers::UnavailableCode::NotSupported,
            )),
        ),
        provider(
            "openai",
            usage(10, None),
            Some(providers::UnavailableReason::new(
                providers::UnavailableCode::NotSupported,
            )),
        ),
        provider("anthropic", usage(69, None), None),
        Event::Providers(providers::Event::ProviderUpserted(Box::new(
            providers::Provider {
                id: s("opencode"),
                label: s("OpenCode"),
                available: true,
                models: vec![
                    s("opencode/hy4-flash-free"),
                    s("opencode/deepseek-v4.1-flash-free"),
                    s("opencode/big-pickle"),
                ],
                model_names: BTreeMap::from([
                    (s("opencode/hy4-flash-free"), s("HY4 Flash Free")),
                    (
                        s("opencode/deepseek-v4.1-flash-free"),
                        s("DeepSeek V4.1 Flash Free"),
                    ),
                    (s("opencode/big-pickle"), s("Big Pickle")),
                ]),
                efforts: vec![s("high"), s("default"), s("none")],
                model_efforts: BTreeMap::from([
                    (
                        s("opencode/hy4-flash-free"),
                        vec![s("high"), s("default"), s("none")],
                    ),
                    (
                        s("opencode/deepseek-v4.1-flash-free"),
                        vec![s("max"), s("low"), s("high")],
                    ),
                    (s("opencode/big-pickle"), vec![]),
                ]),
                commands: vec![],
                usage: None,
                unavailable_reason: None,
            },
        ))),
        Event::Providers(providers::Event::RegistrySynced {
            entries: vec![providers::RegistryEntry {
                id: s("claude-code"),
                name: s("Claude Code"),
                version: s("1.4.2"),
                description: s("Anthropic coding agent"),
                command: s("claude"),
                installed: true,
                update_available: None,
            }],
            version: Some(s("v1")),
            synced_at: 1_798_360_920_000,
        }),
    ]
}

fn learning_events() -> Vec<Event> {
    use learning::Event as E;
    let entry = |id: &str, store, status| {
        E::EntryUpserted(learning::Entry {
            id: s(id),
            store,
            folder: s("shield"),
            category: learning::Category::Lesson,
            text: s("Agregar política DELETE para admin en RLS"),
            agent: (status == learning::EntryStatus::Saved).then(|| s("nori")),
            at: 1_798_360_880_000,
            status,
        })
    };
    let started = |agent: &str| E::ReviewStarted {
        agent: s(agent),
        provider: s("google"),
        model: s("gemini-3-flash"),
    };
    [
        started("tito"),
        started("nori"),
        started("tito"),
        entry(
            "mem-1",
            learning::Store::Memorias,
            learning::EntryStatus::Reviewing,
        ),
        entry(
            "wiki-1",
            learning::Store::Wiki,
            learning::EntryStatus::Saved,
        ),
        entry(
            "mem-1",
            learning::Store::Memorias,
            learning::EntryStatus::Saved,
        ),
        E::EntryRemoved { id: s("wiki-1") },
        E::ReviewFinished { agent: s("tito") },
    ]
    .map(Event::Learning)
    .into()
}

fn connector_events() -> Vec<Event> {
    use connectors::{Credential as C, Event as E};
    let server = |id: &str, transport, connected| {
        E::ServerUpserted(connectors::Server {
            id: s(id),
            name: s("Slack"),
            endpoint: s("mcp.slack.com/mcp"),
            added: true,
            transport,
            connected,
            exposed: connected,
            summary: String::new(),
            tools: vec![
                connectors::Tool {
                    name: s("slack_send_message_draft"),
                    description: s("Crear borrador para que el owner lo envíe"),
                    enabled: true,
                    blocked: false,
                },
                connectors::Tool {
                    name: s("slack_send_message"),
                    description: String::new(),
                    enabled: false,
                    blocked: false,
                },
            ],
            credentials: vec![C::ClientId, C::ClientSecret, C::Header(s("X-Api-Key"))],
            missing: if connected {
                Vec::new()
            } else {
                vec![
                    C::ClientSecret,
                    C::Token,
                    C::Variable(s("NOTES_TOKEN")),
                    C::Scopes,
                ]
            },
            authorization_url: (!connected).then(|| s("https://slack.com/oauth/v2/authorize")),
        })
    };
    let gateway = |status| E::Gateway {
        url: s("http://127.0.0.1:8080/mcp"),
        status,
    };
    [
        gateway(connectors::GatewayStatus::Down),
        gateway(connectors::GatewayStatus::Ready),
        server("slack", connectors::Transport::Remote, false),
        server("postgres", connectors::Transport::Stdio, false),
        server("slack", connectors::Transport::Remote, true),
        E::ServerRemoved { id: s("postgres") },
        E::WatcherUpserted(Box::new(connectors::Watcher {
            id: s("sentry-prod"),
            name: s("Sentry"),
            enabled: true,
            source: connectors::WatcherSource::Sentry,
            connector: s("Webhook · prod-errors"),
            filter: s("level:fatal OR error.unhandled"),
            events: vec![s("error")],
            channels: Vec::new(),
            debounce_secs: 30,
            poll_secs: 30,
            provider: s("anthropic"),
            model: s("claude-haiku-4.5"),
            effort: s("low"),
            routing: connectors::WatcherRouting::NotifyBot,
            bot_id: Some(s("bot-sol")),
            evaluator_agent: Some(s("triager")),
            summarize: true,
            update_active_agents: true,
            target_project: None,
            instructions: s("Leave a Slack draft if no fix needs delegation."),
            has_secret: true,
            status: connectors::WatcherStatus::Evaluating,
            grouped_events: 4,
            passed_count: 2,
            filtered_count: 5,
            recent_decisions: vec![connectors::WatcherDecision {
                id: s("wd-1"),
                source: s("sentry"),
                passed: true,
                summary: s("Elevated 500 error spike"),
                at: 1_798_360_910_000,
            }],
            last_summary: Some(s("Triaging production errors")),
            escalated_to: None,
            routed_agent: None,
            last_event_at: Some(1_798_360_910_000),
            last_evaluated_at: None,
        })),
        E::WatcherRemoved {
            id: s("sentry-prod"),
        },
    ]
    .map(Event::Connectors)
    .into()
}

fn browser_events() -> Vec<Event> {
    use browser::Event as E;
    let session = |agent: &str, controller| {
        E::SessionUpserted(browser::Session {
            agent: s(agent),
            url: s("https://app.kinal.mx/onboarding"),
            title: s("Kinal"),
            width: 1280,
            height: 800,
            controller,
            stream_path: format!("/v1/browser/{agent}/stream"),
        })
    };
    [
        session("nico", browser::Controller::Agent),
        session("milo", browser::Controller::Agent),
        session("nico", browser::Controller::Owner),
        E::SessionClosed { agent: s("milo") },
        E::McpPublished {
            path: Some(s("/v1/browser/{agent}/mcp")),
        },
    ]
    .map(Event::Browser)
    .into()
}

fn general(theme: settings::Theme) -> settings::General {
    settings::General {
        theme,
        auto_update: true,
        unified_sync: true,
        language: s("es"),
    }
}

fn chief() -> settings::Chief {
    settings::Chief {
        name: s("Chief"),
        avatar: settings::Avatar {
            expression: s("neutral"),
            shape: s("bean"),
            color: s("durazno"),
        },
        provider: s("anthropic"),
        effort: String::new(),
        instructions: s("Eres el Chief de Mango Harness."),
        self_learning: settings::SelfLearning {
            enabled: true,
            provider: s("google"),
            model: s("gemini-3-flash"),
        },
    }
}

fn project(id: &str, name: &str) -> settings::Project {
    settings::Project {
        id: s(id),
        name: s(name),
        path: s("~/code/shield"),
        instructions: s("# Shield"),
    }
}

fn rules() -> settings::Rules {
    settings::Rules {
        text: s("# Reglas de trabajo"),
        skill_path: s("~/skills/chief/SKILL.md"),
        skill_enabled: true,
        auto_compact: true,
        compact_threshold_pct: 80,
        override_local_setup: true,
        auto_update_providers: true,
    }
}

fn provider_config(default_model: &str) -> settings::ProviderConfig {
    settings::ProviderConfig {
        id: s("anthropic"),
        enabled: true,
        command: s("claude"),
        default_model: s(default_model),
        default_effort: String::new(),
    }
}

fn browser_settings() -> settings::BrowserSettings {
    settings::BrowserSettings {
        shared_profile: true,
        home_url: s("https://example.test"),
    }
}

fn device(id: &str, name: &str) -> settings::Device {
    settings::Device {
        id: s(id),
        name: s(name),
        paired_at: 1_798_360_100_000,
    }
}

fn settings_events() -> Vec<Event> {
    use settings::Event as E;
    [
        E::General(general(settings::Theme::Light)),
        E::General(general(settings::Theme::System)),
        E::General(general(settings::Theme::Dark)),
        E::Chief(chief()),
        E::ProjectUpserted(project("shield", "Shield")),
        E::ProjectUpserted(project("kinal-web", "Kinal web")),
        E::ProjectUpserted(project("shield", "Shield RLS")),
        E::ProjectRemoved { id: s("kinal-web") },
        E::Rules(rules()),
        E::Provider(provider_config("claude-haiku-4.5")),
        E::Provider(provider_config("claude-sonnet-5.6")),
        E::Browser(browser_settings()),
        E::DevicePaired(device("d-1", "iPhone")),
        E::DevicePaired(device("d-2", "iPhone viejo")),
        E::DevicePaired(device("d-1", "iPhone de Fer")),
        E::DeviceRevoked { id: s("d-2") },
    ]
    .map(Event::Settings)
    .into()
}

fn journey_events() -> Vec<Event> {
    use journeys::{Event as E, JourneyStatus};
    let journey = |id: &str, status, resolved| {
        E::JourneyUpserted(journeys::Journey {
            id: s(id),
            title: s("Kinal · Onboarding web"),
            platform: journeys::Platform::DesktopWeb,
            status,
            updated_at: 1_798_360_200_000,
            screens: vec![journeys::Screen {
                id: s("cuenta"),
                title: s("Cuenta"),
                subtitle: s("Correo o Google"),
                dark: Some(s("/v1/journeys/kinal/cuenta-dark.png")),
                light: None,
                next_label: Some(s("Continuar")),
                dark_size: Some([1440, 900]),
                light_size: None,
            }],
            branches: vec![journeys::Branch {
                id: s("error"),
                from: s("cuenta"),
                title: s("Error"),
                action: s("Correo inválido"),
                screens: vec![s("cuenta")],
            }],
            comments: vec![journeys::Comment {
                id: s("kn-c1"),
                screen: s("cuenta"),
                screens: Vec::new(),
                pin_x: 0.63,
                pin_y: 0.5,
                bulk: false,
                author: s("Fernando"),
                body: s("El paso de empresa sobra."),
                at: 1_798_360_100_000,
                resolved,
                replies: vec![journeys::Reply {
                    author: s("Chief"),
                    body: s("Listo."),
                    at: 1_798_360_150_000,
                    by_agent: true,
                    delivered: true,
                }],
                by_agent: false,
                delivered: true,
            }],
            published_by: None,
        })
    };
    [
        journey("kinal", JourneyStatus::Review, false),
        journey("shield", JourneyStatus::Changes, false),
        journey("harness", JourneyStatus::Published, true),
        journey("kinal", JourneyStatus::Approved, true),
        E::JourneyRemoved { id: s("shield") },
    ]
    .map(Event::Journeys)
    .into()
}

fn commands() -> Vec<Command> {
    let agent = || s("nori");
    let shot_file = |label: &str| agents::ShotFile {
        file: s("after.png"),
        label: s(label),
        caption: s("Checkout a 390px"),
    };
    let mut all: Vec<Command> = Vec::new();
    all.extend(
        [
            chat::Command::Send {
                text: s("#shield agrega la política"),
                reply_to: None,
                attachments: vec![],
            },
            chat::Command::SendAudio {
                mime: s("audio/webm;codecs=opus"),
                data_b64: s("AAECAw=="),
                duration_ms: 4_200,
                reply_to: Some(s("m2")),
            },
            chat::Command::Edit {
                id: s("m1"),
                text: s("mejor así"),
            },
            chat::Command::Regenerate { id: s("m2") },
            chat::Command::Stop,
        ]
        .map(Command::Chat),
    );
    all.extend(
        [
            agents::Command::Dispatch {
                project: s("shield"),
                task: s("RLS"),
                provider: Some(s("openai")),
                model: None,
                effort: None,
                agent_profile: None,
                name: None,
                avatar: None,
                parent: None,
            },
            agents::Command::SetEffort {
                agent: agent(),
                effort: s("high"),
            },
            agents::Command::SendMessage {
                agent: agent(),
                text: s("Looks good, ship it"),
                attachments: vec![],
                reply_to: Some(s("am-0")),
            },
            agents::Command::ApproveGate {
                agent: agent(),
                gate: Some(s("g-1")),
            },
            agents::Command::RequestChanges {
                agent: agent(),
                gate: Some(s("g-1")),
                note: s("Falta DELETE solo para admin"),
            },
            agents::Command::RequestChangesAudio {
                agent: agent(),
                gate: Some(s("g-1")),
                mime: s("audio/mp4"),
                data_b64: s("AAECAw=="),
                reply_to: None,
            },
            agents::Command::Stop { agent: agent() },
            agents::Command::Dismiss { agent: agent() },
            agents::Command::Resume {
                agent: agent(),
                text: Some(s("Continue")),
            },
            agents::Command::Report {
                agent: agent(),
                progress: Some(40),
                output: None,
            },
            agents::Command::OpenGate(Box::new(agents::GateRequest {
                agent: agent(),
                title: s("RLS"),
                summary: s("Revisar"),
                facts: vec![],
                paths: vec![s("supabase/migrations")],
            })),
            agents::Command::AttachPr { agent: agent() },
            agents::Command::AttachEvidence(Box::new(agents::EvidenceRequest {
                agent: agent(),
                title: s("Checkout"),
                summary: s("CTA alineado"),
                before: Some(shot_file("Antes")),
                after: shot_file("Después"),
                notes: vec![],
            })),
            agents::Command::UpsertGroup {
                id: None,
                name: s("Release crew"),
                rules: Some(s("Coordinate releases cleanly")),
                project: Some(s("mango-harness")),
                members: vec![s("reviewer"), s("builder")],
                chief: Some(s("reviewer")),
                is_bot_group: false,
                notifications: None,
            },
            agents::Command::RemoveGroup {
                id: s("release-crew"),
            },
            agents::Command::SendGroupMessage {
                group: s("release-crew"),
                text: s("Check the PR"),
                attachments: vec![],
                reply_to: Some(s("gm-1")),
            },
            agents::Command::SendGroupAudio {
                group: s("release-crew"),
                mime: s("audio/mp4"),
                data_b64: s("AAECAw=="),
                reply_to: None,
            },
            agents::Command::UpsertBot(Box::new(agents::BotInput {
                id: None,
                name: s("Sol"),
                role: s("Growth analyst"),
                folder: s("sonata"),
                provider: s("google"),
                model: Some(s("gemini-3-pro")),
                effort: Some(s("high")),
                shape: s("flower"),
                color: s("#b494f0"),
                expression: s("neutral"),
                soul: s("Direct and concise."),
                instructions: String::new(),
                rules: Some(s("Stay concise.")),
                notifications: true,
                paused: None,
                pinned: Some(true),
                self_learning: Some(true),
                override_local_setup: Some(true),
            })),
            agents::Command::SetBotPaused {
                id: s("bot-sol"),
                paused: true,
            },
            agents::Command::SetBotNotifications {
                id: s("bot-sol"),
                notifications: false,
            },
            agents::Command::SetBotPinned {
                id: s("bot-sol"),
                pinned: true,
            },
            agents::Command::SetGroupPinned {
                id: s("bot-group-growth"),
                pinned: true,
            },
            agents::Command::ReorderBots {
                pinned: true,
                items: vec![agents::BotListItem::Group {
                    id: s("bot-group-growth"),
                }],
            },
            agents::Command::AssignBotToGroup {
                bot: s("bot-sol"),
                group: s("bot-group-growth"),
                position: Some(0),
            },
            agents::Command::RemoveBotFromGroup {
                bot: s("bot-sol"),
                group: s("bot-group-growth"),
            },
            agents::Command::ReorderGroupMembers {
                group: s("bot-group-growth"),
                members: vec![s("bot-sol")],
            },
            agents::Command::SetBotProvider {
                id: s("bot-sol"),
                provider: s("google"),
                model: Some(s("gemini-3-pro")),
                effort: Some(s("high")),
            },
            agents::Command::UpsertBotMemory {
                bot: s("bot-sol"),
                id: None,
                text: s("Remember Sonata funnel"),
                source: Some(agents::MemorySource::Owner),
                category: Some(learning::Category::Decision),
                from_agent: Some(s("analyst")),
            },
            agents::Command::RemoveBotMemory {
                bot: s("bot-sol"),
                id: s("bm-1"),
            },
            agents::Command::UpsertBotWiki {
                bot: s("bot-sol"),
                id: None,
                title: s("Funnel"),
                content: s("Activation target is 35%."),
                updated_by: Some(s("analyst")),
            },
            agents::Command::RemoveBotWiki {
                bot: s("bot-sol"),
                id: s("bw-1"),
            },
            agents::Command::SetBotRules {
                id: s("bot-sol"),
                rules: s("Always validate data."),
                override_local_setup: Some(true),
            },
            agents::Command::SetBotSelfLearning {
                id: s("bot-sol"),
                enabled: true,
            },
            agents::Command::SendBotHandoff {
                from_bot: s("bot-sol"),
                to_bot: s("bot-vera"),
                text: s("Please review Q2 copy."),
            },
            agents::Command::UpsertScheduledTask(Box::new(agents::ScheduledTaskInput {
                id: None,
                name: s("Morning recap"),
                prompt: s("Summarize yesterday."),
                target: agents::TaskTarget::Bot {
                    bot_id: s("bot-sol"),
                },
                agent_profile: Some(s("analyst")),
                schedule: agents::TaskSchedule {
                    preset: agents::SchedulePreset::Weekdays,
                    days: vec![0, 1, 2, 3, 4],
                    hour: 9,
                    minute: 0,
                    interval_hours: None,
                    window_start_hour: None,
                    window_end_hour: None,
                    timezone: s("America/Mexico_City"),
                },
                enabled: true,
                notify: true,
            })),
            agents::Command::SetScheduledTaskEnabled {
                id: s("task-morning"),
                enabled: false,
            },
            agents::Command::RunScheduledTaskNow {
                id: s("task-morning"),
            },
            agents::Command::RemoveScheduledTask {
                id: s("task-morning"),
            },
            agents::Command::UpsertGroup {
                id: Some(s("bot-group-growth")),
                name: s("Growth"),
                members: vec![s("bot-sol")],
                chief: Some(s("bot-sol")),
                rules: Some(s("Only mentioned bots reply.")),
                project: Some(s("sonata")),
                is_bot_group: true,
                notifications: Some(false),
            },
            agents::Command::UpsertScheduledTask(Box::new(agents::ScheduledTaskInput {
                id: None,
                name: s("Daily pulse"),
                prompt: s("Post daily growth pulse."),
                target: agents::TaskTarget::Group {
                    group_id: s("bot-group-growth"),
                    assignees: vec![s("bot-sol")],
                },
                agent_profile: None,
                schedule: agents::TaskSchedule {
                    preset: agents::SchedulePreset::Weekdays,
                    days: vec![0, 1, 2, 3, 4],
                    hour: 9,
                    minute: 0,
                    interval_hours: None,
                    window_start_hour: None,
                    window_end_hour: None,
                    timezone: s("America/Mexico_City"),
                },
                enabled: true,
                notify: true,
            })),
            agents::Command::RemoveBot { id: s("bot-sol") },
        ]
        .map(Command::Agents),
    );
    all.push(Command::Providers(providers::Command::RefreshUsage));
    all.push(Command::Providers(providers::Command::SyncRegistry));
    all.push(Command::Providers(
        providers::Command::InstallRegistryProvider {
            id: s("claude-code"),
        },
    ));
    all.push(Command::Providers(
        providers::Command::UpdateRegistryProvider {
            id: s("claude-code"),
        },
    ));
    all.push(Command::Learning(learning::Command::Add {
        store: learning::Store::Memorias,
        folder: s("shield"),
        category: learning::Category::Decision,
        text: s("Use strict RLS policies"),
    }));
    all.push(Command::Learning(learning::Command::Forget {
        id: s("mem-1"),
    }));
    all.extend(
        [
            connectors::Command::Connect {
                server: s("linear"),
                credentials: Default::default(),
            },
            connectors::Command::Connect {
                server: s("slack"),
                credentials: connectors::Credentials {
                    client_id: Some(s("id-1")),
                    client_secret: Some("secret-1".into()),
                    scopes: Some(vec![s("search:read")]),
                    ..Default::default()
                },
            },
            connectors::Command::CompleteAuthorization {
                callback_url: s("http://127.0.0.1:4870/callback?code=abc"),
            },
            connectors::Command::Disconnect {
                server: s("linear"),
            },
            connectors::Command::AddServer {
                name: None,
                target: s("https://mcp.example.test"),
                credentials: Default::default(),
            },
            connectors::Command::AddServer {
                name: Some(s("Notas")),
                target: s("npx notes-mcp"),
                credentials: connectors::Credentials {
                    token: Some("token-1".into()),
                    headers: [(s("X-Api-Key"), "key-1".into())].into(),
                    variables: [(s("NOTES_TOKEN"), "value-1".into())].into(),
                    ..Default::default()
                },
            },
            connectors::Command::SetExposed {
                server: s("slack"),
                exposed: true,
            },
            connectors::Command::SetToolEnabled {
                server: s("slack"),
                tool: s("slack_read_channel"),
                enabled: false,
            },
            connectors::Command::UpsertWatcher(Box::new(connectors::WatcherConfig {
                id: s("sentry-prod"),
                name: s("Sentry"),
                enabled: true,
                source: connectors::WatcherSource::Sentry,
                connector: s("Webhook · prod-errors"),
                filter: s("level:fatal OR error.unhandled"),
                events: Some(vec![s("error")]),
                channels: Some(Vec::new()),
                debounce_secs: 30,
                poll_secs: Some(30),
                provider: s("anthropic"),
                model: s("claude-haiku-4.5"),
                effort: s("low"),
                routing: connectors::WatcherRouting::NotifyBot,
                bot_id: Some(s("bot-sol")),
                evaluator_agent: Some(s("triager")),
                summarize: Some(true),
                update_active_agents: Some(true),
                target_project: None,
                instructions: Some(s("Leave a Slack draft if no fix needs delegation.")),
                secret: Some("whsec-1".into()),
            })),
            connectors::Command::SetWatcherEnabled {
                id: s("sentry-prod"),
                enabled: false,
            },
            connectors::Command::RemoveWatcher {
                id: s("sentry-prod"),
            },
        ]
        .map(Command::Connectors),
    );
    all.extend(
        [
            browser::Command::TakeControl { agent: s("nico") },
            browser::Command::ReleaseControl { agent: s("nico") },
            browser::Command::Navigate {
                agent: s("nico"),
                action: browser::Navigation::Back,
            },
            browser::Command::Close { agent: s("nico") },
        ]
        .map(Command::Browser),
    );
    all.extend(
        [
            settings::Command::SetGeneral(general(settings::Theme::System)),
            settings::Command::SetChief(chief()),
            settings::Command::UpsertAgent(settings::AgentProfile {
                id: s("builder"),
                name: s("Builder"),
                avatar: settings::Avatar {
                    expression: s("happy"),
                    shape: s("pocket"),
                    color: s("#a3e0df"),
                },
                provider: s("anthropic"),
                model: s("claude-sonnet-4-5"),
                effort: s("high"),
                instructions: s("Write clean code with tests."),
                default_project: Some(s("shield")),
            }),
            settings::Command::RemoveAgent { id: s("builder") },
            settings::Command::UpsertProject(project("shield", "Shield")),
            settings::Command::RemoveProject { id: s("shield") },
            settings::Command::SetRules(rules()),
            settings::Command::SetProvider(provider_config("claude-haiku-4.5")),
            settings::Command::SetBrowser(browser_settings()),
            settings::Command::RevokeDevice { id: s("d-2") },
        ]
        .map(Command::Settings),
    );
    all.extend(
        [
            journeys::Command::AddComment {
                journey: s("kinal"),
                screen: s("cuenta"),
                screens: Vec::new(),
                pin_x: 0.25,
                pin_y: 0.75,
                bulk: false,
                body: s("Más corto"),
            },
            journeys::Command::Reply {
                journey: s("kinal"),
                comment: s("kn-c1"),
                body: s("Va"),
            },
            journeys::Command::Resolve {
                journey: s("kinal"),
                comment: s("kn-c1"),
            },
            journeys::Command::Reopen {
                journey: s("kinal"),
                comment: s("kn-c1"),
            },
            journeys::Command::DeleteComment {
                journey: s("kinal"),
                comment: s("kn-c1"),
            },
            journeys::Command::SendComments {
                journey: s("kinal"),
            },
            journeys::Command::Remove {
                journey: s("kinal"),
            },
        ]
        .map(Command::Journeys),
    );
    all.extend(
        [
            push::Command::Register {
                device: s("d-1"),
                token: s("aa11"),
                environment: push::Environment::Production,
            },
            push::Command::Unregister { device: s("d-1") },
        ]
        .map(Command::Push),
    );
    all
}

fn main() {
    let events: Vec<Event> = [
        chat_events(),
        agent_events(),
        provider_events(),
        learning_events(),
        connector_events(),
        browser_events(),
        settings_events(),
        journey_events(),
    ]
    .concat();

    let start = WorkspaceState::default();
    let mut state = start.clone();
    let steps: Vec<Step> = events
        .into_iter()
        .map(|event| {
            state.apply(&event);
            let state = DomainState::touched(&event, &state);
            Step { event, state }
        })
        .collect();

    let mut client: Vec<ClientMsg> = [None, Some(41)]
        .into_iter()
        .zip([ClientKind::Mobile, ClientKind::Desktop])
        .map(|(last_seq, client)| ClientMsg::Hello {
            protocol: PROTOCOL_VERSION,
            build: s("0.1.0"),
            client,
            client_id: s("phone-1"),
            last_seq,
        })
        .collect();
    client.extend(
        (1..)
            .zip(commands())
            .map(|(id, command)| ClientMsg::Command { id, command }),
    );
    client.push(ClientMsg::SetActive { active: true });
    let server = vec![
        ServerMsg::Welcome {
            protocol: PROTOCOL_VERSION,
            build: s("0.1.0"),
        },
        ServerMsg::UpdateRequired { build: s("0.2.0") },
        ServerMsg::Snapshot {
            seq: 41,
            state: Box::new(state),
        },
        ServerMsg::Event {
            seq: 42,
            event: steps[0].event.clone(),
        },
        ServerMsg::Reply { id: 1, error: None },
        ServerMsg::Reply {
            id: 2,
            error: Some(s("not found: nori")),
        },
        ServerMsg::PairingLink {
            id: 3,
            link: s("mangoharness://connect?url=http%3A%2F%2F100.64.0.7%3A4870&code=abc"),
            expires_at: 1_798_361_500_000,
        },
    ];

    let dir = env::args().nth(1).expect("usage: ios-contract <out dir>");
    let save = |name: &str, json: String| {
        fs::write(Path::new(&dir).join(name), json + "\n").expect("write contract file");
    };
    save(
        "messages.json",
        serde_json::to_string_pretty(&Messages { client, server }).expect("messages"),
    );
    save(
        "reducers.json",
        serde_json::to_string(&Reducers { start, steps }).expect("reducers"),
    );
    let push_cases = PushContract {
        cases: vec![
            PushCase {
                name: s("chief_reply"),
                open: push::Target::Chat {
                    message: Some(s("m-1")),
                },
                sender: push::Sender::Chief {
                    chief: settings::Avatar {
                        expression: s("feliz"),
                        shape: s("bean"),
                        color: s("durazno"),
                    },
                },
            },
            PushCase {
                name: s("agent_gate"),
                open: push::Target::Agent {
                    agent: s("nori"),
                    gate: Some(s("g-1")),
                },
                sender: push::Sender::Agent {
                    agent: s("nori"),
                    avatar: None,
                },
            },
            PushCase {
                name: s("agent_gate_profile"),
                open: push::Target::Agent {
                    agent: s("builder-1"),
                    gate: Some(s("g-2")),
                },
                sender: push::Sender::Agent {
                    agent: s("tito"),
                    avatar: Some(settings::Avatar {
                        expression: s("focused"),
                        shape: s("pocket"),
                        color: s("#a3e0df"),
                    }),
                },
            },
            PushCase {
                name: s("bot_direct"),
                open: push::Target::Bot {
                    bot: s("bot-ops"),
                    message: Some(s("am-1")),
                },
                sender: push::Sender::Bot {
                    bot: push::BotSender {
                        id: Some(s("bot-ops")),
                        name: Some(s("Ops")),
                        shape: s("star"),
                        color: s("#f29191"),
                        expression: s("worried"),
                        group: None,
                        group_name: None,
                    },
                },
            },
            PushCase {
                name: s("bot_group"),
                open: push::Target::BotGroup {
                    bot_group: s("grp-growth"),
                    bot: Some(s("bot-luna")),
                    message: Some(s("gm-1")),
                },
                sender: push::Sender::Bot {
                    bot: push::BotSender {
                        id: Some(s("bot-luna")),
                        name: Some(s("Luna")),
                        shape: s("flower"),
                        color: s("#b494f0"),
                        expression: s("happy"),
                        group: Some(s("grp-growth")),
                        group_name: Some(s("Growth")),
                    },
                },
            },
            PushCase {
                name: s("deployed_group"),
                open: push::Target::Group {
                    group: s("release-crew"),
                    message: Some(s("gm-2")),
                },
                sender: push::Sender::Chief {
                    chief: settings::Avatar {
                        expression: s("neutral"),
                        shape: s("bean"),
                        color: s("durazno"),
                    },
                },
            },
        ],
    };
    save(
        "push.json",
        serde_json::to_string_pretty(&push_cases).expect("push contract"),
    );
}
