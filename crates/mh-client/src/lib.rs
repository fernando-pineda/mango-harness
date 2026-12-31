mod config;
mod fs;
mod link;
pub mod local_daemon;
pub mod media_stream;
mod outbox;
mod texts;
pub mod update;

use std::io::Read;
use std::sync::Arc;
use std::sync::mpsc;

use anyhow::{Context, ensure};
use mh_protocol::history::{AgentActivityResponse, AgentDiffResponse, HistoryPage};
use mh_protocol::{
    AgentId, ClientMsg, Command, Event, UnixMs, WorkspaceState, agents, chat, settings,
};
use tokio::sync::mpsc::UnboundedSender;

pub use config::{Config, ConfigError, Endpoint};
pub use fs::{
    FsMediaInfo, FsReadError, FsReadFile, fs_media_info_path, fs_media_path, fs_media_stream_path,
    fs_preview_path, percent_encode_query,
};
pub use media_stream::{
    DEFAULT_BLOCK_SIZE, DEFAULT_MAX_CACHED_BLOCKS, HttpMediaStream, MediaStreamError,
    MediaStreamOptions, StreamCancel,
};
use outbox::{Outbox, Shelf, waits_forever};
pub use texts::Problem;
use update::Outdated;

const OFFLINE_PAIRING_LINK: &str = "mangoharness://connect?url=http%3A%2F%2F100.64.0.7%3A4870&code=4f1d2c3b5a69788796a5b4c3d2e1f00f";
pub const AUTHORIZATION_HEADER: &str = "Authorization";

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

enum PendingChange {
    Event(Event),
    BotProvider {
        id: mh_protocol::AgentId,
        provider: String,
        model: Option<String>,
        effort: Option<String>,
    },
    AgentEffort {
        agent: mh_protocol::AgentId,
        effort: String,
    },
}

