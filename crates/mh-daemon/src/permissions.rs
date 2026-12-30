use axum::Extension;
use axum::extract::Request;
use axum::middleware::Next;
use axum::response::Response;
use mh_core::Sender;
use mh_protocol::{Command, Event, ServerMsg, connectors};

use crate::auth::Caller;

pub async fn limit_agents(
    Extension(_caller): Extension<Caller>,
    request: Request,
    next: Next,
) -> Response {
    next.run(request).await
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

pub fn refusal(_sender: &Sender, _command: &Command) -> Option<&'static str> {
    None
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::Body;
    use axum::http::{Method, StatusCode};
    use axum::middleware::from_fn;
    use axum::routing::{any, get};
    use mh_protocol::{
        AgentId, agents, browser, chat, journeys, learning, providers, push, settings,
    };
    use tower::ServiceExt;

    use super::*;

    const CHIEF: &str = "chief";

    fn agent(id: &str) -> Sender {
        Sender::Agent(id.into())
    }

    fn to_agents(command: agents::Command) -> Command {
        Command::Agents(command)
    }

    fn all_commands() -> Vec<Command> {
        let target = || AgentId::from("nico");
        vec![
            Command::Settings(settings::Command::SetRules(settings::Rules::default())),
            Command::Settings(settings::Command::RevokeDevice { id: "a".into() }),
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
            Command::Push(push::Command::Unregister { device: "a".into() }),
            Command::Learning(learning::Command::Forget { id: "note".into() }),
            Command::Journeys(journeys::Command::Remove {
                journey: "login".into(),
            }),
            Command::Journeys(journeys::Command::SendComments {
                journey: "login".into(),
            }),
            Command::Journeys(journeys::Command::DeleteComment {
                journey: "login".into(),
                comment: "c1".into(),
            }),
            to_agents(agents::Command::Dispatch {
                project: "kinal-web".into(),
                task: "fix the login".into(),
                provider: None,
                model: None,
                effort: None,
                agent_profile: None,
                name: None,
                avatar: None,
                parent: Some("nico".into()),
            }),
            to_agents(agents::Command::ApproveGate {
                agent: target(),
                gate: None,
            }),
            to_agents(agents::Command::RequestChanges {
                agent: target(),
                gate: None,
                note: "again".into(),
            }),
            to_agents(agents::Command::Stop { agent: target() }),
            to_agents(agents::Command::Dismiss { agent: target() }),
            to_agents(agents::Command::SendMessage {
                agent: target(),
                text: "hi".into(),
                attachments: Vec::new(),
                reply_to: None,
            }),
            to_agents(agents::Command::SendGroupMessage {
                group: "nougat-contenido".into(),
                text: "@Teo hi".into(),
                attachments: Vec::new(),
                reply_to: None,
            }),
            to_agents(agents::Command::SendGroupAudio {
                group: "bg-1".into(),
                mime: "audio/wav".into(),
                data_b64: String::new(),
                reply_to: None,
            }),
            to_agents(agents::Command::SetBotPaused {
                id: "bot-sol".into(),
                paused: true,
            }),
            to_agents(agents::Command::UpsertBotMemory {
                bot: "bot-sol".into(),
                id: None,
                text: "Remember funnel".into(),
                source: None,
                category: None,
                from_agent: None,
            }),
            to_agents(agents::Command::UpsertBotWiki {
                bot: "bot-sol".into(),
                id: None,
                title: "Playbook".into(),
                content: "Verify metrics".into(),
                updated_by: None,
            }),
            to_agents(agents::Command::SetBotRules {
                id: "bot-sol".into(),
                rules: "Stay concise.".into(),
                override_local_setup: Some(true),
            }),
            to_agents(agents::Command::SetBotSelfLearning {
                id: "bot-sol".into(),
                enabled: true,
            }),
            to_agents(agents::Command::SendBotHandoff {
                from_bot: "bot-sol".into(),
                to_bot: "bot-vera".into(),
                text: "Audit copy".into(),
            }),
            Command::Providers(providers::Command::SyncRegistry),
            to_agents(agents::Command::Report {
                agent: target(),
                progress: Some(50),
                output: None,
            }),
        ]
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
    async fn authenticated_callers_are_not_blocked_by_http_permission_middleware() {
        let callers = [
            Caller::Owner,
            Caller::Device("iphone".into()),
            Caller::Agent {
                id: CHIEF.into(),
                grant: 0,
            },
            Caller::Agent {
                id: "nico".into(),
                grant: 0,
            },
            Caller::Agent {
                id: "bot-nora".into(),
                grant: 0,
            },
        ];
        let paths = [
            (Method::GET, "/v1/ws"),
            (Method::GET, "/v1/browser/nico/mcp"),
            (Method::GET, "/v1/browser/lara/mcp"),
            (Method::GET, "/v1/journeys/login"),
            (Method::PUT, "/v1/journeys/login"),
            (Method::DELETE, "/v1/journeys/login"),
            (Method::GET, "/v1/sessions"),
            (Method::POST, "/v1/sessions/chief/stop"),
            (Method::POST, "/v1/sessions/stop-all"),
            (Method::GET, "/v1/push/status"),
            (Method::POST, "/v1/daemon/restart"),
            (Method::GET, "/v1/agents/nico/evidence/a.png"),
        ];
        for caller in &callers {
            for (method, path) in &paths {
                assert_eq!(
                    asked(caller, method, path).await,
                    StatusCode::OK,
                    "{caller:?} {method} {path}"
                );
            }
        }
    }

    #[test]
    fn no_caller_is_refused_by_command_permissions() {
        let commands = all_commands();
        for sender in [
            Sender::Owner,
            agent(CHIEF),
            agent("nico"),
            agent("bot-nora"),
        ] {
            for command in &commands {
                assert_eq!(
                    super::refusal(&sender, command),
                    None,
                    "{sender:?} {command:?}"
                );
            }
        }
    }
}
