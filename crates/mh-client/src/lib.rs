mod config;
mod link;
mod outbox;
mod texts;
pub mod update;

use std::io::Read;
use std::sync::Arc;
use std::sync::mpsc;

use anyhow::{Context, ensure};
use mh_i18n::Lang;
use mh_protocol::{ClientMsg, Command, Event, UnixMs, WorkspaceState};
use tokio::sync::mpsc::UnboundedSender;

pub use config::{Config, ConfigError, Endpoint};
use outbox::{Outbox, Shelf, waits_forever};
use texts::Problem;

const OFFLINE_PAIRING_LINK: &str = "mangoharness://connect?url=http%3A%2F%2F100.64.0.7%3A4870&code=4f1d2c3b5a69788796a5b4c3d2e1f00f";

pub type Waker = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub command: Command,
    pub error: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Pairing {
    #[default]
    None,
    Requested,
    Ready {
        link: String,
        expires_at: UnixMs,
    },
    Failed(String),
}

pub(crate) enum Update {
    Online(bool),
    Snapshot(Box<WorkspaceState>),
    Event(Box<Event>),
    Settled {
        id: u64,
        failure: Option<Box<(Command, Problem)>>,
    },
    Pairing(Pairing),
    PairingFailed(Problem),
}

enum Backend {
    Offline {
        sent: Vec<Command>,
    },
    Online {
        endpoint: Endpoint,
        outgoing: UnboundedSender<ClientMsg>,
        updates: mpsc::Receiver<Update>,
        next_id: u64,
        shelf: Shelf,
    },
}

pub struct Client {
    state: WorkspaceState,
    confirmed: Option<Box<WorkspaceState>>,
    pending: Vec<(u64, Event)>,
    unanswered: Vec<(u64, Command)>,
    revision: u64,
    online: bool,
    failures: Vec<(Command, Problem)>,
    pairing: Pairing,
    backend: Backend,
}

impl Client {
    pub fn offline(state: WorkspaceState) -> Self {
        Self::new(state, Backend::Offline { sent: Vec::new() })
    }

    pub fn connect(config: Config, waker: Waker) -> Self {
        let endpoint = config.endpoint.clone();
        let (outgoing, inbox) = tokio::sync::mpsc::unbounded_channel();
        let (outlet, updates) = mpsc::channel();
        let outbox = open_outbox(&config);
        let mut client = Self::new(
            WorkspaceState::default(),
            Backend::Online {
                endpoint,
                outgoing,
                updates,
                next_id: outbox.next_id,
                shelf: outbox.shelf.clone(),
            },
        );
        for (id, saved) in &outbox.saved {
            client.expect(*id, &saved.command);
        }
        link::spawn(config, outbox, inbox, link::Outlet::new(outlet, waker));
        client
    }

    fn new(state: WorkspaceState, backend: Backend) -> Self {
        Self {
            state,
            confirmed: None,
            pending: Vec::new(),
            unanswered: Vec::new(),
            revision: 0,
            online: false,
            failures: Vec::new(),
            pairing: Pairing::None,
            backend,
        }
    }

    pub fn state(&self) -> &WorkspaceState {
        &self.state
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn online(&self) -> bool {
        self.online
    }

    pub fn endpoint(&self) -> Option<&Endpoint> {
        match &self.backend {
            Backend::Offline { .. } => None,
            Backend::Online { endpoint, .. } => Some(endpoint),
        }
    }

    pub fn sent(&self) -> &[Command] {
        match &self.backend {
            Backend::Offline { sent } => sent,
            Backend::Online { .. } => &[],
        }
    }

    pub fn fetcher(
        &self,
        path: &str,
    ) -> impl FnOnce(usize) -> anyhow::Result<Vec<u8>> + Send + 'static + use<> {
        let request = self
            .endpoint()
            .map(|endpoint| (endpoint.url(path), endpoint.token.clone()));
        move |max_bytes| {
            let (url, token) = request.context("no daemon to get the file from")?;
            let mut bytes = Vec::new();
            mh_update::http::get(&url, Some(&token))?
                .take(max_bytes as u64 + 1)
                .read_to_end(&mut bytes)?;
            ensure!(
                bytes.len() <= max_bytes,
                "the file is larger than {max_bytes} bytes"
            );
            Ok(bytes)
        }
    }

