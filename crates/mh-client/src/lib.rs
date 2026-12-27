mod config;
mod fs;
mod link;
pub mod local_daemon;
mod outbox;
mod texts;
pub mod update;

use std::io::Read;
use std::sync::Arc;
use std::sync::mpsc;

use anyhow::{Context, ensure};
use mh_protocol::{ClientMsg, Command, Event, UnixMs, WorkspaceState};
use tokio::sync::mpsc::UnboundedSender;

pub use config::{Config, ConfigError, Endpoint};
pub use fs::{
    FsMediaInfo, FsReadError, FsReadFile, fs_media_info_path, fs_media_path, fs_preview_path,
    percent_encode_query,
};
use outbox::{Outbox, Shelf, waits_forever};
pub use texts::Problem;
use update::Outdated;

const OFFLINE_PAIRING_LINK: &str = "mangoharness://connect?url=http%3A%2F%2F100.64.0.7%3A4870&code=4f1d2c3b5a69788796a5b4c3d2e1f00f";

pub type Waker = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub command: Command,
    pub problem: Problem,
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
    Failed(Problem),
}

pub(crate) enum Update {
    Online(bool),
    Snapshot(Box<WorkspaceState>),
    Event(Box<Event>),
    Settled {
        id: u64,
        failure: Option<Box<Failure>>,
    },
    Pairing(Pairing),
    Installing(bool),
    Outdated(Option<Outdated>),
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
    installing: bool,
    outdated: Option<Outdated>,
    failures: Vec<Failure>,
    pairing: Pairing,
    backend: Backend,
}

pub fn upload_attachment(
    endpoint: &Endpoint,
    name: &str,
    mime: &str,
    bytes: &[u8],
) -> anyhow::Result<mh_protocol::chat::Attachment> {
    let url = endpoint.url("/v1/chat/attachments");
    let encoded = percent_encode_header(name);
    let content_type = if mime.trim().is_empty() {
        "application/octet-stream"
    } else {
        mime
    };
    let body = mh_update::http::post_bytes(
        &url,
        Some(&endpoint.token),
        &[("Content-Type", content_type), ("X-Filename", &encoded)],
        bytes,
    )?;
    serde_json::from_slice(&body).context("unreadable attachment response")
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

    fn new(mut state: WorkspaceState, backend: Backend) -> Self {
        state.normalize();
        Self {
            state,
            confirmed: None,
            pending: Vec::new(),
            unanswered: Vec::new(),
            revision: 0,
            online: false,
            installing: false,
            outdated: None,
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

    pub fn installing(&self) -> bool {
        self.installing
    }

    pub fn outdated(&self) -> Option<&Outdated> {
        self.outdated.as_ref()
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

    pub fn file_reader(
        &self,
        path: &str,
    ) -> impl FnOnce() -> Result<FsReadFile, FsReadError> + Send + 'static + use<> {
        let endpoint = self.endpoint().cloned();
        let path = path.to_owned();
        move || fs::read_from(endpoint, path)
    }

    pub fn media_info_reader(
        &self,
        path: &str,
    ) -> impl FnOnce() -> Result<FsMediaInfo, FsReadError> + Send + 'static + use<> {
        let endpoint = self.endpoint().cloned();
        let path = path.to_owned();
        move || fs::media_info_from(endpoint, path)
    }

    pub fn media_request(&self, daemon_path: &str) -> Option<(String, String)> {
        self.endpoint().map(|endpoint| {
            (
                endpoint.url(daemon_path),
                format!("Bearer {}", endpoint.token),
            )
        })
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

    pub fn uploader(
        &self,
    ) -> impl FnOnce(String, String, Vec<u8>) -> anyhow::Result<mh_protocol::chat::Attachment>
    + Send
    + 'static
    + use<> {
        let endpoint = self.endpoint().cloned();
        move |name, mime, bytes| {
            let endpoint = endpoint.context("no daemon to upload the file to")?;
            upload_attachment(&endpoint, &name, &mime, &bytes)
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
                Update::Snapshot(mut state) => {
                    state.normalize();
                    *self.daemon_state() = *state;
                }
                Update::Event(event) => {
                    self.daemon_state().apply(&event);
                    events.push(*event);
                }
                Update::Pairing(pairing) => self.pairing = pairing,
                Update::Installing(installing) => self.installing = installing,
                Update::Outdated(outdated) => self.outdated = outdated,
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
        std::mem::take(&mut self.failures)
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

fn percent_encode_header(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for byte in name.bytes() {
        let safe = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if safe {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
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
            attachments: Vec::new(),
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

        let refusal = Box::new(Failure {
            command: approval,
            problem: Problem::Offline,
        });
        for (id, failure) in [(2, Some(refusal)), (3, None)] {
            updates.send(Update::Settled { id, failure }).unwrap();
        }
        client.poll();
        assert!(client.unanswered().eq([&message]));
        assert!(client.queued().eq([&message]));
        assert_eq!(client.take_failures().len(), 1);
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
