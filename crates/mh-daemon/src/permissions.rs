use axum::Extension;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use mh_core::Sender;
use mh_protocol::{
    AgentId, Command, Event, ServerMsg, WorkspaceState, agents, connectors, journeys, learning,
};
use percent_encoding::percent_decode_str;

use crate::auth::Caller;

const CHIEF: &str = "chief";
pub const PAIRING: &str = "agents cannot pair a phone";
const SETTINGS: &str = "agents cannot change settings";
const CONNECTORS: &str = "agents cannot change connectors";
const PROVIDERS: &str = "agents cannot refresh providers";
const BROWSER: &str = "agents cannot send browser commands";
const PUSH: &str = "agents cannot change which phones are notified";
const FORGET: &str = "only the owner and the Chief delete what was learned";
const REMOVE_JOURNEY: &str = "only the owner and the Chief delete a journey";
const SEND_COMMENTS: &str = "only the owner sends journey comments";
const DELETE_COMMENT: &str = "only the owner deletes a journey comment";
const CHAT: &str = "only the owner writes in the chat";
const DECISION: &str = "only the owner and the Chief decide on an agent's work";
const OTHER_AGENT: &str = "an agent only reports its own work";
const NO_SUBAGENT_DISPATCH: &str =
    "deployed agents cannot dispatch subagents; mh dispatch only deploys top-level agents";
const GROUP_CHIEF: &str = "only the Group Chief can message the members of its group";

pub async fn limit_agents(
    Extension(caller): Extension<Caller>,
    request: Request,
    next: Next,
) -> Response {
    match caller {
        Caller::Agent { id, .. } if !may_open(&id, request.method(), request.uri().path()) => {
            (StatusCode::FORBIDDEN, "agents cannot open this path").into_response()
        }
        _ => next.run(request).await,
    }
}

fn may_open(agent: &str, method: &Method, path: &str) -> bool {
    if agent == CHIEF {
        return match path.split('/').collect::<Vec<_>>()[..] {
            ["", "v1", "ws"]
            | ["", "v1", "who"]
            | ["", "v1", "machines"]
            | ["", "v1", "fs", "list"] => true,
            ["", "v1", "fs", "media", "info"] => method == Method::GET,
            ["", "v1", "journeys"] | ["", "v1", "journeys", _] | ["", "v1", "journeys", _, _] => {
                matches!(
                    *method,
                    Method::GET | Method::POST | Method::PUT | Method::DELETE
                )
            }
            ["", "v1", "agents", _, "evidence", _] => method == Method::GET,
            ["", "v1", "sessions"] | ["", "v1", "push", "status"] => method == Method::GET,
            ["", "v1", "attachments"] | ["", "v1", "attachments", _] => {
                matches!(*method, Method::GET | Method::POST)
            }
            ["", "v1", "browser", _, ..] => true,
            _ => false,
        };
    }
    match path.split('/').collect::<Vec<_>>()[..] {
        ["", "v1", "ws"] => true,
        ["", "v1", "browser", owner, "mcp"] => {
            percent_decode_str(owner).eq(agent.as_bytes().iter().copied())
        }
        ["", "v1", "journeys", _] => method == Method::PUT,
        ["", "v1", "journeys", _, _] => method == Method::GET,
        ["", "v1", "attachments", _] => method == Method::GET,
        _ => false,
    }
}

pub fn hide_logins(message: &mut ServerMsg) {
    let servers = match message {
        ServerMsg::Snapshot { state, .. } => state.connectors.servers.as_mut_slice(),
        ServerMsg::Event {
            event: Event::Connectors(connectors::Event::ServerUpserted(server)),
            ..
        } => std::slice::from_mut(server),
        _ => &mut [],
    };
    for server in servers {
        server.authorization_url = None;
    }
}