    pub fn send(&mut self, command: Command) {
        match &mut self.backend {
            Backend::Offline { sent } => {
                if let Some(event) = simulated_event(&command, &self.state) {
                    self.state.apply(&event);
                    self.revision += 1;
                }
                sent.push(command);
            }
            Backend::Online {
                outgoing,
                next_id,
                shelf,
                ..
            } => {
                let id = *next_id;
                *next_id += 1;
                shelf.keep(id, &command);
                transmit(
                    outgoing,
                    ClientMsg::Command {
                        id,
                        command: command.clone(),
                    },
                );
                self.revision += u64::from(self.expect(id, &command));
            }
        }
    }

    pub fn request_pairing(&mut self) {
        self.revision += 1;
        match &mut self.backend {
            Backend::Offline { .. } => {
                self.pairing = Pairing::Ready {
                    link: OFFLINE_PAIRING_LINK.into(),
                    expires_at: UnixMs::MAX,
                };
            }
            Backend::Online {
                outgoing, next_id, ..
            } => {
                let id = *next_id;
                *next_id += 1;
                self.pairing = Pairing::Requested;
                transmit(outgoing, ClientMsg::RequestPairing { id });
            }
        }
    }

    pub fn pairing(&self) -> &Pairing {
        &self.pairing
    }

    pub fn set_active(&mut self, active: bool) {
        if let Backend::Online { outgoing, .. } = &self.backend {
            transmit(outgoing, ClientMsg::SetActive { active });
        }
    }

    pub fn poll(&mut self) -> Vec<Event> {
        let updates: Vec<Update> = match &self.backend {
            Backend::Offline { .. } => return Vec::new(),
            Backend::Online { updates, .. } => updates.try_iter().collect(),
        };
        if updates.is_empty() {
            return Vec::new();
        }
        self.revision += 1;
        let mut events = Vec::new();
        for update in updates {
            match update {
                Update::Online(online) => self.online = online,
                Update::Snapshot(state) => *self.daemon_state() = *state,
                Update::Event(event) => {
                    self.daemon_state().apply(&event);
                    events.push(*event);
                }
                Update::Pairing(pairing) => self.pairing = pairing,
                Update::PairingFailed(problem) => {
                    self.pairing = Pairing::Failed(problem.text(self.lang()));
                }
                Update::Settled { id, failure } => {
                    self.failures.extend(failure.map(|failure| *failure));
                    self.settle(id);
                }
            }
        }
        self.rebuild();
        events
    }

    pub fn unanswered(&self) -> impl Iterator<Item = &Command> {
        self.unanswered.iter().map(|(_, command)| command)
    }

    pub fn queued(&self) -> impl Iterator<Item = &Command> {
        self.unanswered().filter(|command| waits_forever(command))
    }

    pub fn take_failures(&mut self) -> Vec<Failure> {
        let lang = self.lang();
        let failures = self.failures.drain(..);
        failures
            .map(|(command, problem)| Failure {
                command,
                error: problem.text(lang),
            })
            .collect()
    }

    fn lang(&self) -> Lang {
        Lang::from_code(&self.state.settings.general.language)
    }

    fn daemon_state(&mut self) -> &mut WorkspaceState {
        self.confirmed.as_deref_mut().unwrap_or(&mut self.state)
    }

    fn expect(&mut self, id: u64, command: &Command) -> bool {
        self.unanswered.push((id, command.clone()));
        if let Some(event) = expected_event(command) {
            self.confirmed
                .get_or_insert_with(|| Box::new(self.state.clone()));
            self.state.apply(&event);
            self.pending.push((id, event));
            return true;
        }
        waits_forever(command)
    }

    fn settle(&mut self, id: u64) {
        self.pending.retain(|(pending, _)| *pending != id);
        self.unanswered.retain(|(unanswered, _)| *unanswered != id);
    }

    fn rebuild(&mut self) {
        if self.pending.is_empty() {
            if let Some(confirmed) = self.confirmed.take() {
                self.state = *confirmed;
            }
        } else if let Some(confirmed) = &self.confirmed {
            self.state = (**confirmed).clone();
            for (_, event) in &self.pending {
                self.state.apply(event);
            }
        }
    }
}

fn open_outbox(config: &Config) -> Outbox {
    let Some(folder) = &config.outbox else {
        return Outbox::in_memory();
    };
    Outbox::open(folder).unwrap_or_else(|error| {
        tracing::error!(%error, "cannot open the outbox, messages only wait in memory");
        Outbox::in_memory()
    })
}

fn transmit(outgoing: &UnboundedSender<ClientMsg>, message: ClientMsg) {
    assert!(outgoing.send(message).is_ok(), "the sync thread stopped");
}

fn expected_event(command: &Command) -> Option<Event> {
    match command {
        Command::Settings(command) => Some(Event::Settings(command.event())),
        _ => None,
    }
}