impl PendingChange {
    fn apply(&self, state: &mut WorkspaceState) {
        match self {
            Self::Event(event) => state.apply(event),
            Self::BotProvider {
                id,
                provider,
                model,
                effort,
            } => {
                let canonical = mh_protocol::providers::canonical_id(provider).to_owned();
                let next_model = model
                    .as_deref()
                    .map(str::trim)
                    .filter(|m| !m.is_empty())
                    .map(str::to_owned);
                let provider_cfg = state
                    .settings
                    .providers
                    .iter()
                    .find(|p| mh_protocol::providers::canonical_id(&p.id) == canonical);
                let default_effort = provider_cfg
                    .map(|p| p.default_effort.trim().to_owned())
                    .filter(|e| !e.is_empty());
                let effective_model = next_model
                    .as_deref()
                    .or_else(|| provider_cfg.map(|p| p.default_model.trim()))
                    .unwrap_or("");
                let provider_info = state
                    .providers
                    .providers
                    .iter()
                    .find(|p| mh_protocol::providers::canonical_id(&p.id) == canonical);
                if let Some(bot) = state.agents.agents.iter_mut().find(|a| a.id == *id) {
                    let provider_changed =
                        canonical != mh_protocol::providers::canonical_id(&bot.provider);
                    let raw_effort = effort
                        .as_deref()
                        .map(str::trim)
                        .filter(|e| !e.is_empty())
                        .map(str::to_owned)
                        .or(if provider_changed {
                            default_effort
                        } else {
                            None
                        });
                    let next_effort = raw_effort.and_then(|e| {
                        mh_protocol::providers::reconcile_effort_for(
                            provider_info,
                            effective_model,
                            &e,
                        )
                    });
                    bot.provider = canonical;
                    bot.model = next_model;
                    bot.effort = next_effort;
                }
            }
            Self::AgentEffort { agent, effort } => {
                let next_effort = effort.trim();
                let resolved = state
                    .agents
                    .agents
                    .iter()
                    .find(|a| a.id == *agent)
                    .and_then(|item| {
                        if next_effort.is_empty() {
                            return None;
                        }
                        let canonical = mh_protocol::providers::canonical_id(&item.provider);
                        let provider_info = state
                            .providers
                            .providers
                            .iter()
                            .find(|p| mh_protocol::providers::canonical_id(&p.id) == canonical);
                        let effective_model = item
                            .model
                            .as_deref()
                            .map(str::trim)
                            .filter(|m| !m.is_empty())
                            .or_else(|| {
                                state
                                    .settings
                                    .providers
                                    .iter()
                                    .find(|p| {
                                        mh_protocol::providers::canonical_id(&p.id) == canonical
                                    })
                                    .map(|p| p.default_model.trim())
                            })
                            .unwrap_or("");
                        mh_protocol::providers::reconcile_effort_for(
                            provider_info,
                            effective_model,
                            next_effort,
                        )
                    });
                if let Some(item) = state.agents.agents.iter_mut().find(|a| a.id == *agent) {
                    item.effort = resolved;
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DomainRevs {
    pub roster: u64,
    pub agents: u64,
    pub schedules: u64,
    pub chat: u64,
    pub settings: u64,
    pub connectors: u64,
    pub providers: u64,
    pub learning: u64,
    pub browser: u64,
    pub journeys: u64,
}

impl DomainRevs {
    fn bump_all(&mut self) {
        self.roster += 1;
        self.agents += 1;
        self.schedules += 1;
        self.chat += 1;
        self.settings += 1;
        self.connectors += 1;
        self.providers += 1;
        self.learning += 1;
        self.browser += 1;
        self.journeys += 1;
    }

    fn bump_for_event(&mut self, event: &Event) {
        match event {
            Event::Chat(_) => self.chat += 1,
            Event::Agents(e) => {
                self.agents += 1;
                match e {
                    agents::Event::ScheduledTaskUpserted(_)
                    | agents::Event::ScheduledTaskRemoved { .. } => {
                        self.schedules += 1;
                    }
                    agents::Event::AgentTextAppended { .. }
                    | agents::Event::AgentMessageUpserted { .. }
                    | agents::Event::GroupMessageUpserted { .. }
                    | agents::Event::GroupTextAppended { .. }
                    | agents::Event::AgentActivity { .. }
                    | agents::Event::AgentActivityUpdated { .. } => {}
                    _ => {
                        self.roster += 1;
                    }
                }
            }
            Event::Providers(_) => self.providers += 1,
            Event::Learning(_) => self.learning += 1,
            Event::Connectors(_) => self.connectors += 1,
            Event::Browser(_) => self.browser += 1,
            Event::Settings(_) => {
                self.settings += 1;
                self.roster += 1;
            }
            Event::Journeys(_) => self.journeys += 1,
        }
    }

    fn bump_for_pending(&mut self, change: &PendingChange) {
        match change {
            PendingChange::Event(event) => self.bump_for_event(event),
            PendingChange::BotProvider { .. } | PendingChange::AgentEffort { .. } => {
                self.agents += 1;
                self.roster += 1;
            }
        }
    }
}

#[derive(Clone, Debug)]
struct ConfirmedAgentFields {
    provider: String,
    model: Option<String>,
    effort: Option<String>,
}

impl ConfirmedAgentFields {
    fn capture(agent: &agents::Agent) -> Self {
        Self {
            provider: agent.provider.clone(),
            model: agent.model.clone(),
            effort: agent.effort.clone(),
        }
    }

    fn restore(&self, agent: &mut agents::Agent) {
        agent.provider = self.provider.clone();
        agent.model = self.model.clone();
        agent.effort = self.effort.clone();
    }
}

#[derive(Default)]
struct ConfirmedOverlay {
    settings: Option<settings::State>,
    agents: std::collections::HashMap<AgentId, ConfirmedAgentFields>,
}

impl ConfirmedOverlay {
    fn is_empty(&self) -> bool {
        self.settings.is_none() && self.agents.is_empty()
    }

    fn capture_for(&mut self, state: &WorkspaceState, change: &PendingChange) {
        match change {
            PendingChange::Event(Event::Settings(_)) => {
                self.settings.get_or_insert_with(|| state.settings.clone());
            }
            PendingChange::BotProvider { id, .. } => {
                if !self.agents.contains_key(id)
                    && let Some(a) = state.agents.agents.iter().find(|a| a.id == *id)
                {
                    self.agents
                        .insert(id.clone(), ConfirmedAgentFields::capture(a));
                }
            }
            PendingChange::AgentEffort { agent, .. } => {
                if !self.agents.contains_key(agent)
                    && let Some(a) = state.agents.agents.iter().find(|a| a.id == *agent)
                {
                    self.agents
                        .insert(agent.clone(), ConfirmedAgentFields::capture(a));
                }
            }
            PendingChange::Event(_) => {}
        }
    }

    fn apply_daemon_event(&mut self, state: &mut WorkspaceState, event: &Event) -> bool {
        if self.is_empty() {
            state.apply(event);
            return false;
        }
        match event {
            Event::Settings(se) => {
                if let Some(confirmed) = &mut self.settings {
                    confirmed.apply(se);
                } else {
                    state.settings.apply(se);
                }
                self.settings.is_some()
            }
            Event::Agents(agents::Event::AgentUpserted(agent)) => {
                let touched = self.agents.contains_key(&agent.id);
                state.apply(event);
                if touched
                    && let Some(updated) = state.agents.agents.iter().find(|a| a.id == agent.id)
                {
                    self.agents
                        .insert(agent.id.clone(), ConfirmedAgentFields::capture(updated));
                }
                touched
            }
            Event::Agents(agents::Event::AgentRemoved { id }) => {
                self.agents.remove(id);
                state.apply(event);
                false
            }
            _ => {
                state.apply(event);
                false
            }
        }
    }

    fn restore_into(&mut self, state: &mut WorkspaceState) {
        if let Some(settings) = self.settings.take() {
            state.settings = settings;
        }
        for (id, saved) in self.agents.drain() {
            if let Some(agent) = state.agents.agents.iter_mut().find(|a| a.id == id) {
                saved.restore(agent);
            }
        }
    }

    fn reapply_pending(&self, state: &mut WorkspaceState, pending: &[(u64, PendingChange)]) {
        if let Some(settings) = &self.settings {
            state.settings = settings.clone();
        }
        for (id, saved) in &self.agents {
            if let Some(agent) = state.agents.agents.iter_mut().find(|a| a.id == *id) {
                saved.restore(agent);
            }
        }
        for (_, change) in pending {
            change.apply(state);
        }
    }
}

pub struct Client {
    state: WorkspaceState,
    overlay: ConfirmedOverlay,
    pending: Vec<(u64, PendingChange)>,
    unanswered: Vec<(u64, Command)>,
    revision: u64,
    snapshot_rev: u64,
    revs: DomainRevs,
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

fn history_query(before: Option<&str>, limit: Option<usize>) -> String {
    let mut parts = Vec::new();
    if let Some(before) = before.filter(|s| !s.is_empty()) {
        parts.push(format!("before={}", percent_encode_query(before)));
    }
    if let Some(limit) = limit {
        parts.push(format!("limit={limit}"));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("?{}", parts.join("&"))
    }
}

fn get_json<T: serde::de::DeserializeOwned>(endpoint: &Endpoint, path: &str) -> anyhow::Result<T> {
    let url = endpoint.url(path);
    let mut bytes = Vec::new();
    mh_update::http::get(&url, Some(&endpoint.token))?.read_to_end(&mut bytes)?;
    serde_json::from_slice(&bytes).context("unreadable daemon response")
}

pub fn fetch_chat_history(
    endpoint: &Endpoint,
    before: Option<&str>,
    limit: Option<usize>,
) -> anyhow::Result<HistoryPage<chat::Message>> {
    let path = format!("/v1/history/chat{}", history_query(before, limit));
    get_json(endpoint, &path)
}

pub fn fetch_agent_history(
    endpoint: &Endpoint,
    agent_id: &str,
    before: Option<&str>,
    limit: Option<usize>,
) -> anyhow::Result<HistoryPage<agents::AgentMessage>> {
    let id = percent_encode_query(agent_id);
    let path = format!("/v1/history/agents/{id}{}", history_query(before, limit));
    get_json(endpoint, &path)
}

pub fn fetch_group_history(
    endpoint: &Endpoint,
    group_id: &str,
    before: Option<&str>,
    limit: Option<usize>,
) -> anyhow::Result<HistoryPage<agents::GroupMessage>> {
    let id = percent_encode_query(group_id);
    let path = format!("/v1/history/groups/{id}{}", history_query(before, limit));
    get_json(endpoint, &path)
}

pub fn fetch_agent_diff(endpoint: &Endpoint, agent_id: &str) -> anyhow::Result<AgentDiffResponse> {
    let id = percent_encode_query(agent_id);
    get_json(endpoint, &format!("/v1/agents/{id}/diff"))
}

pub fn fetch_agent_activity(
    endpoint: &Endpoint,
    agent_id: &str,
) -> anyhow::Result<AgentActivityResponse> {
    let id = percent_encode_query(agent_id);
    get_json(endpoint, &format!("/v1/agents/{id}/activity"))
}

const MAX_REMOTE_IMAGE_BYTES: usize = 32 * 1024 * 1024;
const MAX_REMOTE_REDIRECTS: usize = 5;
const REMOTE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

fn is_forbidden_ip(ip: std::net::IpAddr, allow_loopback: bool) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => is_forbidden_v4(v4, allow_loopback),
        std::net::IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_forbidden_v4(mapped, allow_loopback);
            }
            if v6.is_loopback() {
                return !allow_loopback;
            }
            let seg0 = v6.segments()[0];
            let is_unique_local = (seg0 & 0xfe00) == 0xfc00;
            let is_link_local = (seg0 & 0xffc0) == 0xfe80;
            v6.is_unspecified() || v6.is_multicast() || is_unique_local || is_link_local
        }
    }
}

fn is_forbidden_v4(v4: std::net::Ipv4Addr, allow_loopback: bool) -> bool {
    if v4.is_loopback() {
        return !allow_loopback;
    }
    let oct = v4.octets();
    let is_cgnat = oct[0] == 100 && (oct[1] & 0xc0) == 64;
    let is_this_network = oct[0] == 0;
    v4.is_private()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_multicast()
        || v4.is_unspecified()
        || v4.is_documentation()
        || is_cgnat
        || is_this_network
}

fn validate_remote_uri(
    raw: &str,
    allow_loopback: bool,
    forbid_http: bool,
) -> anyhow::Result<(String, bool)> {
    use std::net::ToSocketAddrs;

    let trimmed = raw.trim();
    ensure!(
        !trimmed.is_empty() && !trimmed.chars().any(|c| c.is_whitespace() || c.is_control()),
        "invalid remote image URL"
    );
    let uri: ureq::http::Uri = trimmed.parse().context("invalid remote image URL")?;
    let scheme = uri
        .scheme_str()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    ensure!(
        scheme == "https" || scheme == "http",
        "unsupported remote image scheme"
    );
    if forbid_http {
        ensure!(scheme == "https", "https to http redirect is not allowed");
    }
    let authority = uri.authority().context("remote image URL missing host")?;
    ensure!(
        !authority.as_str().contains('@'),
        "remote image URL must not contain credentials"
    );
    let host = authority
        .host()
        .trim_start_matches('[')
        .trim_end_matches(']');
    ensure!(!host.is_empty(), "remote image URL missing host");
    let host_lower = host.to_ascii_lowercase();
    if !allow_loopback {
        ensure!(
            host_lower != "localhost"
                && !host_lower.ends_with(".localhost")
                && !host_lower.ends_with(".local")
                && !host_lower.ends_with(".ts.net")
                && !host_lower.ends_with(".internal"),
            "remote image host is not allowed"
        );
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        ensure!(
            !is_forbidden_ip(ip, allow_loopback),
            "remote image address is not allowed"
        );
    } else {
        let port = uri
            .port_u16()
            .unwrap_or(if scheme == "https" { 443 } else { 80 });
        let addrs: Vec<_> = (host, port)
            .to_socket_addrs()
            .context("could not resolve remote image host")?
            .collect();
        ensure!(!addrs.is_empty(), "could not resolve remote image host");
        for addr in addrs {
            ensure!(
                !is_forbidden_ip(addr.ip(), allow_loopback),
                "remote image address is not allowed"
            );
        }
    }
    Ok((trimmed.to_owned(), scheme == "https"))
}

fn resolve_redirect_url(current: &str, location: &str) -> anyhow::Result<String> {
    let loc = location.trim();
    ensure!(!loc.is_empty(), "empty redirect location");
    if loc.contains("://") {
        return Ok(loc.to_owned());
    }
    let base: ureq::http::Uri = current.parse().context("invalid base URL")?;
    let scheme = base.scheme_str().context("missing scheme")?;
    let authority = base.authority().context("missing authority")?;
    if loc.starts_with("//") {
        return Ok(format!("{scheme}:{loc}"));
    }
    if loc.starts_with('/') {
        return Ok(format!("{scheme}://{authority}{loc}"));
    }
    let base_path = base.path();
    let dir = base_path.rfind('/').map_or("/", |i| &base_path[..=i]);
    Ok(format!("{scheme}://{authority}{dir}{loc}"))
}

fn is_allowed_remote_content_type(content_type: Option<&str>) -> bool {
    let Some(raw) = content_type else {
        return true;
    };
    let essence = raw
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    essence.is_empty() || essence.starts_with("image/") || essence == "application/octet-stream"
}

fn fetch_remote_url_inner(
    url: &str,
    max_bytes: usize,
    allow_loopback: bool,
) -> anyhow::Result<Vec<u8>> {
    let limit = max_bytes.min(MAX_REMOTE_IMAGE_BYTES);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(REMOTE_TIMEOUT))
        .timeout_recv_response(Some(REMOTE_TIMEOUT))
        .timeout_per_read(Some(REMOTE_TIMEOUT))
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into();

    let mut current = url.to_owned();
    let mut started_https = false;
    for hop in 0..=MAX_REMOTE_REDIRECTS {
        let (validated, is_https) = validate_remote_uri(&current, allow_loopback, started_https)?;
        if hop == 0 {
            started_https = is_https;
        }
        let response = agent.get(&validated).call()?;
        let status = response.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            ensure!(hop < MAX_REMOTE_REDIRECTS, "too many redirects");
            let location = response
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .context("redirect missing location header")?;
            current = resolve_redirect_url(&validated, location)?;
            continue;
        }
        ensure!(
            (200..300).contains(&status),
            "remote image returned HTTP {status}"
        );
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok());
        ensure!(
            is_allowed_remote_content_type(content_type),
            "remote URL did not return an image"
        );
        if let Some(len) = response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<usize>().ok())
        {
            ensure!(
                len <= limit,
                "the remote image is larger than {limit} bytes"
            );
        }
        let mut bytes = Vec::new();
        response
            .into_body()
            .into_reader()
            .take(limit as u64 + 1)
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() <= limit,
            "the remote image is larger than {limit} bytes"
        );
        return Ok(bytes);
    }
    anyhow::bail!("too many redirects")
}