pub fn refusal(sender: &Sender, command: &Command, state: &WorkspaceState) -> Option<&'static str> {
    let Sender::Agent(sender) = sender else {
        return None;
    };
    let is_chief = sender == CHIEF;
    if is_chief {
        return match command {
            Command::Chat(_) => Some(CHAT),
            Command::Push(_) => Some(PUSH),
            Command::Settings(_)
            | Command::Connectors(_)
            | Command::Providers(_)
            | Command::Browser(_)
            | Command::Learning(_)
            | Command::Journeys(_)
            | Command::Agents(_) => None,
        };
    }
    match command {
        Command::Settings(_) => Some(SETTINGS),
        Command::Connectors(_) => Some(CONNECTORS),
        Command::Providers(_) => Some(PROVIDERS),
        Command::Browser(_) => Some(BROWSER),
        Command::Push(_) => Some(PUSH),
        Command::Chat(_) => Some(CHAT),
        Command::Learning(learning::Command::Add { .. }) => None,
        Command::Learning(learning::Command::Forget { .. }) => Some(FORGET),
        Command::Journeys(command) => match command {
            journeys::Command::Remove { .. } => Some(REMOVE_JOURNEY),
            journeys::Command::SendComments { .. } => Some(SEND_COMMENTS),
            journeys::Command::DeleteComment { .. } => Some(DELETE_COMMENT),
            journeys::Command::AddComment { .. }
            | journeys::Command::Reply { .. }
            | journeys::Command::Resolve { .. }
            | journeys::Command::Reopen { .. } => None,
        },
        Command::Agents(command) => refusal_to_deployed(sender, command, state),
    }
}

fn refusal_to_deployed(
    sender: &AgentId,
    command: &agents::Command,
    state: &WorkspaceState,
) -> Option<&'static str> {
    use agents::Command;
    let reported = match command {
        Command::Dispatch { .. } => {
            return Some(NO_SUBAGENT_DISPATCH);
        }
        Command::SendMessage { agent, .. } => {
            return (!group_chief_may_message(state, sender, agent)).then_some(GROUP_CHIEF);
        }
        Command::SendGroupMessage { group, .. } => {
            return (!group_chief_of(state, sender, group)).then_some(GROUP_CHIEF);
        }
        Command::UpsertBotMemory { bot, .. } | Command::RemoveBotMemory { bot, .. } => bot,
        Command::ApproveGate { .. }
        | Command::RequestChanges { .. }
        | Command::RequestChangesAudio { .. }
        | Command::SendGroupAudio { .. }
        | Command::SetEffort { .. }
        | Command::Stop { .. }
        | Command::Resume { .. }
        | Command::Dismiss { .. }
        | Command::UpsertGroup { .. }
        | Command::RemoveGroup { .. }
        | Command::UpsertBot(_)
        | Command::RemoveBot { .. }
        | Command::SetBotPaused { .. }
        | Command::SetBotNotifications { .. }
        | Command::SetBotPinned { .. }
        | Command::SetGroupPinned { .. }
        | Command::ReorderBots { .. }
        | Command::AssignBotToGroup { .. }
        | Command::RemoveBotFromGroup { .. }
        | Command::ReorderGroupMembers { .. }
        | Command::SetBotProvider { .. }
        | Command::UpsertScheduledTask(_)
        | Command::RemoveScheduledTask { .. }
        | Command::SetScheduledTaskEnabled { .. }
        | Command::RunScheduledTaskNow { .. } => return Some(DECISION),
        Command::Report { agent, .. } | Command::AttachPr { agent } => agent,
        Command::OpenGate(request) => &request.agent,
        Command::AttachEvidence(request) => &request.agent,
    };
    (reported != sender).then_some(OTHER_AGENT)
}

fn is_group_chief(state: &WorkspaceState, sender: &str, group: &agents::Group) -> bool {
    match state.agents.agents.iter().find(|agent| agent.id == sender) {
        Some(agent) => state.agents.agent_is_group_chief(agent, group),
        None => group.chief.as_deref() == Some(sender),
    }
}

fn group_chief_of(state: &WorkspaceState, sender: &str, group: &str) -> bool {
    state.agents.groups.iter().any(|item| {
        is_group_chief(state, sender, item)
            && (item.id == group || item.name.eq_ignore_ascii_case(group))
    })
}