fn simulated_event(command: &Command, state: &WorkspaceState) -> Option<Event> {
    match command {
        Command::Connectors(command) => command.event(&state.connectors).map(Event::Connectors),
        _ => expected_event(command),
    }
}

#[cfg(test)]
mod tests {
    use mh_protocol::{agents, chat, connectors, providers, settings};
    use tokio::sync::mpsc::UnboundedReceiver;

    use super::*;

    fn linked() -> (Client, mpsc::Sender<Update>, UnboundedReceiver<ClientMsg>) {
        let (updates, inbox) = mpsc::channel();
        let (outgoing, sent) = tokio::sync::mpsc::unbounded_channel();
        let backend = Backend::Online {
            endpoint: Endpoint {
                url: "http://mango:4870".into(),
                token: "token".into(),
            },
            outgoing,
            updates: inbox,
            next_id: 1,
            shelf: Outbox::in_memory().shelf,
        };
        let client = Client::new(WorkspaceState::default(), backend);
        (client, updates, sent)
    }

    #[test]
    fn a_command_is_unanswered_until_its_answer_and_only_chat_is_queued() {
        let (mut client, updates, _sent) = linked();
        let message = Command::Chat(chat::Command::Send {
            text: "hola".into(),
            reply_to: None,
        });
        let approval = Command::Agents(agents::Command::ApproveGate {
            agent: "nori".into(),
            gate: Some("gate-1".into()),
        });
        let refresh = Command::Providers(providers::Command::RefreshUsage);
        for command in [&message, &approval, &refresh] {
            client.send(command.clone());
        }
        let every = [&message, &approval, &refresh];
        assert!(client.unanswered().eq(every));
        assert!(client.queued().eq([&message]));

        let refusal = Box::new((approval, Problem::Offline));
        for (id, failure) in [(2, Some(refusal)), (3, None)] {
            updates.send(Update::Settled { id, failure }).unwrap();
        }
        client.poll();
        assert!(client.unanswered().eq([&message]));
        assert!(client.queued().eq([&message]));
        assert_eq!(client.take_failures().len(), 1);
    }

    #[test]
    fn a_problem_is_told_in_the_language_of_the_settings() {
        let (mut client, updates, _sent) = linked();
        let texts = [
            (
                Lang::En,
                "there was no connection to the daemon",
                "the connection dropped 5 times while sending it",
                "it is too large to send",
            ),
            (
                Lang::Es,
                "no hubo conexión con el daemon",
                "la conexión se cortó 5 veces al enviarlo",
                "es demasiado grande para enviarlo",
            ),
        ];
        for (lang, offline, dropped, too_large) in texts {
            let mut state = WorkspaceState::default();
            state.settings.general.language = lang.code().into();
            updates.send(Update::Snapshot(Box::new(state))).unwrap();
            updates
                .send(Update::PairingFailed(Problem::Offline))
                .unwrap();
            for problem in [Problem::Dropped { times: 5 }, Problem::TooLarge] {
                let command = Command::Providers(providers::Command::RefreshUsage);
                let failure = Some(Box::new((command, problem)));
                updates.send(Update::Settled { id: 1, failure }).unwrap();
            }
            client.poll();
            assert_eq!(*client.pairing(), Pairing::Failed(offline.into()));
            let told: Vec<String> = client
                .take_failures()
                .into_iter()
                .map(|failure| failure.error)
                .collect();
            assert_eq!(told, [dropped, too_large]);
        }
    }

    #[test]
    fn an_offline_client_plays_the_daemon_and_records_every_command() {
        let mut state = WorkspaceState::default();
        state.connectors.servers = serde_json::from_value(serde_json::json!([{
            "id": "slack", "name": "Slack", "endpoint": "mcp.slack.com/mcp",
            "transport": "remote", "connected": true, "exposed": true, "summary": "", "tools": []
        }]))
        .unwrap();
        let mut client = Client::offline(state);
        let general = settings::General {
            language: "es".into(),
            ..settings::General::default()
        };
        let commands = [
            Command::Settings(settings::Command::SetGeneral(general.clone())),
            Command::Connectors(connectors::Command::Disconnect {
                server: "slack".into(),
            }),
            Command::Providers(providers::Command::RefreshUsage),
        ];
        for command in &commands {
            client.send(command.clone());
        }
        assert_eq!(client.state().settings.general, general);
        assert!(!client.state().connectors.servers[0].connected);
        assert_eq!(client.sent(), commands);
        assert!(client.poll().is_empty());
        assert!(client.fetcher("/v1/journeys/a.png")(1).is_err());
    }
}