pub fn fetch_remote_url(url: &str, max_bytes: usize) -> anyhow::Result<Vec<u8>> {
    fetch_remote_url_inner(url, max_bytes, false)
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
            overlay: ConfirmedOverlay::default(),
            pending: Vec::new(),
            unanswered: Vec::new(),
            revision: 0,
            snapshot_rev: 0,
            revs: DomainRevs::default(),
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

    pub fn snapshot_revision(&self) -> u64 {
        self.snapshot_rev
    }

    pub fn revs(&self) -> DomainRevs {
        self.revs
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

    pub fn chat_history_reader(
        &self,
        before: Option<&str>,
        limit: Option<usize>,
    ) -> impl FnOnce() -> anyhow::Result<HistoryPage<chat::Message>> + Send + 'static + use<> {
        let endpoint = self.endpoint().cloned();
        let before = before.map(str::to_owned);
        move || {
            let endpoint = endpoint.context("no daemon to load chat history from")?;
            fetch_chat_history(&endpoint, before.as_deref(), limit)
        }
    }

    pub fn agent_history_reader(
        &self,
        agent_id: &str,
        before: Option<&str>,
        limit: Option<usize>,
    ) -> impl FnOnce() -> anyhow::Result<HistoryPage<agents::AgentMessage>> + Send + 'static + use<>
    {
        let endpoint = self.endpoint().cloned();
        let agent_id = agent_id.to_owned();
        let before = before.map(str::to_owned);
        move || {
            let endpoint = endpoint.context("no daemon to load agent history from")?;
            fetch_agent_history(&endpoint, &agent_id, before.as_deref(), limit)
        }
    }

    pub fn group_history_reader(
        &self,
        group_id: &str,
        before: Option<&str>,
        limit: Option<usize>,
    ) -> impl FnOnce() -> anyhow::Result<HistoryPage<agents::GroupMessage>> + Send + 'static + use<>
    {
        let endpoint = self.endpoint().cloned();
        let group_id = group_id.to_owned();
        let before = before.map(str::to_owned);
        move || {
            let endpoint = endpoint.context("no daemon to load group history from")?;
            fetch_group_history(&endpoint, &group_id, before.as_deref(), limit)
        }
    }

    pub fn agent_activity_reader(
        &self,
        agent_id: &str,
    ) -> impl FnOnce() -> anyhow::Result<AgentActivityResponse> + Send + 'static {
        let endpoint = self.endpoint().cloned();
        let agent_id = agent_id.to_owned();
        move || {
            let endpoint = endpoint.context("no daemon to load agent activity from")?;
            fetch_agent_activity(&endpoint, &agent_id)
        }
    }

    pub fn prepend_chat_history(&mut self, page: HistoryPage<chat::Message>) {
        self.state
            .chat
            .prepend_history(page.messages, page.has_more, page.total);
        self.revs.chat += 1;
        self.revision += 1;
    }

    pub fn prepend_agent_history(
        &mut self,
        agent_id: &str,
        page: HistoryPage<agents::AgentMessage>,
    ) {
        if let Some(agent) = self
            .state
            .agents
            .agents
            .iter_mut()
            .find(|a| a.id == agent_id)
        {
            agent.prepend_history(page.messages, page.has_more, page.total);
            self.revs.agents += 1;
            self.revision += 1;
        }
    }

    pub fn prepend_group_history(
        &mut self,
        group_id: &str,
        page: HistoryPage<agents::GroupMessage>,
    ) {
        if let Some(group) = self
            .state
            .agents
            .groups
            .iter_mut()
            .find(|g| g.id == group_id)
        {
            group.prepend_history(page.messages, page.has_more, page.total);
            self.revs.agents += 1;
            self.revision += 1;
        }
    }

    pub fn send(&mut self, command: Command) {
        match &mut self.backend {
            Backend::Offline { sent } => {
                if let Some(change) = simulated_change(&command, &self.state) {
                    self.revs.bump_for_pending(&change);
                    change.apply(&mut self.state);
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

    pub fn set_offline_pairing(&mut self, pairing: Pairing) {
        if matches!(self.backend, Backend::Offline { .. }) {
            self.pairing = pairing;
            self.revision += 1;
        }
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
        let mut changed = false;
        let mut needs_overlay_rebuild = false;
        let mut events = Vec::new();
        for update in updates {
            match update {
                Update::Online(online) => {
                    if self.online != online {
                        self.online = online;
                        changed = true;
                    }
                }
                Update::Snapshot(mut state) => {
                    state.normalize();
                    self.state = *state;
                    self.overlay = ConfirmedOverlay::default();
                    for (_, change) in &self.pending {
                        self.overlay.capture_for(&self.state, change);
                    }
                    needs_overlay_rebuild = !self.pending.is_empty();
                    self.snapshot_rev = self.snapshot_rev.wrapping_add(1);
                    self.revs.bump_all();
                    changed = true;
                }
                Update::Event(event) => {
                    if self.overlay.apply_daemon_event(&mut self.state, &event) {
                        needs_overlay_rebuild = true;
                    }
                    self.revs.bump_for_event(&event);
                    events.push(*event);
                    changed = true;
                }
                Update::Pairing(pairing) => {
                    if self.pairing != pairing {
                        self.pairing = pairing;
                        changed = true;
                    }
                }
                Update::Installing(installing) => {
                    if self.installing != installing {
                        self.installing = installing;
                        changed = true;
                    }
                }
                Update::Outdated(outdated) => {
                    if self.outdated != outdated {
                        self.outdated = outdated;
                        changed = true;
                    }
                }
                Update::Settled { id, failure } => {
                    if failure.is_some() {
                        changed = true;
                    }
                    self.failures.extend(failure.map(|failure| *failure));
                    if self.settle(id) {
                        needs_overlay_rebuild = true;
                        changed = true;
                    }
                }
            }
        }
        if needs_overlay_rebuild {
            self.rebuild();
            self.revs.settings += 1;
            self.revs.agents += 1;
            self.revs.roster += 1;
        }
        if changed {
            self.revision += 1;
        }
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

    fn expect(&mut self, id: u64, command: &Command) -> bool {
        self.unanswered.push((id, command.clone()));
        if let Some(change) = expected_change(command) {
            self.overlay.capture_for(&self.state, &change);
            self.revs.bump_for_pending(&change);
            change.apply(&mut self.state);
            self.pending.push((id, change));
            return true;
        }
        waits_forever(command)
    }

    fn settle(&mut self, id: u64) -> bool {
        let had_pending = self.pending.iter().any(|(pending, _)| *pending == id);
        let was_queued = self
            .unanswered
            .iter()
            .any(|(unanswered, command)| *unanswered == id && waits_forever(command));
        self.pending.retain(|(pending, _)| *pending != id);
        self.unanswered.retain(|(unanswered, _)| *unanswered != id);
        had_pending || was_queued
    }

    fn rebuild(&mut self) {
        if self.pending.is_empty() {
            self.overlay.restore_into(&mut self.state);
        } else {
            self.overlay.reapply_pending(&mut self.state, &self.pending);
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

fn expected_change(command: &Command) -> Option<PendingChange> {
    match command {
        Command::Settings(command) => Some(PendingChange::Event(Event::Settings(command.event()))),
        Command::Agents(agents::Command::SetBotProvider {
            id,
            provider,
            model,
            effort,
        }) => Some(PendingChange::BotProvider {
            id: id.clone(),
            provider: provider.clone(),
            model: model.clone(),
            effort: effort.clone(),
        }),
        Command::Agents(agents::Command::SetEffort { agent, effort }) => {
            Some(PendingChange::AgentEffort {
                agent: agent.clone(),
                effort: effort.clone(),
            })
        }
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

fn simulated_change(command: &Command, state: &WorkspaceState) -> Option<PendingChange> {
    match command {
        Command::Connectors(command) => command
            .event(&state.connectors)
            .map(|e| PendingChange::Event(Event::Connectors(e))),
        _ => expected_change(command),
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

    #[test]
    fn fetch_remote_url_blocks_private_hosts_and_sends_no_auth_header() {
        use std::io::Write;
        use std::net::TcpListener;

        for blocked in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://example.com/a b.png",
            "https://user:pass@example.com/a.png",
            "http://127.0.0.1:4870/v1/fs/media",
            "http://localhost:4870/a.png",
            "http://169.254.169.254/latest/meta-data/",
            "http://100.64.0.1/internal.png",
            "http://10.0.0.1/private.png",
            "http://192.168.1.1/router.png",
            "http://box.tail123.ts.net/shot.png",
            "http://[::1]:4870/a.png",
            "http://[::ffff:127.0.0.1]/a.png",
        ] {
            assert!(
                fetch_remote_url(blocked, 1024).is_err(),
                "expected blocked URL: {blocked}"
            );
        }

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(
                !req.to_ascii_lowercase().contains("authorization:"),
                "remote fetch must never send Authorization header: {req}"
            );
            let body = b"\x89PNG\r\n\x1a\nhello";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(resp.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
        });

        let got = fetch_remote_url_inner(&format!("http://{addr}/shot.png"), 64, true).unwrap();
        assert_eq!(got, b"\x89PNG\r\n\x1a\nhello");
        handle.join().unwrap();

        let html_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let html_addr = html_listener.local_addr().unwrap();
        let html_handle = std::thread::spawn(move || {
            let (mut stream, _) = html_listener.accept().unwrap();
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let body = b"<html>nope</html>";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.write_all(body);
        });
        assert!(fetch_remote_url_inner(&format!("http://{html_addr}/page"), 1024, true).is_err());
        html_handle.join().unwrap();

        let small_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let small_addr = small_listener.local_addr().unwrap();
        let small_handle = std::thread::spawn(move || {
            let (mut stream, _) = small_listener.accept().unwrap();
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let body = vec![b'x'; 32];
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.write_all(&body);
        });
        assert!(fetch_remote_url_inner(&format!("http://{small_addr}/big.png"), 8, true).is_err());
        small_handle.join().unwrap();
    }

    #[test]
    fn set_bot_provider_and_effort_apply_optimistically_without_clobbering_messages() {
        let (mut client, updates, _sent) = linked();
        let mut initial = WorkspaceState::default();
        let bot: agents::Agent = serde_json::from_value(serde_json::json!({
            "id": "bot-sol",
            "name": "Sol",
            "folder": "mango",
            "task": "",
            "provider": "anthropic",
            "model": "claude-sonnet-4.6",
            "effort": "high",
            "status": "running",
            "started_at": 1,
            "finished_at": null,
            "progress": null,
            "output": "",
            "parent": null,
            "avatar": {
                "shape": "slender",
                "color": "#5b8def"
            },
            "inspector": null,
            "bot": {
                "role": "Research",
                "soul": "",
                "instructions": ""
            }
        }))
        .unwrap();
        initial.agents.agents.push(bot.clone());
        updates.send(Update::Snapshot(Box::new(initial))).unwrap();
        client.poll();

        let rev_before = client.revision();
        client.send(Command::Agents(agents::Command::SetBotProvider {
            id: "bot-sol".into(),
            provider: "opencode".into(),
            model: Some("amazon-bedrock/claude-fable-5-opus".into()),
            effort: Some("medium".into()),
        }));
        assert_eq!(client.revision(), rev_before + 1);
        assert_eq!(client.state().agents.agents[0].provider, "opencode");
        assert_eq!(
            client.state().agents.agents[0].model.as_deref(),
            Some("amazon-bedrock/claude-fable-5-opus")
        );
        assert_eq!(
            client.state().agents.agents[0].effort.as_deref(),
            Some("medium")
        );

        // A live agent event arriving before SetBotProvider settles must NOT be clobbered
        // when the optimistic patch replays.
        let mut confirmed_with_msg = bot;
        confirmed_with_msg.messages.push(agents::AgentMessage {
            id: "m-live".into(),
            sender: agents::AgentMessageSender::Agent,
            text: "streaming reply".into(),
            at: 2,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            agent_completion: None,
            reply_to: None,
        });
        updates
            .send(Update::Event(Box::new(Event::Agents(
                agents::Event::AgentUpserted(Box::new(confirmed_with_msg.clone())),
            ))))
            .unwrap();
        client.poll();
        assert_eq!(client.state().agents.agents[0].messages.len(), 1);
        assert_eq!(client.state().agents.agents[0].provider, "opencode");
        assert_eq!(
            client.state().agents.agents[0].model.as_deref(),
            Some("amazon-bedrock/claude-fable-5-opus")
        );

        // SetEffort applies optimistically too.
        client.send(Command::Agents(agents::Command::SetEffort {
            agent: "bot-sol".into(),
            effort: "xhigh".into(),
        }));
        assert_eq!(
            client.state().agents.agents[0].effort.as_deref(),
            Some("xhigh")
        );

        // Settling an unrelated non-pending command does not trigger a redundant revision bump.
        client.send(Command::Providers(providers::Command::RefreshUsage));
        let rev_before_noop = client.revision();
        updates
            .send(Update::Settled {
                id: 3,
                failure: None,
            })
            .unwrap();
        client.poll();
        assert_eq!(client.revision(), rev_before_noop);
    }

    #[test]
    fn optimistic_bot_provider_and_effort_reconcile_per_model_efforts() {
        let (mut client, updates, _sent) = linked();
        let mut initial = WorkspaceState::default();
        initial.providers.providers.push(providers::Provider {
            id: "opencode".into(),
            label: "OpenCode".into(),
            available: true,
            models: vec![
                "opencode/hy4-flash-free".into(),
                "opencode/deepseek-v4.1-flash-free".into(),
                "opencode/big-pickle".into(),
            ],
            model_names: std::collections::BTreeMap::new(),
            efforts: vec!["none".into(), "high".into()],
            model_efforts: std::collections::BTreeMap::from([
                (
                    "opencode/hy4-flash-free".into(),
                    vec!["none".into(), "high".into()],
                ),
                (
                    "opencode/deepseek-v4.1-flash-free".into(),
                    vec!["low".into(), "high".into(), "max".into()],
                ),
                ("opencode/big-pickle".into(), Vec::new()),
            ]),
            commands: Vec::new(),
            usage: None,
            unavailable_reason: None,
        });
        initial.settings.providers.push(settings::ProviderConfig {
            id: "opencode".into(),
            enabled: true,
            command: String::new(),
            default_model: "opencode/big-pickle".into(),
            default_effort: "high".into(),
        });
        let bot: agents::Agent = serde_json::from_value(serde_json::json!({
            "id": "bot-sol",
            "name": "Sol",
            "folder": "mango",
            "task": "",
            "provider": "opencode",
            "model": "opencode/hy4-flash-free",
            "effort": "none",
            "status": "running",
            "started_at": 1,
            "finished_at": null,
            "progress": null,
            "output": "",
            "parent": null,
            "avatar": { "shape": "slender", "color": "#5b8def" },
            "inspector": null,
            "bot": { "role": "Research", "soul": "", "instructions": "" }
        }))
        .unwrap();
        initial.agents.agents.push(bot);
        updates.send(Update::Snapshot(Box::new(initial))).unwrap();
        client.poll();

        // Supported effort on target model is preserved and normalized.
        client.send(Command::Agents(agents::Command::SetBotProvider {
            id: "bot-sol".into(),
            provider: "opencode".into(),
            model: Some("opencode/deepseek-v4.1-flash-free".into()),
            effort: Some("HIGH".into()),
        }));
        assert_eq!(
            client.state().agents.agents[0].effort.as_deref(),
            Some("high")
        );

        // Unsupported effort ("none" from hy4) is cleared on deepseek.
        client.send(Command::Agents(agents::Command::SetBotProvider {
            id: "bot-sol".into(),
            provider: "opencode".into(),
            model: Some("opencode/deepseek-v4.1-flash-free".into()),
            effort: Some("none".into()),
        }));
        assert_eq!(client.state().agents.agents[0].effort, None);

        // Model with no effort options clears effort even when SetBotProvider passes one.
        client.send(Command::Agents(agents::Command::SetBotProvider {
            id: "bot-sol".into(),
            provider: "opencode".into(),
            model: Some("opencode/big-pickle".into()),
            effort: Some("high".into()),
        }));
        assert_eq!(client.state().agents.agents[0].effort, None);

        // SetEffort keeps supported effort and clears unsupported effort on current model.
        client.send(Command::Agents(agents::Command::SetBotProvider {
            id: "bot-sol".into(),
            provider: "opencode".into(),
            model: Some("opencode/deepseek-v4.1-flash-free".into()),
            effort: Some("max".into()),
        }));
        assert_eq!(
            client.state().agents.agents[0].effort.as_deref(),
            Some("max")
        );
        client.send(Command::Agents(agents::Command::SetEffort {
            agent: "bot-sol".into(),
            effort: "low".into(),
        }));
        assert_eq!(
            client.state().agents.agents[0].effort.as_deref(),
            Some("low")
        );
        client.send(Command::Agents(agents::Command::SetEffort {
            agent: "bot-sol".into(),
            effort: "none".into(),
        }));
        assert_eq!(client.state().agents.agents[0].effort, None);

        // Switching to default model (big-pickle) reconciles against settings default_model.
        client.send(Command::Agents(agents::Command::SetBotProvider {
            id: "bot-sol".into(),
            provider: "opencode".into(),
            model: None,
            effort: Some("high".into()),
        }));
        assert_eq!(client.state().agents.agents[0].effort, None);

        // Switching to an unprobed provider preserves requested effort.
        client.send(Command::Agents(agents::Command::SetBotProvider {
            id: "bot-sol".into(),
            provider: "custom-unprobed".into(),
            model: Some("custom/model".into()),
            effort: Some("xhigh".into()),
        }));
        assert_eq!(
            client.state().agents.agents[0].effort.as_deref(),
            Some("xhigh")
        );
        client.send(Command::Agents(agents::Command::SetEffort {
            agent: "bot-sol".into(),
            effort: "max".into(),
        }));
        assert_eq!(
            client.state().agents.agents[0].effort.as_deref(),
            Some("max")
        );

        // Switching back to a probed provider whose default_model has no efforts clears default_effort.
        client.send(Command::Agents(agents::Command::SetBotProvider {
            id: "bot-sol".into(),
            provider: "opencode".into(),
            model: None,
            effort: None,
        }));
        assert_eq!(client.state().agents.agents[0].effort, None);
    }

    #[test]
    fn granular_domain_revs_isolate_streaming_deltas_from_roster_and_schedules() {
        let (mut client, updates, _sent) = linked();
        let mut initial = WorkspaceState::default();
        let mut bot: agents::Agent = serde_json::from_value(serde_json::json!({
            "id": "bot-sol",
            "name": "Sol",
            "folder": "mango",
            "provider": "google",
            "task": "Bot",
            "status": "running",
            "started_at": 1,
            "finished_at": null,
            "progress": null,
            "output": "",
            "parent": null,
            "avatar": { "shape": "slender", "color": "#5b8def" },
            "inspector": null,
            "bot": { "role": "Ops", "soul": "", "instructions": "", "pinned": true }
        }))
        .unwrap();
        bot.messages.push(agents::AgentMessage {
            id: "m-1".into(),
            sender: agents::AgentMessageSender::Agent,
            text: "Hello".into(),
            at: 2,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            agent_completion: None,
            reply_to: None,
        });
        initial.agents.agents.push(bot);
        updates.send(Update::Snapshot(Box::new(initial))).unwrap();
        client.poll();

        let revs0 = client.revs();
        updates
            .send(Update::Event(Box::new(Event::Agents(
                agents::Event::AgentTextAppended {
                    agent: "bot-sol".into(),
                    id: "m-1".into(),
                    text: " world".into(),
                },
            ))))
            .unwrap();
        client.poll();
        let revs1 = client.revs();
        assert_eq!(revs1.agents, revs0.agents + 1);
        assert_eq!(revs1.roster, revs0.roster);
        assert_eq!(revs1.schedules, revs0.schedules);
        assert_eq!(revs1.settings, revs0.settings);
        assert_eq!(
            client.state().agents.agents[0].messages[0].text,
            "Hello world"
        );
    }
}