fn group_chief_may_message(state: &WorkspaceState, sender: &str, target: &str) -> bool {
    let agents = &state.agents;
    agents.groups.iter().any(|group| {
        if !is_group_chief(state, sender, group) {
            return false;
        }
        let target_agent = agents
            .agents
            .iter()
            .find(|agent| agent.id == target)
            .or_else(|| {
                agents.agents.iter().find(|agent| {
                    agents.agent_in_group(group, agent) && agent.name.eq_ignore_ascii_case(target)
                })
            });
        match target_agent {
            Some(agent) => agents.agent_in_group(group, agent),
            None => {
                group
                    .members
                    .iter()
                    .any(|member| member.eq_ignore_ascii_case(target))
                    || group.chief.as_deref() == Some(target)
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::Body;
    use axum::middleware::from_fn;
    use axum::routing::{any, get};
    use mh_protocol::{browser, chat, providers, push, settings};
    use tower::ServiceExt;

    use super::*;

    fn agent(id: &str) -> Sender {
        Sender::Agent(id.into())
    }

    fn to_agents(command: agents::Command) -> Command {
        Command::Agents(command)
    }

    fn shared() -> Vec<Command> {
        vec![
            Command::Journeys(journeys::Command::AddComment {
                journey: "login".into(),
                screen: "form".into(),
                screens: Vec::new(),
                pin_x: 0.5,
                pin_y: 0.5,
                bulk: false,
                body: "smaller".into(),
            }),
            Command::Journeys(journeys::Command::Reply {
                journey: "login".into(),
                comment: "c1".into(),
                body: "done".into(),
            }),
            Command::Journeys(journeys::Command::Resolve {
                journey: "login".into(),
                comment: "c1".into(),
            }),
            Command::Journeys(journeys::Command::Reopen {
                journey: "login".into(),
                comment: "c1".into(),
            }),
        ]
    }

    fn dispatch(parent: Option<&str>) -> Command {
        to_agents(agents::Command::Dispatch {
            project: "kinal-web".into(),
            task: "fix the login".into(),
            provider: None,
            model: None,
            effort: None,
            agent_profile: None,
            parent: parent.map(Into::into),
        })
    }

    fn owner_only() -> Vec<Command> {
        vec![
            Command::Settings(settings::Command::SetRules(settings::Rules::default())),
            Command::Settings(settings::Command::RevokeDevice { id: "a".into() }),
            Command::Connectors(connectors::Command::Disconnect {
                server: "slack".into(),
            }),
            Command::Providers(providers::Command::RefreshUsage),
            Command::Chat(chat::Command::Send {
                text: "hola".into(),
                reply_to: None,
                attachments: Vec::new(),
            }),
            Command::Chat(chat::Command::Stop),
            Command::Browser(browser::Command::TakeControl {
                agent: "nico".into(),
            }),
            Command::Browser(browser::Command::ReleaseControl {
                agent: "nico".into(),
            }),
            Command::Browser(browser::Command::Navigate {
                agent: "nico".into(),
                action: browser::Navigation::Reload,
            }),
            Command::Browser(browser::Command::Close {
                agent: "nico".into(),
            }),
            Command::Push(push::Command::Unregister { device: "a".into() }),
            Command::Journeys(journeys::Command::SendComments {
                journey: "login".into(),
            }),
            Command::Journeys(journeys::Command::DeleteComment {
                journey: "login".into(),
                comment: "c1".into(),
            }),
        ]
    }

    fn decisions() -> Vec<Command> {
        let agent = || AgentId::from("nico");
        vec![
            to_agents(agents::Command::ApproveGate {
                agent: agent(),
                gate: None,
            }),
            to_agents(agents::Command::RequestChanges {
                agent: agent(),
                gate: None,
                note: "again".into(),
            }),
            to_agents(agents::Command::RequestChangesAudio {
                agent: agent(),
                gate: None,
                mime: "audio/wav".into(),
                data_b64: String::new(),
            }),
            to_agents(agents::Command::SendGroupAudio {
                group: "bg-1".into(),
                mime: "audio/wav".into(),
                data_b64: String::new(),
            }),
            to_agents(agents::Command::Stop { agent: agent() }),
            to_agents(agents::Command::Dismiss { agent: agent() }),
            Command::Learning(learning::Command::Forget { id: "note".into() }),
            Command::Journeys(journeys::Command::Remove {
                journey: "login".into(),
            }),
        ]
    }

    fn reports(agent: &str) -> Vec<Command> {
        let agent = || AgentId::from(agent);
        vec![
            to_agents(agents::Command::Report {
                agent: agent(),
                progress: Some(50),
                output: None,
            }),
            to_agents(agents::Command::AttachPr { agent: agent() }),
            to_agents(agents::Command::OpenGate(Box::new(agents::GateRequest {
                agent: agent(),
                title: "Login".into(),
                summary: String::new(),
                facts: Vec::new(),
                paths: Vec::new(),
            }))),
            to_agents(agents::Command::AttachEvidence(Box::new(
                agents::EvidenceRequest {
                    agent: agent(),
                    title: "Login".into(),
                    summary: String::new(),
                    before: None,
                    after: agents::ShotFile {
                        file: "after.png".into(),
                        label: String::new(),
                        caption: String::new(),
                    },
                    notes: Vec::new(),
                },
            ))),
        ]
    }

    fn refusal(sender: &Sender, command: &Command) -> Option<&'static str> {
        super::refusal(sender, command, &WorkspaceState::default())
    }

    fn refused(sender: &Sender, commands: &[Command]) -> usize {
        let refused = commands.iter().filter(|c| refusal(sender, c).is_some());
        refused.count()
    }

    async fn status(caller: &Caller, path: &str) -> StatusCode {
        asked(caller, &Method::GET, path).await
    }

    async fn asked(caller: &Caller, method: &Method, path: &str) -> StatusCode {
        let open = || async { StatusCode::OK };
        let routes = Router::new()
            .route("/v1/ws", get(open))
            .route("/v1/update/bundle.json", get(open))
            .route("/v1/journeys", any(open))
            .route("/v1/journeys/{journey}", any(open))
            .route("/v1/journeys/{journey}/{file}", any(open))
            .route("/v1/agents/{agent}/evidence/{file}", get(open))
            .route("/v1/sessions", any(open))
            .route("/v1/sessions/stop-all", any(open))
            .route("/v1/sessions/{key}/stop", any(open))
            .route("/v1/push/status", any(open))
            .route("/v1/daemon/restart", any(open))
            .route("/v1/browser/{agent}/{*rest}", get(open))
            .layer(from_fn(limit_agents))
            .layer(Extension(caller.clone()));
        let request = Request::builder().method(method).uri(path);
        let request = request.body(Body::empty()).unwrap();
        routes.oneshot(request).await.unwrap().status()
    }

    #[tokio::test]
    async fn an_agent_only_opens_the_socket_and_its_own_browser_tools() {
        let own = [
            "/v1/ws",
            "/v1/browser/nico/mcp",
            "/v1/browser/nico/mcp?session=1",
            "/v1/browser/%6Eico/mcp",
        ];
        let others = [
            "/v1/browser/lara/mcp",
            "/v1/browser/nico/stream",
            "/v1/browser/lara/stream",
            "/v1/browser/nico/screenshot",
            "/v1/browser/nico/record",
            "/v1/browser/nico/mcp/stream",
            "/v1/browser/nico//mcp",
            "/v1/browser/nico%2Fmcp",
            "/v1/browser/lara%2F..%2Fnico/mcp",
            "/v1/browser/nico%2F..%2Flara/mcp",
            "/v1/update/bundle.json",
            "/v1/journeys/login",
            "/v1/agents/nico/evidence/a.png",
        ];
        let agent = |id: &str| Caller::Agent {
            id: id.into(),
            grant: 0,
        };
        let nico = agent("nico");
        for path in own {
            assert_eq!(status(&nico, path).await, StatusCode::OK, "{path}");
        }
        for path in others {
            assert_ne!(status(&nico, path).await, StatusCode::OK, "{path}");
        }
        for path in &others[..5] {
            assert_eq!(status(&nico, path).await, StatusCode::FORBIDDEN, "{path}");
        }
        let chief = agent(CHIEF);
        let of_nico = status(&chief, "/v1/browser/nico/mcp").await;
        assert_eq!(of_nico, StatusCode::OK);
        let of_chief = status(&chief, "/v1/browser/chief/mcp").await;
        assert_eq!(of_chief, StatusCode::OK);
        assert_eq!(
            asked(&chief, &Method::GET, "/v1/journeys/login").await,
            StatusCode::OK
        );
        assert_eq!(
            asked(&chief, &Method::DELETE, "/v1/journeys/login").await,
            StatusCode::OK
        );
        for person in [Caller::Owner, Caller::Device("iphone".into())] {
            for path in own.iter().chain(&others[..5]).chain(&others[10..]) {
                assert_eq!(status(&person, path).await, StatusCode::OK, "{path}");
            }
        }
    }

    #[test]
    fn the_owner_may_do_everything() {
        for commands in [shared(), owner_only(), decisions(), reports("nico")] {
            assert_eq!(refused(&Sender::Owner, &commands), 0);
        }
    }

    #[test]
    fn chief_has_full_harness_access_while_deployed_agents_stay_scoped() {
        assert_eq!(refused(&agent("nico"), &shared()), 0);
        assert_eq!(refused(&agent("nico"), &owner_only()), owner_only().len());
        assert_eq!(refused(&agent(CHIEF), &shared()), 0);
        // Chief can run Settings, Connectors, Providers, Browser, Journeys, Agents, Learning;
        // only Chat and Push remain owner-only.
        let chief_refused: Vec<_> = owner_only()
            .into_iter()
            .filter(|c| refusal(&agent(CHIEF), c).is_some())
            .collect();
        assert_eq!(chief_refused.len(), 3);
    }

    #[test]
    fn connectors_allow_owner_and_chief_and_reject_deployed_agents() {
        let commands = [
            Command::Connectors(connectors::Command::AddServer {
                name: Some("Remote MCP".into()),
                target: "https://mcp.example.com/mcp".into(),
                credentials: connectors::Credentials::default(),
            }),
            Command::Connectors(connectors::Command::AddServer {
                name: Some("Stdio MCP".into()),
                target: "postgres-mcp --access-mode=restricted".into(),
                credentials: connectors::Credentials::default(),
            }),
            Command::Connectors(connectors::Command::Connect {
                server: "slack".into(),
                credentials: connectors::Credentials::default(),
            }),
            Command::Connectors(connectors::Command::SetExposed {
                server: "slack".into(),
                exposed: false,
            }),
            Command::Connectors(connectors::Command::Disconnect {
                server: "slack".into(),
            }),
            Command::Connectors(connectors::Command::UpsertWatcher(Box::new(
                connectors::WatcherConfig {
                    id: "sentry-prod".into(),
                    name: "Sentry Prod".into(),
                    enabled: true,
                    source: connectors::WatcherSource::Sentry,
                    ..connectors::WatcherConfig::default()
                },
            ))),
            Command::Connectors(connectors::Command::SetWatcherEnabled {
                id: "sentry-prod".into(),
                enabled: false,
            }),
            Command::Connectors(connectors::Command::RemoveWatcher {
                id: "sentry-prod".into(),
            }),
        ];
        assert_eq!(refused(&Sender::Owner, &commands), 0);
        assert_eq!(refused(&agent(CHIEF), &commands), 0);
        assert_eq!(refused(&agent("nico"), &commands), commands.len());
    }

    #[test]
    fn a_deployed_agent_only_reports_its_own_work() {
        assert_eq!(refused(&agent(CHIEF), &decisions()), 0);
        assert_eq!(refused(&agent(CHIEF), &reports("nico")), 0);
        let nico = agent("nico");
        assert_eq!(refused(&nico, &decisions()), decisions().len());
        assert_eq!(refused(&nico, &reports("nico")), 0);
        assert_eq!(refused(&nico, &reports("lara")), reports("lara").len());
    }

    #[test]
    fn a_deployed_agent_cannot_dispatch_subagents() {
        let anyone = [
            None,
            Some("chief"),
            Some("lara"),
            Some("nico"),
            Some("Nico"),
        ]
        .map(dispatch);
        assert_eq!(refused(&agent("nico"), &anyone), anyone.len());
        assert_eq!(refused(&agent(CHIEF), &anyone), 0);
        assert_eq!(refused(&Sender::Owner, &anyone), 0);
    }

    #[test]
    fn only_the_group_chief_may_message_its_own_members() {
        let mut state = WorkspaceState::default();
        let mut group = agents::Group {
            id: "mango-harness".into(),
            name: "Mango Harness".into(),
            members: vec!["architect".into(), "builder".into(), "reviewer".into()],
            chief: Some("architect".into()),
            rules: String::new(),
            project: None,
            is_bot_group: false,
            notifications: true,
            pinned: false,
            created_at: 0,
            updated_at: 0,
            messages: Vec::new(),
        };
        state.agents.groups.push(group.clone());
        let mut deployed = agents::Agent {
            id: "architect-1".into(),
            name: "Architect".into(),
            folder: "mango-harness".into(),
            provider: "google".into(),
            model: None,
            effort: None,
            task: String::new(),
            status: agents::Status::Running,
            started_at: 0,
            finished_at: None,
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: agents::AgentAvatar {
                shape: "star".into(),
                color: "menta".into(),
            },
            inspector: None,
            profile_id: Some("architect".into()),
            group: Some("mango-harness".into()),
            activity: None,
            plan: Vec::new(),
            archived: false,
            recovered: false,
            messages: Vec::new(),
            bot: None,
        };
        state.agents.agents.push(deployed.clone());
        deployed.id = "builder-1".into();
        deployed.name = "Builder".into();
        deployed.profile_id = Some("builder".into());
        state.agents.agents.push(deployed.clone());
        deployed.id = "outsider-1".into();
        deployed.name = "Outsider".into();
        deployed.profile_id = None;
        deployed.group = None;
        state.agents.agents.push(deployed);

        let architect = Sender::Agent("architect".into());
        let builder = Sender::Agent("builder".into());
        let message = |target: &str| {
            Command::Agents(agents::Command::SendMessage {
                agent: target.into(),
                text: "fix it".into(),
                attachments: Vec::new(),
            })
        };
        assert_eq!(
            super::refusal(&architect, &message("builder-1"), &state),
            None
        );
        assert_eq!(
            super::refusal(&architect, &message("Architect"), &state),
            None
        );
        assert!(super::refusal(&architect, &message("outsider-1"), &state).is_some());
        assert!(super::refusal(&builder, &message("builder-1"), &state).is_some());
        assert!(super::refusal(&builder, &message("architect-1"), &state).is_some());
        let group_send = |group: &str| {
            Command::Agents(agents::Command::SendGroupMessage {
                group: group.into(),
                text: "hi".into(),
                attachments: Vec::new(),
            })
        };
        assert_eq!(
            super::refusal(&architect, &group_send("mango-harness"), &state),
            None
        );
        assert!(super::refusal(&builder, &group_send("mango-harness"), &state).is_some());
        assert!(super::refusal(&architect, &group_send("other"), &state).is_some());
        group.chief = None;
        state.agents.groups = vec![group];
        assert!(super::refusal(&architect, &group_send("mango-harness"), &state).is_some());
    }

    #[tokio::test]
    async fn an_agent_publishes_a_journey_and_reads_its_captures() {
        let nico = Caller::Agent {
            id: "nico".into(),
            grant: 0,
        };
        for (method, path, answer) in [
            (Method::PUT, "/v1/journeys/login", StatusCode::OK),
            (Method::GET, "/v1/journeys/login/a.png", StatusCode::OK),
            (Method::GET, "/v1/journeys/login", StatusCode::FORBIDDEN),
            (Method::DELETE, "/v1/journeys/login", StatusCode::FORBIDDEN),
            (
                Method::PUT,
                "/v1/journeys/login/a.png",
                StatusCode::FORBIDDEN,
            ),
            (Method::PUT, "/v1/journeys", StatusCode::FORBIDDEN),
            (Method::GET, "/v1/sessions", StatusCode::FORBIDDEN),
            (Method::GET, "/v1/push/status", StatusCode::FORBIDDEN),
            (
                Method::POST,
                "/v1/sessions/chief/stop",
                StatusCode::FORBIDDEN,
            ),
            (Method::POST, "/v1/sessions/stop-all", StatusCode::FORBIDDEN),
            (Method::POST, "/v1/daemon/restart", StatusCode::FORBIDDEN),
        ] {
            assert_eq!(asked(&nico, &method, path).await, answer, "{method} {path}");
        }
        let chief = Caller::Agent {
            id: CHIEF.into(),
            grant: 0,
        };
        assert_eq!(
            asked(&chief, &Method::GET, "/v1/sessions").await,
            StatusCode::OK
        );
        assert_eq!(
            asked(&chief, &Method::GET, "/v1/push/status").await,
            StatusCode::OK
        );
        for path in [
            "/v1/sessions/chief/stop",
            "/v1/sessions/stop-all",
            "/v1/daemon/restart",
        ] {
            assert_eq!(
                asked(&chief, &Method::POST, path).await,
                StatusCode::FORBIDDEN,
                "POST {path}"
            );
        }
    }

    #[test]
    fn bot_memory_and_admin_permissions_are_scoped_correctly() {
        let own_add = to_agents(agents::Command::UpsertBotMemory {
            bot: "bot-sol".into(),
            id: None,
            text: "Remember funnel".into(),
            source: None,
        });
        let own_rm = to_agents(agents::Command::RemoveBotMemory {
            bot: "bot-sol".into(),
            id: "bm-1".into(),
        });
        let admin_cmd = to_agents(agents::Command::SetBotPaused {
            id: "bot-sol".into(),
            paused: true,
        });

        assert!(refusal(&Sender::Owner, &own_add).is_none());
        assert!(refusal(&agent(CHIEF), &own_add).is_none());
        assert!(refusal(&agent(CHIEF), &admin_cmd).is_none());
        assert!(refusal(&agent("bot-sol"), &own_add).is_none());
        assert!(refusal(&agent("bot-sol"), &own_rm).is_none());
        assert!(refusal(&agent("bot-vera"), &own_add).is_some());
        assert!(refusal(&agent("bot-vera"), &own_rm).is_some());
        assert!(refusal(&agent("bot-sol"), &admin_cmd).is_some());
    }
}
