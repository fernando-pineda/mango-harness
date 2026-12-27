use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::DateTime;
use mh_connectors::policy::{self, Rule};
use mh_protocol::Event as AnyEvent;
use mh_protocol::connectors::{
    GatewayStatus, SLACK_EVENT_CHANNEL_MESSAGES, SLACK_EVENT_DM, SLACK_EVENT_MENTION, Server,
    Watcher, WatcherSource,
};
use reqwest::header;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::{Runtime, lock, unique};

pub(crate) const MAX_POLL_SECS: u64 = 3600;
pub(crate) const MAX_BACKOFF_SECS: u64 = 600;

const SEARCH_OVERLAP_SECS: u64 = 15;
const MAX_MESSAGES_PER_POLL: usize = 50;
const MAX_SEEN_KEYS: usize = 2000;
const MAX_SEARCH_PAGES: usize = 5;
const MAX_TOOL_LIST_PAGES: usize = 10;
const MAX_FALLBACK_CHANNELS: usize = 20;
const MAX_MONITORED_CHANNELS: usize = 20;
const MAX_CHANNEL_LIST_PAGES: usize = 5;
const MAX_GENERIC_TOOLS_PER_POLL: usize = 3;
const GENERIC_LIMIT_VALUE: u64 = 20;
const TOOL_CACHE_TTL: Duration = Duration::from_secs(300);
const IDLE_WATERMARK_ADVANCE_SECS: u64 = 300;
const IDLE_WATERMARK_LAG_SECS: u64 = 60;
const HTTP_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const HTTP_REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const NOTIFY_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_MCP_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const MCP_PROTOCOL_VERSION: &str = "2025-06-18";

/// Hard allowlist for Slack-specific specialized polling calls.
const READ_ONLY_SLACK_TOOLS: &[&str] = &[
    "slack_read_user_profile",
    "slack_search_public_and_private",
    "slack_list_user_channels",
    "slack_read_channel",
    "slack_read_thread",
    "slack_search_users",
];

/// Explicit read/query verbs required on every generic MCP poll tool.
const EXPLICIT_READ_VERBS: &[&str] = &[
    "browse", "check", "fetch", "find", "get", "inspect", "list", "lookup", "poll", "query",
    "read", "search", "show", "view",
];

/// Mutating, sending, drafting, or side-effect verbs forbidden anywhere in a poll tool name.
const FORBIDDEN_POLL_WORDS: &[&str] = &[
    "ack",
    "acknowledge",
    "activate",
    "add",
    "alter",
    "answer",
    "append",
    "approve",
    "archive",
    "assign",
    "authorize",
    "batch",
    "block",
    "boost",
    "broadcast",
    "cancel",
    "change",
    "claim",
    "clean",
    "cleanup",
    "clear",
    "clone",
    "close",
    "complete",
    "compose",
    "connect",
    "consume",
    "copy",
    "create",
    "deactivate",
    "decide",
    "del",
    "delete",
    "deliver",
    "deploy",
    "dequeue",
    "destroy",
    "disable",
    "disconnect",
    "dismiss",
    "dispatch",
    "download",
    "draft",
    "drain",
    "drop",
    "duplicate",
    "edit",
    "emit",
    "enable",
    "end",
    "escalate",
    "eval",
    "exec",
    "execute",
    "export",
    "finish",
    "forward",
    "grant",
    "hand",
    "hide",
    "import",
    "init",
    "insert",
    "install",
    "invite",
    "invoke",
    "join",
    "leave",
    "like",
    "lock",
    "mark",
    "merge",
    "modify",
    "move",
    "mute",
    "new",
    "open",
    "patch",
    "pause",
    "pin",
    "play",
    "pop",
    "process",
    "prune",
    "publish",
    "purge",
    "push",
    "put",
    "react",
    "register",
    "reject",
    "remember",
    "remove",
    "rename",
    "reopen",
    "replay",
    "repost",
    "request",
    "requeue",
    "resend",
    "reset",
    "resolve",
    "respond",
    "restart",
    "restore",
    "resume",
    "retry",
    "revert",
    "revoke",
    "rm",
    "rollback",
    "rotate",
    "run",
    "save",
    "schedule",
    "send",
    "set",
    "setup",
    "share",
    "silence",
    "snooze",
    "spam",
    "start",
    "stop",
    "submit",
    "subscribe",
    "suppress",
    "sync",
    "take",
    "test",
    "toggle",
    "transition",
    "trash",
    "trigger",
    "unarchive",
    "unblock",
    "uninstall",
    "unlock",
    "unpin",
    "unregister",
    "unsubscribe",
    "update",
    "upload",
    "upsert",
    "verify",
    "write",
];

/// Words that are mutating when used as a leading action verb (e.g. `post_message`, `reply_thread`,
/// `comment_issue`, `log_time`, `label_issue`, `flag_message`) even though their plural/noun forms
/// may appear as the object of a read verb (e.g. `list_comments`, `get_posts`, `read_replies`).
const FORBIDDEN_LEADING_VERBS: &[&str] = &[
    "comment", "flag", "label", "log", "post", "reply", "report", "watch",
];

/// Static configuration/metadata target nouns excluded from automatic generic MCP polling
/// when they are the primary (last) noun of the tool name.
const STATIC_TARGET_NOUNS: &[&str] = &[
    "account",
    "accounts",
    "album",
    "albums",
    "audience",
    "audiences",
    "badge",
    "badges",
    "billing",
    "catalog",
    "client",
    "clients",
    "component",
    "components",
    "config",
    "definition",
    "definitions",
    "docs",
    "domain",
    "domains",
    "emoji",
    "emojis",
    "grant",
    "grants",
    "health",
    "import",
    "imports",
    "ip",
    "ips",
    "key",
    "keys",
    "label",
    "labels",
    "license",
    "limit",
    "limits",
    "location",
    "locations",
    "member",
    "members",
    "model",
    "models",
    "oauth",
    "onboarding",
    "permission",
    "permissions",
    "pixel",
    "pixels",
    "pool",
    "pools",
    "preference",
    "preferences",
    "profile",
    "project",
    "projects",
    "property",
    "properties",
    "rate",
    "registries",
    "registry",
    "route",
    "routes",
    "rules",
    "schema",
    "secret",
    "secrets",
    "segment",
    "segments",
    "settings",
    "skill",
    "space",
    "spaces",
    "status",
    "suppression",
    "suppressions",
    "tag",
    "tags",
    "template",
    "templates",
    "theme",
    "topic",
    "topics",
    "usage",
    "user",
    "users",
    "variable",
    "variables",
    "webhook",
    "webhooks",
    "workspace",
    "workspaces",
];

const ARRAY_CONTAINER_KEYS: &[&str] = &[
    "items",
    "data",
    "results",
    "messages",
    "threads",
    "emails",
    "conversations",
    "issues",
    "events",
    "notifications",
    "findings",
    "tasks",
    "alerts",
    "comments",
    "pull_requests",
    "pullRequests",
    "records",
    "entries",
    "rows",
    "logs",
    "leads",
    "tickets",
    "incidents",
    "deliveries",
];

const ITEM_ID_KEYS: &[&str] = &[
    "id",
    "uuid",
    "key",
    "message_id",
    "messageId",
    "thread_id",
    "threadId",
    "event_id",
    "eventId",
    "ts",
    "message_ts",
    "messageTs",
    "number",
    "sha",
    "guid",
    "url",
    "permalink",
];

const ITEM_REVISION_KEYS: &[&str] = &[
    "updated_at",
    "updatedAt",
    "last_message_at",
    "lastMessageAt",
    "last_activity_at",
    "lastActivityAt",
    "modified_at",
    "modifiedAt",
    "ts",
    "created_at",
    "createdAt",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PollOutcome {
    Initialized {
        owner_user_id: Option<String>,
        cursor_ts: String,
    },
    Polled {
        emitted: usize,
        skipped_duplicates: usize,
        cursor_ts: String,
    },
    SkippedDisabled,
    SkippedNotPollable,
    SkippedDisconnected,
    SkippedInFlight,
    Failed(String),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct CursorStore {
    #[serde(default)]
    watchers: BTreeMap<String, WatcherCursor>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct WatcherCursor {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    connector: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner_user_id: Option<String>,
    #[serde(default)]
    started_at_ts: String,
    #[serde(default)]
    last_ts: String,
    #[serde(default)]
    seen: Vec<String>,
}

impl WatcherCursor {
    fn key(scope: &str, id: &str) -> String {
        format!("{scope}:{id}")
    }

    /// Checks whether `key` is already in the LRU `seen` window; on a hit, refreshes its position
    /// to the tail so long-lived items stay protected from eviction.
    fn check_and_touch_raw(&mut self, key: &str) -> bool {
        if let Some(pos) = self.seen.iter().position(|existing| existing == key) {
            let item = self.seen.remove(pos);
            self.seen.push(item);
            true
        } else {
            false
        }
    }

    fn has_seen(&self, scope: &str, id: &str) -> bool {
        let key = Self::key(scope, id);
        self.seen.iter().any(|existing| existing == &key)
    }

    fn remember_raw(&mut self, key: String) {
        if let Some(pos) = self.seen.iter().position(|existing| existing == &key) {
            let item = self.seen.remove(pos);
            self.seen.push(item);
            return;
        }
        self.seen.push(key);
        if self.seen.len() > MAX_SEEN_KEYS {
            let excess = self.seen.len() - MAX_SEEN_KEYS;
            self.seen.drain(0..excess);
        }
    }

    fn remember(&mut self, scope: &str, id: &str) {
        self.remember_raw(Self::key(scope, id));
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SlackMessage {
    pub channel: String,
    pub channel_name: String,
    pub channel_type: String,
    pub user: String,
    pub user_name: String,
    pub ts: String,
    pub thread_ts: Option<String>,
    pub text: String,
    pub is_bot: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SlackChannelSelector {
    /// Exact Slack channel ID (e.g. `C0C9XKG44CX`).
    Id(String),
    /// Normalized channel name without leading `#`, lowercase (e.g. `comsec-shield`).
    Name(String),
}

impl SlackChannelSelector {
    pub(crate) fn search_modifier(&self) -> String {
        match self {
            Self::Id(id) => format!("in:<#{id}>"),
            Self::Name(name) => format!("in:#{name}"),
        }
    }

    pub(crate) fn matches_message(&self, msg: &SlackMessage) -> bool {
        match self {
            Self::Id(id) => msg.channel.eq_ignore_ascii_case(id),
            Self::Name(name) => msg
                .channel_name
                .trim()
                .trim_start_matches('#')
                .eq_ignore_ascii_case(name),
        }
    }

    fn matches_channel(&self, ch: &SlackChannel) -> bool {
        match self {
            Self::Id(id) => ch.id.eq_ignore_ascii_case(id),
            Self::Name(name) => ch
                .name
                .trim()
                .trim_start_matches('#')
                .eq_ignore_ascii_case(name),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum CandidateKind {
    Mention = 0,
    MonitoredChannel = 1,
    Dm = 2,
}

impl CandidateKind {
    fn event_type(self) -> &'static str {
        match self {
            Self::Mention => "app_mention",
            Self::MonitoredChannel | Self::Dm => "message",
        }
    }
}

fn is_slack_channel_id(raw: &str) -> bool {
    raw.len() >= 5
        && (raw.starts_with('C') || raw.starts_with('G'))
        && raw
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && raw.bytes().any(|b| b.is_ascii_digit())
}

fn is_slack_dm_id(raw: &str) -> bool {
    raw.len() >= 5
        && raw.starts_with('D')
        && raw
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && raw.bytes().any(|b| b.is_ascii_digit())
}

fn is_valid_slack_channel_name(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 80
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn parse_channel_selector(raw_val: &str) -> Option<SlackChannelSelector> {
    let trimmed = raw_val
        .trim()
        .trim_matches(|c| matches!(c, '"' | '\''))
        .trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(inner) = trimmed.strip_prefix("<#").and_then(|s| s.strip_suffix('>')) {
        let id = inner.split('|').next().unwrap_or("").trim();
        if is_slack_channel_id(id) {
            return Some(SlackChannelSelector::Id(id.to_owned()));
        }
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('#') {
        let name = rest.trim();
        return is_valid_slack_channel_name(name)
            .then(|| SlackChannelSelector::Name(name.to_ascii_lowercase()));
    }
    if is_slack_dm_id(trimmed) {
        return None;
    }
    if is_slack_channel_id(trimmed) {
        return Some(SlackChannelSelector::Id(trimmed.to_owned()));
    }
    is_valid_slack_channel_name(trimmed)
        .then(|| SlackChannelSelector::Name(trimmed.to_ascii_lowercase()))
}

pub(crate) fn normalize_slack_channel_config(raw: &str) -> Result<String, String> {
    match parse_channel_selector(raw) {
        Some(SlackChannelSelector::Id(id)) => Ok(id),
        Some(SlackChannelSelector::Name(name)) => Ok(format!("#{name}")),
        None => Err(format!(
            "invalid Slack channel {raw:?}; use a channel name like #general or channel ID like C0123ABC"
        )),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SlackChannelPlan {
    None,
    Explicit(Vec<SlackChannelSelector>),
    AllAccessible,
}

impl SlackChannelPlan {
    pub(crate) fn is_active(&self) -> bool {
        !matches!(self, Self::None)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SlackPollPlan {
    pub(crate) dms: bool,
    pub(crate) mentions: bool,
    pub(crate) channels: SlackChannelPlan,
}

pub(crate) fn build_slack_poll_plan(watcher: &Watcher) -> SlackPollPlan {
    let mut merged = Vec::new();
    for raw in &watcher.channels {
        if let Some(sel) = parse_channel_selector(raw)
            && !merged.contains(&sel)
        {
            merged.push(sel);
            if merged.len() >= MAX_MONITORED_CHANNELS {
                break;
            }
        }
    }
    if merged.len() < MAX_MONITORED_CHANNELS {
        for sel in extract_monitored_slack_channels(&watcher.filter) {
            if !merged.contains(&sel) {
                merged.push(sel);
                if merged.len() >= MAX_MONITORED_CHANNELS {
                    break;
                }
            }
        }
    }

    if watcher.events.is_empty() {
        return SlackPollPlan {
            dms: true,
            mentions: true,
            channels: if merged.is_empty() {
                SlackChannelPlan::None
            } else {
                SlackChannelPlan::Explicit(merged)
            },
        };
    }

    let dms = watcher.events.iter().any(|e| e == SLACK_EVENT_DM);
    let mentions = watcher.events.iter().any(|e| e == SLACK_EVENT_MENTION);
    let channel_messages = watcher
        .events
        .iter()
        .any(|e| e == SLACK_EVENT_CHANNEL_MESSAGES);
    let channels = if !channel_messages {
        SlackChannelPlan::None
    } else if merged.is_empty() {
        SlackChannelPlan::AllAccessible
    } else {
        SlackChannelPlan::Explicit(merged)
    };
    SlackPollPlan {
        dms,
        mentions,
        channels,
    }
}

pub(crate) fn extract_monitored_slack_channels(filter: &str) -> Vec<SlackChannelSelector> {
    let trimmed = filter.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut selectors = Vec::new();
    for branch in crate::watchers::split_keyword(trimmed, " or ") {
        for raw_term in crate::watchers::split_keyword(branch, " and ") {
            let term = raw_term
                .trim()
                .trim_start_matches('(')
                .trim_end_matches(')')
                .trim();
            let pair = term.split_once("==").or_else(|| term.split_once(':'));
            let Some((key, val)) = pair else {
                continue;
            };
            let key_lower = key.trim().to_ascii_lowercase();
            if !crate::watchers::is_channel_filter_key(&key_lower) {
                continue;
            }
            if let Some(sel) = parse_channel_selector(val)
                && !selectors.contains(&sel)
            {
                selectors.push(sel);
                if selectors.len() >= MAX_MONITORED_CHANNELS {
                    return selectors;
                }
            }
        }
    }
    selectors
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SlackChannel {
    id: String,
    name: String,
    channel_type: String,
    archived: bool,
}

fn is_accessible_public_or_private_channel(ch: &SlackChannel) -> bool {
    let id_upper = ch.id.trim().to_ascii_uppercase();
    let name_lower = ch.name.trim().trim_start_matches('#').to_ascii_lowercase();
    !ch.archived
        && !id_upper.is_empty()
        && !is_slack_dm_id(&id_upper)
        && !ch.channel_type.eq_ignore_ascii_case("im")
        && !ch.channel_type.eq_ignore_ascii_case("mpim")
        && !name_lower.starts_with("mpdm-")
}

#[derive(Clone, Debug)]
pub(crate) struct McpToolSpec {
    pub wire_name: String,
    pub local_name: String,
    pub description: String,
    pub input_schema: Value,
    pub read_only_hint: Option<bool>,
    pub destructive_hint: Option<bool>,
}

impl McpToolSpec {
    fn required_fields(&self) -> Vec<&str> {
        self.input_schema
            .get("required")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default()
    }
}

struct ToolCacheEntry {
    fetched_at: Instant,
    tools: Vec<McpToolSpec>,
}

enum TargetResolution {
    Ready(Box<PollTarget>),
    Disconnected,
    NotPollable,
}

#[derive(Clone, Debug)]
enum PollTarget {
    Gateway {
        gateway_url: String,
        server: Server,
        pinned_tool: Option<String>,
    },
    Direct {
        endpoint_url: String,
        /// Safe display label (host[:port] only, never query params or secret path segments).
        label: String,
        /// Stable hashed identity of the full endpoint URL (scheme://host:port/path?query)
        /// used for `connector_changed` detection without leaking query/path tokens.
        identity_key: String,
        pinned_tool: Option<String>,
    },
}

impl PollTarget {
    fn endpoint_url(&self) -> &str {
        match self {
            Self::Gateway { gateway_url, .. } => gateway_url,
            Self::Direct { endpoint_url, .. } => endpoint_url,
        }
    }

    fn is_loopback_gateway(&self) -> bool {
        matches!(self, Self::Gateway { .. })
    }

    fn server_prefix(&self) -> Option<&str> {
        match self {
            Self::Gateway { server, .. } => Some(server.id.as_str()),
            Self::Direct { .. } => None,
        }
    }

    fn connector_label(&self) -> &str {
        match self {
            Self::Gateway { server, .. } => server.id.as_str(),
            Self::Direct { label, .. } => label.as_str(),
        }
    }

    fn cursor_key(&self) -> String {
        let base = match self {
            Self::Gateway { server, .. } => server.id.as_str(),
            Self::Direct { identity_key, .. } => identity_key.as_str(),
        };
        match self.pinned_tool() {
            Some(tool) => format!("{base}:{tool}"),
            None => base.to_owned(),
        }
    }

    fn pinned_tool(&self) -> Option<&str> {
        match self {
            Self::Gateway { pinned_tool, .. } | Self::Direct { pinned_tool, .. } => {
                pinned_tool.as_deref()
            }
        }
    }

    fn wire_tool_name(&self, local_tool: &str) -> String {
        match self.server_prefix() {
            Some(prefix) => format!("{prefix}__{local_tool}"),
            None => local_tool.to_owned(),
        }
    }

    fn cache_key(&self) -> String {
        match self {
            Self::Gateway {
                gateway_url,
                server,
                ..
            } => format!("gw:{gateway_url}:{}", server.id),
            Self::Direct { identity_key, .. } => format!("direct:{identity_key}"),
        }
    }

    fn gateway_server(&self) -> Option<&Server> {
        match self {
            Self::Gateway { server, .. } => Some(server),
            Self::Direct { .. } => None,
        }
    }
}

struct McpSession {
    session_id: Option<String>,
    next_id: u64,
}

type EndpointSessionLock = Arc<tokio::sync::Mutex<Option<McpSession>>>;

struct McpClient {
    gateway_http: reqwest::Client,
    direct_http: reqwest::Client,
    /// Per-endpoint session locks so a slow direct URL never stalls other watchers.
    sessions: Mutex<HashMap<String, EndpointSessionLock>>,
    tool_cache: Mutex<HashMap<String, ToolCacheEntry>>,
}

impl McpClient {
    fn new() -> Self {
        let gateway_http = reqwest::Client::builder()
            .connect_timeout(HTTP_CONNECT_TIMEOUT)
            .timeout(HTTP_REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .expect("gateway HTTP client builds cleanly");
        let direct_http = reqwest::Client::builder()
            .connect_timeout(HTTP_CONNECT_TIMEOUT)
            .timeout(HTTP_REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("direct MCP HTTP client builds cleanly");
        Self {
            gateway_http,
            direct_http,
            sessions: Mutex::default(),
            tool_cache: Mutex::default(),
        }
    }

    fn http_for(&self, loopback_gateway: bool) -> &reqwest::Client {
        if loopback_gateway {
            &self.gateway_http
        } else {
            &self.direct_http
        }
    }

    fn session_lock(&self, endpoint_url: &str) -> EndpointSessionLock {
        let mut map = lock(&self.sessions);
        map.entry(endpoint_url.to_owned())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(None)))
            .clone()
    }

    fn clear_tool_cache(&self) {
        lock(&self.tool_cache).clear();
    }

    fn invalidate_tool_cache(&self, cache_key: &str) {
        lock(&self.tool_cache).remove(cache_key);
    }

    async fn list_tools(&self, target: &PollTarget) -> Result<Vec<McpToolSpec>, String> {
        let cache_key = target.cache_key();
        {
            let cache = lock(&self.tool_cache);
            if let Some(entry) = cache.get(&cache_key)
                && entry.fetched_at.elapsed() < TOOL_CACHE_TTL
            {
                return Ok(entry.tools.clone());
            }
        }

        let endpoint = target.endpoint_url();
        let loopback = target.is_loopback_gateway();
        let prefix = target.server_prefix().map(|s| format!("{s}__"));
        let mut specs = Vec::new();
        let mut page_cursor: Option<String> = None;

        for _ in 0..MAX_TOOL_LIST_PAGES {
            let params = match &page_cursor {
                Some(cur) => json!({ "cursor": cur }),
                None => json!({}),
            };
            let reply = self
                .send_jsonrpc(endpoint, loopback, "tools/list", params)
                .await?;
            let raw_tools = reply
                .get("tools")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();

            for item in raw_tools {
                let Some(wire_name) = item.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let local_name = match &prefix {
                    Some(pref) => match wire_name.strip_prefix(pref) {
                        Some(local) => local.to_owned(),
                        None => continue,
                    },
                    None => wire_name.to_owned(),
                };
                if let Some(server) = target.gateway_server()
                    && !server_has_tool(server, &local_name)
                {
                    continue;
                }
                let description = item
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let input_schema = item
                    .get("inputSchema")
                    .or_else(|| item.get("input_schema"))
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let annotations = item.get("annotations");
                let read_only_hint = annotations
                    .and_then(|a| a.get("readOnlyHint"))
                    .and_then(Value::as_bool);
                let destructive_hint = annotations
                    .and_then(|a| a.get("destructiveHint"))
                    .and_then(Value::as_bool);
                specs.push(McpToolSpec {
                    wire_name: wire_name.to_owned(),
                    local_name,
                    description,
                    input_schema,
                    read_only_hint,
                    destructive_hint,
                });
            }

            let next = reply
                .get("nextCursor")
                .or_else(|| reply.get("next_cursor"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            match next {
                Some(cur) if page_cursor.as_deref() != Some(cur.as_str()) => {
                    page_cursor = Some(cur);
                }
                _ => break,
            }
        }

        lock(&self.tool_cache).insert(
            cache_key,
            ToolCacheEntry {
                fetched_at: Instant::now(),
                tools: specs.clone(),
            },
        );
        Ok(specs)
    }

    async fn call_slack_tool(
        &self,
        target: &PollTarget,
        tool_name: &str,
        arguments: Value,
    ) -> Result<Value, String> {
        if !READ_ONLY_SLACK_TOOLS.contains(&tool_name) {
            return Err(format!("refused non-read-only tool {tool_name}"));
        }
        let wire_name = target.wire_tool_name(tool_name);
        self.call_raw_tool(
            target.endpoint_url(),
            target.is_loopback_gateway(),
            &wire_name,
            arguments,
        )
        .await
    }

    async fn call_read_only_tool(
        &self,
        target: &PollTarget,
        tool: &McpToolSpec,
        is_slack: bool,
        arguments: Value,
    ) -> Result<Value, String> {
        if !is_safe_poll_tool(tool, is_slack) {
            return Err(format!("refused non-read-only tool {}", tool.local_name));
        }
        self.call_raw_tool(
            target.endpoint_url(),
            target.is_loopback_gateway(),
            &tool.wire_name,
            arguments,
        )
        .await
    }

    async fn call_raw_tool(
        &self,
        endpoint_url: &str,
        loopback_gateway: bool,
        wire_name: &str,
        arguments: Value,
    ) -> Result<Value, String> {
        let result = self
            .send_jsonrpc(
                endpoint_url,
                loopback_gateway,
                "tools/call",
                json!({
                    "name": wire_name,
                    "arguments": arguments,
                }),
            )
            .await?;
        if result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            let msg =
                extract_tool_text(&result).unwrap_or_else(|| "tool returned isError".to_owned());
            return Err(format!("{wire_name}: {msg}"));
        }
        if let Some(structured) = result.get("structuredContent")
            && !structured.is_null()
        {
            return Ok(structured.clone());
        }
        if let Some(text) = extract_tool_text(&result) {
            if let Ok(parsed) = serde_json::from_str::<Value>(&text) {
                return Ok(parsed);
            }
            return Ok(Value::String(text));
        }
        Ok(result)
    }

    async fn send_jsonrpc(
        &self,
        endpoint_url: &str,
        loopback_gateway: bool,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        let session_lock = self.session_lock(endpoint_url);
        for attempt in 0..2 {
            let (session_id, id) = self
                .ensure_session(&session_lock, endpoint_url, loopback_gateway)
                .await?;
            match self
                .post_jsonrpc(
                    endpoint_url,
                    loopback_gateway,
                    session_id.as_deref(),
                    id,
                    method,
                    &params,
                )
                .await
            {
                Ok(value) => return Ok(value),
                Err(CallError::StaleSession(reason)) if attempt == 0 => {
                    tracing::debug!(
                        method,
                        reason = %reason,
                        "resetting watcher MCP session after stale session response"
                    );
                    *session_lock.lock().await = None;
                }
                Err(CallError::StaleSession(reason) | CallError::Fatal(reason)) => {
                    return Err(reason);
                }
            }
        }
        Err(format!("MCP {method} retry exhausted"))
    }

    async fn ensure_session(
        &self,
        session_lock: &EndpointSessionLock,
        endpoint_url: &str,
        loopback_gateway: bool,
    ) -> Result<(Option<String>, u64), String> {
        let mut slot = session_lock.lock().await;
        if let Some(session) = slot.as_mut() {
            session.next_id = session.next_id.saturating_add(1);
            return Ok((session.session_id.clone(), session.next_id));
        }

        let http = self.http_for(loopback_gateway);
        let response = http
            .post(endpoint_url)
            .header(header::ACCEPT, "application/json, text/event-stream")
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": { "name": "mango-harness-watcher", "version": "1" }
                }
            }))
            .send()
            .await
            .map_err(|err| format!("MCP initialize failed: {}", err.without_url()))?;

        let status = response.status();
        let session_id = response
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let body = read_bounded_text(response)
            .await
            .map_err(|err| format!("MCP initialize read failed: {err}"))?;
        if !status.is_success() {
            return Err(format!("MCP initialize returned HTTP {}", status.as_u16()));
        }
        let reply = parse_jsonrpc_body(&body, 1)?;
        if let Some(error) = reply.get("error") {
            let msg = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("initialize rejected");
            return Err(format!("MCP initialize error: {msg}"));
        }

        // Best-effort initialized notification required by strict MCP servers (short timeout).
        let mut notify = http
            .post(endpoint_url)
            .timeout(NOTIFY_TIMEOUT)
            .header(header::ACCEPT, "application/json, text/event-stream")
            .json(&json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            }));
        if let Some(sid) = &session_id {
            notify = notify.header("mcp-session-id", sid);
        }
        let _ = notify.send().await;

        let next_id = 2;
        *slot = Some(McpSession {
            session_id: session_id.clone(),
            next_id,
        });
        Ok((session_id, next_id))
    }

    async fn post_jsonrpc(
        &self,
        endpoint_url: &str,
        loopback_gateway: bool,
        session_id: Option<&str>,
        id: u64,
        method: &str,
        params: &Value,
    ) -> Result<Value, CallError> {
        let http = self.http_for(loopback_gateway);
        let mut req = http
            .post(endpoint_url)
            .header(header::ACCEPT, "application/json, text/event-stream")
            .json(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": method,
                "params": params,
            }));
        if let Some(sid) = session_id {
            req = req.header("mcp-session-id", sid);
        }
        let response = req.send().await.map_err(|err| {
            CallError::Fatal(format!("MCP request failed: {}", err.without_url()))
        })?;
        let status = response.status();
        let body = read_bounded_text(response)
            .await
            .map_err(|err| CallError::Fatal(format!("MCP response read failed: {err}")))?;
        if matches!(status.as_u16(), 400 | 404) && session_id.is_some() {
            return Err(CallError::StaleSession(format!("HTTP {}", status.as_u16())));
        }
        if !status.is_success() {
            return Err(CallError::Fatal(format!(
                "MCP {method} returned HTTP {}",
                status.as_u16()
            )));
        }
        let reply = parse_jsonrpc_body(&body, id).map_err(CallError::Fatal)?;
        if let Some(error) = reply.get("error") {
            let msg = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("MCP error");
            if session_id.is_some() && msg.to_ascii_lowercase().contains("session") {
                return Err(CallError::StaleSession(msg.to_owned()));
            }
            return Err(CallError::Fatal(format!("{method}: {msg}")));
        }
        Ok(reply.get("result").cloned().unwrap_or(Value::Null))
    }
}

async fn read_bounded_text(mut response: reqwest::Response) -> Result<String, String> {
    if let Some(len) = response.content_length()
        && len as usize > MAX_MCP_RESPONSE_BYTES
    {
        return Err(format!(
            "MCP response exceeded {MAX_MCP_RESPONSE_BYTES} byte limit"
        ));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|err| err.without_url().to_string())?
    {
        if buf.len().saturating_add(chunk.len()) > MAX_MCP_RESPONSE_BYTES {
            return Err(format!(
                "MCP response exceeded {MAX_MCP_RESPONSE_BYTES} byte limit"
            ));
        }
        buf.extend_from_slice(&chunk);
    }
    String::from_utf8(buf).map_err(|_| "MCP response was not valid UTF-8".to_owned())
}

enum CallError {
    StaleSession(String),
    Fatal(String),
}

fn parse_jsonrpc_body(body: &str, expected_id: u64) -> Result<Value, String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err("empty MCP response".to_owned());
    }
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        return Ok(val);
    }
    let mut fallback = None;
    for line in trimmed.lines() {
        let data = line
            .strip_prefix("data:")
            .map(str::trim)
            .unwrap_or_else(|| line.trim());
        if data.is_empty() || data == "[DONE]" {
            continue;
        }
        if let Ok(val) = serde_json::from_str::<Value>(data) {
            if val.get("id").and_then(Value::as_u64) == Some(expected_id) {
                return Ok(val);
            }
            if val.get("result").is_some() || val.get("error").is_some() {
                fallback = Some(val);
            }
        }
    }
    fallback.ok_or_else(|| "invalid JSON-RPC response from MCP endpoint".to_owned())
}

fn extract_tool_text(result: &Value) -> Option<String> {
    let items = result.get("content")?.as_array()?;
    let texts: Vec<&str> = items
        .iter()
        .filter_map(|item| item.get("text").and_then(Value::as_str))
        .collect();
    if texts.is_empty() {
        None
    } else {
        Some(texts.join("\n"))
    }
}

pub(crate) struct PollState {
    mcp: McpClient,
    in_flight: Mutex<HashSet<String>>,
    cursors: Mutex<Option<CursorStore>>,
    pub(crate) wake: Notify,
    cancel: Mutex<Option<CancellationToken>>,
}

impl Default for PollState {
    fn default() -> Self {
        Self {
            mcp: McpClient::new(),
            in_flight: Mutex::default(),
            cursors: Mutex::default(),
            wake: Notify::new(),
            cancel: Mutex::default(),
        }
    }
}

struct InFlightGuard {
    runtime: Arc<Runtime>,
    watcher_id: String,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        lock(&self.runtime.watchers.poll.in_flight).remove(&self.watcher_id);
    }
}

pub(crate) fn backoff_delay(base_poll_secs: u64, consecutive_errors: u32) -> Duration {
    let base = base_poll_secs.max(1);
    if consecutive_errors == 0 {
        return Duration::from_secs(base);
    }
    let shift = (consecutive_errors - 1).min(10);
    let secs = base
        .saturating_mul(1u64 << shift)
        .min(MAX_BACKOFF_SECS.max(base));
    Duration::from_secs(secs)
}

fn cursor_store_path(data_dir: &Path) -> PathBuf {
    data_dir.join("connectors").join("watcher-cursors.json")
}

fn read_cursor_store(path: &Path) -> CursorStore {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == ErrorKind::NotFound => return CursorStore::default(),
        Err(err) => {
            tracing::warn!(?err, "cannot read watcher cursor store; starting fresh");
            return CursorStore::default();
        }
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|err| {
        tracing::warn!(?err, "invalid watcher cursor store; starting fresh");
        CursorStore::default()
    })
}

fn write_cursor_store(path: &Path, store: &CursorStore) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "invalid watcher cursor store path".to_owned())?;
    if !parent.exists() {
        let mut builder = DirBuilder::new();
        builder.recursive(true).mode(0o700);
        builder
            .create(parent)
            .map_err(|err| format!("cannot create connectors directory: {err}"))?;
    }
    let tmp = path.with_extension(format!("json.tmp.{}", unique("wc")));
    let encoded = serde_json::to_vec_pretty(store)
        .map_err(|err| format!("cannot encode watcher cursors: {err}"))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|err| format!("cannot create temporary cursor file: {err}"))?;
    if let Err(err) = file.write_all(&encoded).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("cannot write watcher cursors: {err}"));
    }
    drop(file);
    fs::rename(&tmp, path).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        format!("cannot replace watcher cursors: {err}")
    })
}

pub(crate) fn parse_slack_ts(ts: &str) -> Option<(u64, u64)> {
    let trimmed = ts.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (secs_str, frac_str) = trimmed.split_once('.').unwrap_or((trimmed, ""));
    let secs = secs_str.parse::<u64>().ok()?;
    let mut micros = 0u64;
    let mut digits = 0u32;
    for b in frac_str.bytes().take(6) {
        if !b.is_ascii_digit() {
            return None;
        }
        micros = micros * 10 + u64::from(b - b'0');
        digits += 1;
    }
    for _ in digits..6 {
        micros *= 10;
    }
    Some((secs, micros))
}

pub(crate) fn compare_slack_ts(a: &str, b: &str) -> Ordering {
    match (parse_slack_ts(a), parse_slack_ts(b)) {
        (Some(pa), Some(pb)) => pa.cmp(&pb),
        (Some(_), None) => Ordering::Greater,
        (None, Some(_)) => Ordering::Less,
        (None, None) => a.cmp(b),
    }
}

fn now_slack_ts(clock: fn() -> i64) -> String {
    let ms = clock().max(0) as u64;
    let secs = ms / 1000;
    let micros = (ms % 1000) * 1000;
    format!("{secs}.{micros:06}")
}

fn format_after_date(after_unix_secs: u64) -> String {
    // Slack's `after:YYYY-MM-DD` search modifier is strictly exclusive of that date in the
    // workspace's local timezone. Subtracting 2 days guarantees messages sent near UTC midnight
    // in negative UTC offsets (e.g. UTC-12..UTC-1) are never dropped while the exact Unix-second
    // `after` parameter performs sub-day filtering.
    let date_secs = after_unix_secs.saturating_sub(2 * 86_400) as i64;
    DateTime::from_timestamp(date_secs, 0)
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "1970-01-01".to_owned())
}

/// Tokenizes a tool name into lowercase words, splitting on punctuation, camelCase,
/// acronym boundaries (`READDelete` -> `["read", "delete"]`), and stripping trailing digits
/// (`delete2` -> `"delete"`).
fn tokenize_tool_name(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut words = Vec::new();
    let mut current = String::new();
    let flush = |words: &mut Vec<String>, current: &mut String| {
        let trimmed = current.trim_end_matches(|c: char| c.is_ascii_digit());
        if !trimmed.is_empty() {
            words.push(trimmed.to_owned());
        }
        current.clear();
    };
    for (i, &ch) in chars.iter().enumerate() {
        if ch.is_ascii_alphanumeric() {
            let prev_lower = i > 0 && chars[i - 1].is_ascii_lowercase();
            let prev_upper = i > 0 && chars[i - 1].is_ascii_uppercase();
            let next_lower = i + 1 < chars.len() && chars[i + 1].is_ascii_lowercase();
            if ch.is_ascii_uppercase() && (prev_lower || (prev_upper && next_lower)) {
                flush(&mut words, &mut current);
            }
            current.push(ch.to_ascii_lowercase());
        } else {
            flush(&mut words, &mut current);
        }
    }
    flush(&mut words, &mut current);
    words
}

fn matches_forbidden_word(word: &str) -> bool {
    if FORBIDDEN_POLL_WORDS.contains(&word) {
        return true;
    }
    // Catch common inflections (e.g. `deletes`, `archives`, `closes`, `sends`, `updating`).
    if let Some(stem) = word.strip_suffix('s')
        && stem.len() >= 3
        && FORBIDDEN_POLL_WORDS.contains(&stem)
    {
        return true;
    }
    if let Some(stem) = word.strip_suffix("es")
        && stem.len() >= 3
        && FORBIDDEN_POLL_WORDS.contains(&stem)
    {
        return true;
    }
    if let Some(stem) = word.strip_suffix("ed")
        && stem.len() >= 3
        && (FORBIDDEN_POLL_WORDS.contains(&stem)
            || FORBIDDEN_POLL_WORDS.contains(&format!("{stem}e").as_str()))
    {
        return true;
    }
    if let Some(stem) = word.strip_suffix("ing")
        && stem.len() >= 3
        && (FORBIDDEN_POLL_WORDS.contains(&stem)
            || FORBIDDEN_POLL_WORDS.contains(&format!("{stem}e").as_str()))
    {
        return true;
    }
    false
}

pub(crate) fn is_safe_poll_tool(tool: &McpToolSpec, is_slack: bool) -> bool {
    if tool.local_name.is_empty() || tool.local_name == "slack_send_message_draft" {
        return false;
    }
    if tool.destructive_hint == Some(true) || tool.read_only_hint == Some(false) {
        return false;
    }
    let effective_slack = is_slack || policy::named_for_slack(&tool.local_name);
    if policy::rule(&tool.local_name, effective_slack) != Rule::On {
        return false;
    }
    let words = tokenize_tool_name(&tool.local_name);
    if words.is_empty() {
        return false;
    }
    if words.iter().any(|w| matches_forbidden_word(w)) {
        return false;
    }
    if FORBIDDEN_LEADING_VERBS.contains(&words[0].as_str()) {
        return false;
    }
    // Require an explicit read/query verb (not just a bare noun like `email` or `issue`).
    // Allow prefixing with 1-2 namespace tokens (e.g. `slack_read_channel`, `inbox_list_threads`,
    // `meta_get_instagram_comments`).
    words
        .iter()
        .take(3)
        .any(|w| EXPLICIT_READ_VERBS.contains(&w.as_str()))
}

fn score_generic_poll_tool(tool: &McpToolSpec, is_slack: bool) -> Option<i32> {
    if !is_safe_poll_tool(tool, is_slack) {
        return None;
    }
    if !tool.required_fields().is_empty() {
        return None;
    }
    let words = tokenize_tool_name(&tool.local_name);
    // Only exclude static metadata tools when the primary (last) noun is static config/metadata
    // so feeds like `get_user_notifications`, `list_project_issues`, `list_webhook_deliveries`
    // remain discoverable.
    if words
        .last()
        .is_some_and(|last| STATIC_TARGET_NOUNS.contains(&last.as_str()))
    {
        return None;
    }

    let mut score = 0i32;
    let has_any = |candidates: &[&str]| words.iter().any(|w| candidates.contains(&w.as_str()));
    if has_any(&[
        "received",
        "inbox",
        "notification",
        "notifications",
        "alert",
        "alerts",
        "finding",
        "findings",
    ]) {
        score += 100;
    }
    if has_any(&[
        "message",
        "messages",
        "thread",
        "threads",
        "conversation",
        "conversations",
        "email",
        "emails",
        "mention",
        "mentions",
        "comment",
        "comments",
    ]) {
        score += 80;
    }
    if has_any(&[
        "issue",
        "issues",
        "pull",
        "pulls",
        "pr",
        "prs",
        "ticket",
        "tickets",
        "task",
        "tasks",
        "event",
        "events",
        "lead",
        "leads",
        "incident",
        "incidents",
        "error",
        "errors",
    ]) {
        score += 60;
    }
    if has_any(&[
        "activity",
        "execution",
        "executions",
        "delivery",
        "deliveries",
        "bounce",
        "bounces",
        "complaint",
        "complaints",
        "post",
        "posts",
        "reply",
        "replies",
        "log",
        "logs",
        "item",
        "items",
        "record",
        "records",
    ]) {
        score += 40;
    }
    if matches!(
        words.first().map(String::as_str),
        Some("list" | "get" | "fetch" | "read")
    ) {
        score += 20;
    }
    if let Some(props) = tool
        .input_schema
        .get("properties")
        .and_then(Value::as_object)
        && [
            "limit",
            "page_size",
            "per_page",
            "max_results",
            "count",
            "pageSize",
            "maxResults",
        ]
        .iter()
        .any(|k| props.contains_key(*k))
    {
        score += 10;
    }
    Some(score)
}

pub(crate) fn select_generic_poll_tools<'a>(
    tools: &'a [McpToolSpec],
    pinned_tool: Option<&str>,
    is_slack: bool,
) -> Result<Vec<&'a McpToolSpec>, String> {
    if let Some(pinned) = pinned_tool {
        let wanted = pinned.trim();
        let found = tools
            .iter()
            .find(|t| t.local_name.eq_ignore_ascii_case(wanted) || t.wire_name == wanted)
            .ok_or_else(|| format!("configured poll tool {wanted:?} not found on MCP endpoint"))?;
        if !is_safe_poll_tool(found, is_slack) {
            return Err(format!(
                "configured poll tool {:?} is not a safe read-only tool",
                found.local_name
            ));
        }
        return Ok(vec![found]);
    }

    let mut ranked: Vec<(i32, &McpToolSpec)> = tools
        .iter()
        .filter_map(|t| Some((score_generic_poll_tool(t, is_slack)?, t)))
        .collect();
    ranked.sort_by(|(sa, ta), (sb, tb)| sb.cmp(sa).then_with(|| ta.local_name.cmp(&tb.local_name)));

    let high: Vec<&McpToolSpec> = ranked
        .iter()
        .filter(|(score, _)| *score >= 40)
        .take(MAX_GENERIC_TOOLS_PER_POLL)
        .map(|(_, t)| *t)
        .collect();
    if !high.is_empty() {
        return Ok(high);
    }
    if let Some((_, top)) = ranked.first() {
        return Ok(vec![*top]);
    }
    Err("no safe read-only pollable tools discovered on MCP endpoint".to_owned())
}

fn synthesize_generic_tool_args(tool: &McpToolSpec) -> Value {
    let mut args = Map::new();
    let Some(props) = tool
        .input_schema
        .get("properties")
        .and_then(Value::as_object)
    else {
        return Value::Object(args);
    };
    for key in [
        "limit",
        "page_size",
        "per_page",
        "max_results",
        "pageSize",
        "maxResults",
        "count",
    ] {
        let Some(prop) = props.get(key).and_then(Value::as_object) else {
            continue;
        };
        let is_numeric = prop
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|t| t == "integer" || t == "number");
        if !is_numeric {
            continue;
        }
        let max_allowed = prop
            .get("maximum")
            .and_then(Value::as_u64)
            .unwrap_or(GENERIC_LIMIT_VALUE);
        if max_allowed == 0 {
            continue;
        }
        let min_allowed = prop
            .get("minimum")
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .min(max_allowed);
        let value = GENERIC_LIMIT_VALUE.clamp(min_allowed, max_allowed);
        args.insert(key.to_owned(), json!(value));
        break;
    }
    Value::Object(args)
}

pub(crate) fn extract_generic_items(value: &Value) -> Vec<Value> {
    extract_generic_items_depth(value, 0)
}

fn is_empty_result_string(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower == "[]"
        || lower == "{}"
        || lower.contains("no results found")
        || lower.contains("no items found")
        || lower.contains("no messages found")
        || lower.contains("no records found")
}

fn is_empty_status_wrapper(map: &Map<String, Value>) -> bool {
    let has_empty_count = map
        .get("count")
        .or_else(|| map.get("total"))
        .and_then(Value::as_u64)
        == Some(0);
    let only_metadata = map.keys().all(|k| {
        matches!(
            k.as_str(),
            "status"
                | "ok"
                | "count"
                | "total"
                | "has_more"
                | "hasMore"
                | "next_cursor"
                | "nextCursor"
                | "pagination_info"
        )
    });
    has_empty_count && only_metadata
}

fn extract_generic_items_depth(value: &Value, depth: u8) -> Vec<Value> {
    if depth > 4 {
        return Vec::new();
    }
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => Vec::new(),
        Value::String(s) => {
            if is_empty_result_string(s) {
                return Vec::new();
            }
            let trimmed = s.trim();
            if let Ok(parsed) = serde_json::from_str::<Value>(trimmed) {
                return extract_generic_items_depth(&parsed, depth + 1);
            }
            vec![json!({ "text": trimmed })]
        }
        Value::Array(arr) => arr.iter().filter(|v| !v.is_null()).cloned().collect(),
        Value::Object(map) => {
            if map.is_empty() || is_empty_status_wrapper(map) {
                return Vec::new();
            }
            for key in ARRAY_CONTAINER_KEYS {
                if let Some(found) = map.get(*key) {
                    if let Some(arr) = found.as_array() {
                        return arr.iter().filter(|v| !v.is_null()).cloned().collect();
                    }
                    if found.is_string() || found.is_object() {
                        return extract_generic_items_depth(found, depth + 1);
                    }
                }
            }
            if let Some(result) = map.get("result") {
                return extract_generic_items_depth(result, depth + 1);
            }
            if let Some(arr) = map.values().find_map(|v| {
                let arr = v.as_array()?;
                arr.iter().any(Value::is_object).then_some(arr)
            }) {
                return arr.iter().filter(|v| !v.is_null()).cloned().collect();
            }
            vec![value.clone()]
        }
    }
}

fn scalar_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn short_sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(16);
    for byte in &digest[..8] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

pub(crate) fn generic_item_key(tool_name: &str, item: &Value) -> (String, Option<String>) {
    if let Some(obj) = item.as_object() {
        let mut id = None;
        for key in ITEM_ID_KEYS {
            if let Some(val) = obj.get(*key).and_then(scalar_string) {
                id = Some(val);
                break;
            }
        }
        if let Some(id_val) = id {
            let revision = ITEM_REVISION_KEYS
                .iter()
                .find_map(|k| obj.get(*k).and_then(scalar_string))
                .filter(|rev| rev != &id_val);
            let dedupe = match revision {
                Some(rev) => format!("{tool_name}:{id_val}@{rev}"),
                None => format!("{tool_name}:{id_val}"),
            };
            return (dedupe, Some(id_val));
        }
    }
    let hex = short_sha256(item.to_string().as_bytes());
    (format!("{tool_name}:sha:{hex}"), None)
}

pub(crate) fn build_generic_event_payload(
    connector: &str,
    tool_name: &str,
    item_id: Option<&str>,
    item: Value,
) -> Value {
    let mut event = Map::new();
    event.insert("type".to_owned(), Value::String("mcp_item".to_owned()));
    if let Some(id) = item_id {
        event.insert("id".to_owned(), Value::String(id.to_owned()));
    }
    event.insert("connector".to_owned(), Value::String(connector.to_owned()));
    event.insert("tool".to_owned(), Value::String(tool_name.to_owned()));
    event.insert("item".to_owned(), item);
    json!({
        "source": "mcp_poll",
        "connector": connector,
        "tool": tool_name,
        "event": Value::Object(event),
    })
}

fn is_valid_slack_user_id(raw: &str) -> bool {
    let s = raw.trim();
    s.len() >= 5
        && (s.starts_with('U') || s.starts_with('W'))
        && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

pub(crate) fn is_bot_message(msg: &SlackMessage) -> bool {
    msg.is_bot
        || msg.user.trim().is_empty()
        || msg.user.starts_with('B')
        || msg.user.eq_ignore_ascii_case("USLACKBOT")
}

pub(crate) fn mentions_user(text: &str, owner_user_id: &str) -> bool {
    if owner_user_id.is_empty() {
        return false;
    }
    let needle = format!("<@{owner_user_id}");
    let mut rest = text;
    while let Some(pos) = rest.find(&needle) {
        let after = &rest[pos + needle.len()..];
        if after.starts_with('>') || after.starts_with('|') {
            return true;
        }
        rest = after;
    }
    false
}

pub(crate) fn parse_owner_user_id(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => extract_user_id_from_text(text),
        Value::Object(map) => {
            for key in ["user_id", "id"] {
                if let Some(id) = map.get(key).and_then(Value::as_str)
                    && is_valid_slack_user_id(id)
                {
                    return Some(id.trim().to_owned());
                }
            }
            if let Some(user) = map.get("user")
                && let Some(id) = parse_owner_user_id(user)
            {
                return Some(id);
            }
            if let Some(result) = map.get("result")
                && let Some(id) = parse_owner_user_id(result)
            {
                return Some(id);
            }
            None
        }
        _ => None,
    }
}

fn extract_user_id_from_text(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        for prefix in ["User ID:", "user_id:", "ID:"] {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                let candidate = rest
                    .trim()
                    .trim_matches(|c| matches!(c, '`' | '"' | '\'' | ',' | ';'));
                let token = candidate.split_whitespace().next().unwrap_or("");
                if is_valid_slack_user_id(token) {
                    return Some(token.to_owned());
                }
            }
        }
    }
    extract_owner_id_from_description(text)
}

fn extract_owner_id_from_description(text: &str) -> Option<String> {
    let marker = "user_id is ";
    let pos = text.find(marker)?;
    let rest = &text[pos + marker.len()..];
    let token = rest
        .split(|c: char| !c.is_ascii_alphanumeric())
        .next()
        .unwrap_or("");
    is_valid_slack_user_id(token).then(|| token.to_owned())
}

fn extract_next_cursor(pagination_info: &str) -> Option<String> {
    let lower = pagination_info.to_ascii_lowercase();
    if lower.contains("no more pages")
        || lower.contains("end of results")
        || lower.contains("no more messages")
    {
        return None;
    }
    let idx = lower.find("cursor")?;
    let tail = &pagination_info[idx + "cursor".len()..];
    for delim in ['`', '"'] {
        if let Some(start) = tail.find(delim) {
            let after = &tail[start + 1..];
            if let Some(end) = after.find(delim) {
                let cursor = after[..end].trim();
                if !cursor.is_empty() {
                    return Some(cursor.to_owned());
                }
            }
        }
    }
    None
}

fn extract_parenthesized_id(line: &str) -> Option<String> {
    let marker = "(ID:";
    let pos = line.rfind(marker)?;
    let rest = &line[pos + marker.len()..];
    let end = rest.find(')')?;
    let id = rest[..end].trim();
    (!id.is_empty()).then(|| id.to_owned())
}

fn extract_thread_ts_from_permalink(line: &str) -> Option<String> {
    let pos = line.find("thread_ts=")?;
    let rest = &line[pos + "thread_ts=".len()..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(rest.len());
    let candidate = &rest[..end];
    parse_slack_ts(candidate).map(|_| candidate.to_owned())
}

pub(crate) fn parse_search_response(
    value: &Value,
    default_channel_type: &str,
) -> (Vec<SlackMessage>, Option<String>) {
    if let Some(obj) = value.as_object() {
        let next_cursor = obj
            .get("next_cursor")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                obj.get("pagination_info")
                    .and_then(Value::as_str)
                    .and_then(extract_next_cursor)
            });

        if let Some(markdown) = obj.get("results").and_then(Value::as_str) {
            let msgs = parse_search_markdown(markdown, default_channel_type);
            let cursor = next_cursor.or_else(|| extract_next_cursor(markdown));
            return (msgs, cursor);
        }
        for key in ["messages", "matches", "results"] {
            if let Some(arr) = obj.get(key).and_then(Value::as_array) {
                let msgs = arr
                    .iter()
                    .filter_map(|item| parse_json_message(item, default_channel_type))
                    .collect();
                return (msgs, next_cursor);
            }
        }
        if let Some(result) = obj.get("result") {
            return parse_search_response(result, default_channel_type);
        }
    }
    if let Some(arr) = value.as_array() {
        let msgs = arr
            .iter()
            .filter_map(|item| parse_json_message(item, default_channel_type))
            .collect();
        return (msgs, None);
    }
    if let Some(markdown) = value.as_str() {
        return (
            parse_search_markdown(markdown, default_channel_type),
            extract_next_cursor(markdown),
        );
    }
    (Vec::new(), None)
}

fn parse_search_markdown(markdown: &str, default_channel_type: &str) -> Vec<SlackMessage> {
    let mut out = Vec::new();
    let mut blocks = markdown.split("### Result ");
    let _ = blocks.next();
    for block in blocks {
        let mut channel = String::new();
        let mut channel_name = String::new();
        let mut channel_type = default_channel_type.to_owned();
        let mut user = String::new();
        let mut user_name = String::new();
        let mut ts = String::new();
        let mut thread_ts = None;
        let mut text_lines: Vec<String> = Vec::new();
        let mut in_text = false;
        let mut is_bot = false;

        for raw_line in block.lines() {
            let line = raw_line.trim_end();
            if in_text {
                let trimmed = line.trim();
                if trimmed == "---" {
                    break;
                }
                if let Some(quoted) = line.strip_prefix("> ") {
                    text_lines.push(quoted.to_owned());
                } else if let Some(quoted) = line.strip_prefix('>') {
                    text_lines.push(quoted.trim_start().to_owned());
                } else if !trimmed.is_empty() {
                    text_lines.push(trimmed.to_owned());
                }
                continue;
            }
            if let Some(rest) = line.strip_prefix("Channel:") {
                if let Some(id) = extract_parenthesized_id(rest) {
                    channel = id;
                }
                let name = rest.split("(ID:").next().unwrap_or("").trim().to_owned();
                if name.eq_ignore_ascii_case("DM") || channel.starts_with('D') {
                    channel_type = "im".to_owned();
                } else if name.to_ascii_lowercase().starts_with("group dm")
                    || name.starts_with("mpdm-")
                {
                    channel_type = "mpim".to_owned();
                }
                channel_name = name;
            } else if let Some(rest) = line.strip_prefix("From:") {
                if let Some(id) = extract_parenthesized_id(rest) {
                    user = id;
                }
                let lower = rest.to_ascii_lowercase();
                if lower.contains("(bot)")
                    || lower.contains("[bot]")
                    || lower.contains("bot_id:")
                    || lower.contains("app_id:")
                {
                    is_bot = true;
                }
                let before_id = rest.split("(ID:").next().unwrap_or("").trim();
                let clean_name = before_id.split('<').next().unwrap_or(before_id).trim();
                user_name = clean_name.to_owned();
            } else if let Some(rest) = line.strip_prefix("Message_ts:") {
                ts = rest.trim().to_owned();
            } else if let Some(rest) = line.strip_prefix("Thread_ts:") {
                let candidate = rest.trim();
                if parse_slack_ts(candidate).is_some() {
                    thread_ts = Some(candidate.to_owned());
                }
            } else if let Some(rest) = line.strip_prefix("Permalink:") {
                if thread_ts.is_none() {
                    thread_ts = extract_thread_ts_from_permalink(rest);
                }
            } else if line.trim_start().starts_with("Text:") {
                in_text = true;
                if let Some(inline) = line.trim_start().strip_prefix("Text:") {
                    let inline = inline.trim();
                    if !inline.is_empty() {
                        text_lines.push(inline.trim_start_matches('>').trim_start().to_owned());
                    }
                }
            }
        }

        if channel.is_empty() || parse_slack_ts(&ts).is_none() {
            continue;
        }
        out.push(SlackMessage {
            channel,
            channel_name,
            channel_type,
            user,
            user_name,
            ts,
            thread_ts,
            text: text_lines.join("\n").trim().to_owned(),
            is_bot,
        });
    }
    out
}

fn parse_json_message(item: &Value, default_channel_type: &str) -> Option<SlackMessage> {
    let obj = item.as_object()?;
    let channel = obj
        .get("channel")
        .and_then(|c| c.as_str().or_else(|| c.get("id").and_then(Value::as_str)))
        .or_else(|| obj.get("channel_id").and_then(Value::as_str))?
        .trim()
        .to_owned();
    let ts = obj
        .get("ts")
        .or_else(|| obj.get("message_ts"))
        .and_then(Value::as_str)?
        .trim()
        .to_owned();
    parse_slack_ts(&ts)?;
    let channel_name = obj
        .get("channel_name")
        .and_then(Value::as_str)
        .or_else(|| {
            obj.get("channel")
                .and_then(|c| c.get("name"))
                .and_then(Value::as_str)
        })
        .unwrap_or_default()
        .to_owned();
    let mut channel_type = obj
        .get("channel_type")
        .and_then(Value::as_str)
        .unwrap_or(default_channel_type)
        .to_owned();
    if channel.starts_with('D') {
        channel_type = "im".to_owned();
    }
    let user = obj
        .get("user")
        .or_else(|| obj.get("user_id"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    let user_name = obj
        .get("user_name")
        .or_else(|| obj.get("username"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    let thread_ts = obj
        .get("thread_ts")
        .and_then(Value::as_str)
        .filter(|s| parse_slack_ts(s).is_some())
        .map(str::to_owned);
    let text = obj
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    let subtype = obj.get("subtype").and_then(Value::as_str).unwrap_or("");
    let is_bot = obj.get("is_bot").and_then(Value::as_bool).unwrap_or(false)
        || obj
            .get("bot_id")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty())
        || subtype == "bot_message";
    Some(SlackMessage {
        channel,
        channel_name,
        channel_type,
        user,
        user_name,
        ts,
        thread_ts,
        text,
        is_bot,
    })
}

fn parse_user_channels(value: &Value) -> (Vec<SlackChannel>, Option<String>) {
    if let Some(obj) = value.as_object() {
        let next_cursor = obj
            .get("next_cursor")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                obj.get("pagination_info")
                    .and_then(Value::as_str)
                    .and_then(extract_next_cursor)
            });
        if let Some(arr) = obj.get("channels").and_then(Value::as_array) {
            let channels = arr
                .iter()
                .filter_map(|ch| {
                    let id = ch.get("id").and_then(Value::as_str)?.trim().to_owned();
                    let name = ch
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    let explicit_type = ch
                        .get("type")
                        .and_then(Value::as_str)
                        .map(|t| t.trim().to_ascii_lowercase());
                    let name_lower = name.trim().trim_start_matches('#').to_ascii_lowercase();
                    let channel_type = if ch.get("is_im").and_then(Value::as_bool).unwrap_or(false)
                        || matches!(explicit_type.as_deref(), Some("im" | "dm"))
                        || id.starts_with('D')
                    {
                        "im".to_owned()
                    } else if ch.get("is_mpim").and_then(Value::as_bool).unwrap_or(false)
                        || matches!(explicit_type.as_deref(), Some("mpim" | "group_dm"))
                        || name_lower.starts_with("mpdm-")
                    {
                        "mpim".to_owned()
                    } else if ch
                        .get("is_channel")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                        || ch
                            .get("is_private")
                            .and_then(Value::as_bool)
                            .unwrap_or(false)
                        || ch.get("is_group").and_then(Value::as_bool).unwrap_or(false)
                        || id.starts_with('C')
                    {
                        "channel".to_owned()
                    } else {
                        explicit_type.unwrap_or_else(|| "channel".to_owned())
                    };
                    let archived = ch
                        .get("is_archived")
                        .or_else(|| ch.get("archived"))
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    Some(SlackChannel {
                        id,
                        name,
                        channel_type,
                        archived,
                    })
                })
                .collect();
            return (channels, next_cursor);
        }
        if let Some(text) = obj.get("result").and_then(Value::as_str) {
            return (
                parse_user_channels_markdown(text),
                next_cursor.or_else(|| extract_next_cursor(text)),
            );
        }
    }
    if let Some(text) = value.as_str() {
        return (
            parse_user_channels_markdown(text),
            extract_next_cursor(text),
        );
    }
    (Vec::new(), None)
}

fn parse_user_channels_markdown(markdown: &str) -> Vec<SlackChannel> {
    let mut channels = Vec::new();
    let mut sections = markdown.split("### ");
    let _ = sections.next();
    for section in sections {
        let mut lines = section.lines();
        let name = lines.next().unwrap_or("").trim().to_owned();
        let mut id = String::new();
        let mut channel_type: Option<String> = None;
        let mut archived = false;
        for line in lines {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("- **ID:**") {
                id = rest.trim().to_owned();
            } else if let Some(rest) = trimmed.strip_prefix("- **Archived:**") {
                let lower = rest.trim().to_ascii_lowercase();
                archived = matches!(lower.as_str(), "yes" | "true");
            } else if let Some(rest) = trimmed.strip_prefix("- **Type:**") {
                let lower = rest.trim().to_ascii_lowercase();
                if lower.contains("group dm") || lower.contains("mpim") {
                    channel_type = Some("mpim".to_owned());
                } else if lower.contains("direct") || lower == "im" {
                    channel_type = Some("im".to_owned());
                } else if lower.contains("public")
                    || lower.contains("private")
                    || lower.contains("channel")
                {
                    channel_type = Some("channel".to_owned());
                } else if lower.contains("group") {
                    channel_type = Some("mpim".to_owned());
                }
            }
        }
        if !id.is_empty() {
            let name_lower = name.trim().trim_start_matches('#').to_ascii_lowercase();
            let resolved_type = channel_type.unwrap_or_else(|| {
                if id.starts_with('D') {
                    "im".to_owned()
                } else if name_lower.starts_with("mpdm-") || name_lower.starts_with("group dm") {
                    "mpim".to_owned()
                } else {
                    "channel".to_owned()
                }
            });
            channels.push(SlackChannel {
                id,
                name,
                channel_type: resolved_type,
                archived,
            });
        }
    }
    channels
}

fn parse_channel_history_with_cursor(
    value: &Value,
    channel_id: &str,
    channel_name: &str,
    channel_type: &str,
) -> (Vec<SlackMessage>, Option<String>) {
    if let Some(obj) = value.as_object() {
        let next_cursor = obj
            .get("next_cursor")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                obj.get("pagination_info")
                    .and_then(Value::as_str)
                    .and_then(extract_next_cursor)
            });
        if let Some(arr) = obj.get("messages").and_then(Value::as_array) {
            let msgs = arr
                .iter()
                .filter_map(|item| {
                    let mut m = item.clone();
                    if let Some(map) = m.as_object_mut() {
                        map.entry("channel").or_insert_with(|| json!(channel_id));
                        if !channel_name.is_empty() {
                            map.entry("channel_name")
                                .or_insert_with(|| json!(channel_name));
                        }
                        map.entry("channel_type")
                            .or_insert_with(|| json!(channel_type));
                    }
                    parse_json_message(&m, channel_type)
                })
                .collect();
            return (msgs, next_cursor);
        }
        if let Some(text) = obj.get("messages").and_then(Value::as_str) {
            return (
                parse_channel_history_markdown(text, channel_id, channel_name, channel_type),
                next_cursor.or_else(|| extract_next_cursor(text)),
            );
        }
        if let Some(result) = obj.get("result") {
            let (msgs, inner_cursor) =
                parse_channel_history_with_cursor(result, channel_id, channel_name, channel_type);
            return (msgs, next_cursor.or(inner_cursor));
        }
    }
    if let Some(text) = value.as_str() {
        return (
            parse_channel_history_markdown(text, channel_id, channel_name, channel_type),
            extract_next_cursor(text),
        );
    }
    (Vec::new(), None)
}

fn extract_channel_name_from_history_header(header: &str) -> Option<String> {
    for line in header.lines() {
        if let Some(rest) = line.trim().strip_prefix("Channel:") {
            let name = rest.split('(').next().unwrap_or("").trim();
            if !name.is_empty() {
                return Some(name.to_owned());
            }
        }
    }
    None
}

fn parse_channel_history_markdown(
    markdown: &str,
    channel_id: &str,
    channel_name: &str,
    channel_type: &str,
) -> Vec<SlackMessage> {
    let mut out = Vec::new();
    let mut blocks = markdown.split("=== Message from ");
    let preamble = blocks.next().unwrap_or("");
    let resolved_name = if channel_name.is_empty() {
        extract_channel_name_from_history_header(preamble).unwrap_or_default()
    } else {
        channel_name.to_owned()
    };
    for block in blocks {
        let mut lines = block.lines();
        let header = lines.next().unwrap_or("");
        let mut user = String::new();
        let mut user_name = String::new();
        let mut is_bot = false;
        if let Some(open) = header.rfind('(')
            && let Some(close) = header[open + 1..].find(')')
        {
            let inside = &header[open + 1..open + 1 + close];
            let first_token = inside.split(',').next().unwrap_or("").trim();
            user = first_token.to_owned();
            if inside.to_ascii_lowercase().contains("bot") {
                is_bot = true;
            }
            let before = header[..open].trim();
            user_name = before.split('<').next().unwrap_or(before).trim().to_owned();
        }
        let mut ts = String::new();
        let mut thread_ts = None;
        let mut text_lines = Vec::new();
        for line in lines {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("Message TS:") {
                ts = rest.trim().to_owned();
            } else if let Some(rest) = trimmed.strip_prefix("Thread TS:") {
                let candidate = rest.trim();
                if parse_slack_ts(candidate).is_some() {
                    thread_ts = Some(candidate.to_owned());
                }
            } else if let Some(quoted) = line.strip_prefix("> ") {
                text_lines.push(quoted.to_owned());
            } else if let Some(quoted) = line.strip_prefix('>') {
                text_lines.push(quoted.trim_start().to_owned());
            }
        }
        if parse_slack_ts(&ts).is_none() {
            continue;
        }
        out.push(SlackMessage {
            channel: channel_id.to_owned(),
            channel_name: resolved_name.clone(),
            channel_type: channel_type.to_owned(),
            user,
            user_name,
            ts,
            thread_ts,
            text: text_lines.join("\n").trim().to_owned(),
            is_bot,
        });
    }
    out
}

pub(crate) fn build_slack_event_payload(
    connector: &str,
    event_type: &str,
    msg: &SlackMessage,
) -> Value {
    let mut event = Map::new();
    event.insert("type".to_owned(), Value::String(event_type.to_owned()));
    event.insert("channel".to_owned(), Value::String(msg.channel.clone()));
    if !msg.channel_name.is_empty() {
        event.insert(
            "channel_name".to_owned(),
            Value::String(msg.channel_name.clone()),
        );
    }
    if !msg.channel_type.is_empty() {
        event.insert(
            "channel_type".to_owned(),
            Value::String(msg.channel_type.clone()),
        );
    }
    event.insert("user".to_owned(), Value::String(msg.user.clone()));
    if !msg.user_name.is_empty() {
        event.insert("user_name".to_owned(), Value::String(msg.user_name.clone()));
    }
    event.insert("ts".to_owned(), Value::String(msg.ts.clone()));
    if let Some(thread_ts) = &msg.thread_ts {
        event.insert("thread_ts".to_owned(), Value::String(thread_ts.clone()));
    }
    event.insert("text".to_owned(), Value::String(msg.text.clone()));
    json!({
        "source": "mcp_poll",
        "connector": connector,
        "event": Value::Object(event),
    })
}

fn normalize_endpoint(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    without_scheme.trim_end_matches('/').to_ascii_lowercase()
}

fn find_server<'a>(wanted: &str, servers: &'a [Server]) -> Option<&'a Server> {
    let norm = normalize_endpoint(wanted);
    servers
        .iter()
        .find(|s| s.id.eq_ignore_ascii_case(wanted))
        .or_else(|| servers.iter().find(|s| s.name.eq_ignore_ascii_case(wanted)))
        .or_else(|| {
            (!norm.is_empty()).then(|| {
                servers
                    .iter()
                    .find(|s| !s.endpoint.is_empty() && normalize_endpoint(&s.endpoint) == norm)
            })?
        })
}

fn resolve_poll_target(
    watcher: &Watcher,
    connectors: &mh_protocol::connectors::State,
) -> TargetResolution {
    let raw = watcher.connector.trim();
    if raw.is_empty() || raw.starts_with('/') {
        return TargetResolution::NotPollable;
    }

    let is_url = raw.starts_with("http://") || raw.starts_with("https://");
    let (candidate, pinned_tool) = if is_url {
        match raw.split_once('#') {
            Some((base, frag)) if !frag.trim().is_empty() => {
                (base.trim(), Some(frag.trim().to_owned()))
            }
            _ => (raw, None),
        }
    } else if let Some(server) = find_server(raw, &connectors.servers) {
        return gateway_resolution(connectors, server.clone(), None);
    } else if let Some((prefix, tool)) = raw.split_once(':')
        && !tool.trim().is_empty()
        && !tool.starts_with('#')
        && !tool.starts_with('/')
    {
        if let Some(server) = find_server(prefix.trim(), &connectors.servers) {
            return gateway_resolution(connectors, server.clone(), Some(tool.trim().to_owned()));
        }
        return TargetResolution::NotPollable;
    } else {
        return TargetResolution::NotPollable;
    };

    // URL configured on watcher: prefer matching a registered gateway server first so OAuth,
    // token refresh, redaction and tool toggles are honored transparently.
    if let Some(server) = find_server(candidate, &connectors.servers) {
        return gateway_resolution(connectors, server.clone(), pinned_tool);
    }

    // Otherwise allow polling any valid direct HTTP(S) MCP endpoint configured in the watcher.
    let Ok(parsed) = reqwest::Url::parse(candidate) else {
        return TargetResolution::NotPollable;
    };
    let Some(host) = parsed.host_str() else {
        return TargetResolution::NotPollable;
    };
    let label = match parsed.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    };
    let identity_key = format!("url:{}", short_sha256(parsed.as_str().as_bytes()));
    TargetResolution::Ready(Box::new(PollTarget::Direct {
        endpoint_url: candidate.to_owned(),
        label,
        identity_key,
        pinned_tool,
    }))
}

fn gateway_resolution(
    connectors: &mh_protocol::connectors::State,
    server: Server,
    pinned_tool: Option<String>,
) -> TargetResolution {
    if connectors.status != GatewayStatus::Ready
        || connectors.gateway_url.is_empty()
        || !server.connected
        || !server.exposed
    {
        return TargetResolution::Disconnected;
    }
    TargetResolution::Ready(Box::new(PollTarget::Gateway {
        gateway_url: connectors.gateway_url.clone(),
        server,
        pinned_tool,
    }))
}

fn server_has_tool(server: &Server, tool_name: &str) -> bool {
    // If the server reported its tools list, verify the tool is enabled and not blocked.
    // If tools list is empty (e.g. minimal mock server state), allow trying the tool.
    server.tools.is_empty()
        || server
            .tools
            .iter()
            .any(|t| t.name == tool_name && t.enabled && !t.blocked)
}

fn target_has_slack_tool(
    target: &PollTarget,
    discovered: Option<&[McpToolSpec]>,
    tool_name: &str,
) -> bool {
    if let Some(tools) = discovered
        && !tools.is_empty()
    {
        return tools.iter().any(|t| t.local_name == tool_name);
    }
    match target {
        PollTarget::Gateway { server, .. } => server_has_tool(server, tool_name),
        PollTarget::Direct { .. } => true,
    }
}

fn is_slack_target(watcher: &Watcher, target: &PollTarget) -> bool {
    if watcher.source == WatcherSource::Slack {
        return true;
    }
    match target {
        PollTarget::Gateway { server, .. } => {
            server.endpoint.to_ascii_lowercase().contains("slack.com")
                || server
                    .tools
                    .iter()
                    .any(|t| t.enabled && !t.blocked && policy::named_for_slack(&t.name))
        }
        PollTarget::Direct { endpoint_url, .. } => {
            endpoint_url.to_ascii_lowercase().contains("slack.com")
        }
    }
}

struct ScheduleEntry {
    next_due: Instant,
    consecutive_errors: u32,
    disconnected: bool,
    waiting_for_change: bool,
    last_error: Option<String>,
}

impl Runtime {
    pub(crate) fn start_watcher_poller(self: &Arc<Self>) {
        let cancel = CancellationToken::new();
        {
            let mut slot = lock(&self.watchers.poll.cancel);
            if let Some(prev) = slot.replace(cancel.clone()) {
                prev.cancel();
            }
        }
        let runtime = self.clone();
        self.host.spawn(async move {
            runtime.run_watcher_poller(cancel).await;
        });
    }

    pub(crate) fn stop_watcher_poller(&self) {
        if let Some(cancel) = lock(&self.watchers.poll.cancel).take() {
            cancel.cancel();
        }
        self.watchers.poll.wake.notify_waiters();
    }

    pub(crate) fn notify_watcher_poller(&self) {
        self.watchers.poll.wake.notify_one();
    }

    pub(crate) fn remove_watcher_cursor(&self, id: &str) {
        let path = cursor_store_path(&self.host.ctx.data_dir);
        let mut cache = lock(&self.watchers.poll.cursors);
        let store = cache.get_or_insert_with(|| read_cursor_store(&path));
        if store.watchers.remove(id).is_some()
            && let Err(err) = write_cursor_store(&path, store)
        {
            tracing::warn!(watcher = %id, %err, "failed to remove watcher cursor");
        }
    }

    fn load_cursor(&self, id: &str) -> Option<WatcherCursor> {
        let path = cursor_store_path(&self.host.ctx.data_dir);
        let mut cache = lock(&self.watchers.poll.cursors);
        let store = cache.get_or_insert_with(|| read_cursor_store(&path));
        store.watchers.get(id).cloned()
    }

    fn save_cursor(&self, id: &str, cursor: WatcherCursor) -> Result<(), String> {
        if !lock(&self.watchers.records).contains_key(id) {
            return Ok(());
        }
        let path = cursor_store_path(&self.host.ctx.data_dir);
        let mut cache = lock(&self.watchers.poll.cursors);
        let store = cache.get_or_insert_with(|| read_cursor_store(&path));
        store.watchers.insert(id.to_owned(), cursor);
        write_cursor_store(&path, store)
    }

    async fn run_watcher_poller(self: Arc<Self>, cancel: CancellationToken) {
        let mut events = self.host.ctx.hub.subscribe();
        let (done_tx, mut done_rx) = mpsc::unbounded_channel::<(String, u64, PollOutcome)>();
        let mut schedules: HashMap<String, ScheduleEntry> = HashMap::new();
        let mut workers: JoinSet<()> = JoinSet::new();

        loop {
            while workers.try_join_next().is_some() {}
            while let Ok((id, poll_secs, outcome)) = done_rx.try_recv() {
                apply_poll_outcome(&mut schedules, &id, poll_secs, outcome);
            }

            let watchers = self.snapshot_pollable_watchers();
            let active_ids: HashSet<String> = watchers.iter().map(|w| w.id.clone()).collect();
            schedules.retain(|id, _| active_ids.contains(id));

            let now = Instant::now();
            let mut earliest: Option<Instant> = None;

            for watcher in watchers {
                let poll_secs = watcher.poll_secs.max(1);
                let entry = schedules
                    .entry(watcher.id.clone())
                    .or_insert_with(|| ScheduleEntry {
                        next_due: now,
                        consecutive_errors: 0,
                        disconnected: false,
                        waiting_for_change: false,
                        last_error: None,
                    });
                if entry.waiting_for_change {
                    continue;
                }
                if entry.consecutive_errors == 0 {
                    let max_due = now + Duration::from_secs(poll_secs);
                    if entry.next_due > max_due {
                        entry.next_due = max_due;
                    }
                }
                let is_busy = lock(&self.watchers.poll.in_flight).contains(&watcher.id);
                if is_busy {
                    continue;
                }
                if entry.next_due <= now {
                    entry.next_due = now + Duration::from_secs(poll_secs);
                    let rt = self.clone();
                    let tx = done_tx.clone();
                    let id = watcher.id.clone();
                    workers.spawn(async move {
                        let outcome = rt.poll_watcher_once(&id).await;
                        let _ = tx.send((id, poll_secs, outcome));
                    });
                } else {
                    earliest = Some(earliest.map_or(entry.next_due, |cur| cur.min(entry.next_due)));
                }
            }

            let wait = async {
                match earliest {
                    Some(deadline) => tokio::time::sleep_until(deadline.into()).await,
                    None => std::future::pending::<()>().await,
                }
            };

            tokio::select! {
                () = cancel.cancelled() => break,
                Some((id, poll_secs, outcome)) = done_rx.recv() => {
                    apply_poll_outcome(&mut schedules, &id, poll_secs, outcome);
                }
                () = self.watchers.poll.wake.notified() => {
                    self.watchers.poll.mcp.clear_tool_cache();
                    let now = Instant::now();
                    for entry in schedules.values_mut() {
                        if entry.waiting_for_change {
                            entry.waiting_for_change = false;
                            entry.next_due = now;
                        }
                    }
                }
                recv = events.recv() => {
                    match recv {
                        Ok(ev) => {
                            let server_changed = matches!(
                                &ev.1,
                                AnyEvent::Connectors(
                                    mh_protocol::connectors::Event::ServerUpserted(_)
                                        | mh_protocol::connectors::Event::ServerRemoved { .. }
                                        | mh_protocol::connectors::Event::Gateway { .. }
                                )
                            );
                            if server_changed {
                                self.watchers.poll.mcp.clear_tool_cache();
                            }
                            let wake_disconnected = matches!(
                                &ev.1,
                                AnyEvent::Connectors(
                                    mh_protocol::connectors::Event::Gateway {
                                        status: GatewayStatus::Ready,
                                        ..
                                    }
                                )
                            ) || matches!(
                                &ev.1,
                                AnyEvent::Connectors(
                                    mh_protocol::connectors::Event::ServerUpserted(server)
                                ) if server.connected && server.exposed
                            );
                            let wake_changed = wake_disconnected
                                || matches!(
                                    &ev.1,
                                    AnyEvent::Connectors(
                                        mh_protocol::connectors::Event::ServerUpserted(_)
                                            | mh_protocol::connectors::Event::WatcherUpserted(_)
                                    )
                                );
                            if wake_changed {
                                let now = Instant::now();
                                for entry in schedules.values_mut() {
                                    if (wake_disconnected && entry.disconnected)
                                        || entry.waiting_for_change
                                    {
                                        entry.waiting_for_change = false;
                                        entry.next_due = now;
                                    }
                                }
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            self.watchers.poll.mcp.clear_tool_cache();
                        }
                    }
                }
                () = wait => {}
            }
        }

        workers.abort_all();
        while workers.join_next().await.is_some() {}
    }

    fn snapshot_pollable_watchers(&self) -> Vec<Watcher> {
        let records = lock(&self.watchers.records);
        records
            .values()
            .filter(|r| {
                r.watcher.enabled
                    && r.watcher.poll_secs > 0
                    && !r.watcher.connector.trim().is_empty()
                    && !r.watcher.connector.trim().starts_with('/')
            })
            .map(|r| r.watcher.clone())
            .collect()
    }

    pub(crate) async fn poll_watcher_once(self: &Arc<Self>, id: &str) -> PollOutcome {
        {
            let mut in_flight = lock(&self.watchers.poll.in_flight);
            if !in_flight.insert(id.to_owned()) {
                return PollOutcome::SkippedInFlight;
            }
        }
        let _guard = InFlightGuard {
            runtime: self.clone(),
            watcher_id: id.to_owned(),
        };

        let Some(watcher) = lock(&self.watchers.records)
            .get(id)
            .map(|r| r.watcher.clone())
        else {
            return PollOutcome::SkippedNotPollable;
        };
        if !watcher.enabled {
            return PollOutcome::SkippedDisabled;
        }
        if watcher.poll_secs == 0 {
            return PollOutcome::SkippedNotPollable;
        }

        let connectors = self.host.ctx.hub.snapshot().connectors;
        let target = match resolve_poll_target(&watcher, &connectors) {
            TargetResolution::Ready(target) => target,
            TargetResolution::Disconnected => return PollOutcome::SkippedDisconnected,
            TargetResolution::NotPollable => return PollOutcome::SkippedNotPollable,
        };

        let is_slack = is_slack_target(&watcher, &target);
        let result = if is_slack && target.pinned_tool().is_none() {
            self.poll_slack_watcher(&watcher, &target).await
        } else {
            self.poll_generic_mcp_watcher(&watcher, &target, is_slack)
                .await
        };

        match result {
            Ok(outcome) => outcome,
            Err(err) => {
                self.watchers
                    .poll
                    .mcp
                    .invalidate_tool_cache(&target.cache_key());
                PollOutcome::Failed(err)
            }
        }
    }

    async fn poll_generic_mcp_watcher(
        self: &Arc<Self>,
        watcher: &Watcher,
        target: &PollTarget,
        is_slack: bool,
    ) -> Result<PollOutcome, String> {
        let tools = self.watchers.poll.mcp.list_tools(target).await?;
        let discovered_slack =
            is_slack || tools.iter().any(|t| policy::named_for_slack(&t.local_name));
        let selected = select_generic_poll_tools(&tools, target.pinned_tool(), discovered_slack)?;

        let mut cursor = self.load_cursor(&watcher.id);
        let cursor_key = target.cursor_key();
        let connector_changed = cursor.as_ref().is_some_and(|c| c.connector != cursor_key);
        let is_initial = cursor.is_none() || connector_changed;
        let now_ts = now_slack_ts(self.host.options.clock);

        let mut raw_items: Vec<(String, Option<String>, String, Value)> = Vec::new();
        let mut successes = 0usize;
        let mut failures = 0usize;
        let mut last_err = None;

        for tool in &selected {
            let args = synthesize_generic_tool_args(tool);
            match self
                .watchers
                .poll
                .mcp
                .call_read_only_tool(target, tool, discovered_slack, args)
                .await
            {
                Ok(reply) => {
                    successes += 1;
                    for item in extract_generic_items(&reply) {
                        let (dedupe_key, display_id) = generic_item_key(&tool.local_name, &item);
                        raw_items.push((dedupe_key, display_id, tool.local_name.clone(), item));
                    }
                }
                Err(err) => {
                    failures += 1;
                    tracing::debug!(
                        watcher = %watcher.id,
                        connector = %target.connector_label(),
                        tool = %tool.local_name,
                        reason = %err,
                        "generic MCP poll tool failed"
                    );
                    last_err = Some(err);
                }
            }
        }

        if successes == 0 || (is_initial && failures > 0) {
            return Err(last_err.unwrap_or_else(|| {
                format!(
                    "poll tools failed for connector {}",
                    target.connector_label()
                )
            }));
        }

        // First startup (or connector changed): seed seen set with current items without flooding
        // the triage pipeline with existing history.
        if is_initial {
            let mut initial = WatcherCursor {
                connector: cursor_key,
                owner_user_id: None,
                started_at_ts: now_ts.clone(),
                last_ts: now_ts.clone(),
                seen: Vec::new(),
            };
            for (dedupe_key, _, _, _) in raw_items {
                initial.remember_raw(dedupe_key);
            }
            self.save_cursor(&watcher.id, initial)?;
            return Ok(PollOutcome::Initialized {
                owner_user_id: None,
                cursor_ts: now_ts,
            });
        }

        let mut cursor = cursor.take().expect("cursor checked above");
        let mut cursor_dirty = false;
        if cursor.connector != cursor_key {
            cursor.connector = cursor_key;
            cursor_dirty = true;
        }

        let mut batch_keys: HashSet<String> = HashSet::new();
        let mut to_emit: Vec<(String, Option<String>, String, Value)> = Vec::new();
        let mut skipped_duplicates = 0usize;

        for (dedupe_key, display_id, tool_name, item) in raw_items {
            if cursor.check_and_touch_raw(&dedupe_key) || !batch_keys.insert(dedupe_key.clone()) {
                skipped_duplicates += 1;
                continue;
            }
            to_emit.push((dedupe_key, display_id, tool_name, item));
            if to_emit.len() >= MAX_MESSAGES_PER_POLL {
                break;
            }
        }

        let emitted = to_emit.len();
        if emitted > 0 {
            for (dedupe_key, _, _, _) in &to_emit {
                cursor.remember_raw(dedupe_key.clone());
            }
            cursor.last_ts = now_ts.clone();
            cursor_dirty = true;
        }

        let final_cursor_ts = cursor.last_ts.clone();
        if cursor_dirty {
            self.save_cursor(&watcher.id, cursor)?;
        }

        for (_, display_id, tool_name, item) in to_emit {
            let payload = build_generic_event_payload(
                target.connector_label(),
                &tool_name,
                display_id.as_deref(),
                item,
            );
            let _ = self.ingest_watcher_event(&watcher.id, payload, None);
        }

        Ok(PollOutcome::Polled {
            emitted,
            skipped_duplicates,
            cursor_ts: final_cursor_ts,
        })
    }

    async fn poll_slack_watcher(
        self: &Arc<Self>,
        watcher: &Watcher,
        target: &PollTarget,
    ) -> Result<PollOutcome, String> {
        // For direct Slack URLs, best-effort discover available tools so search-disabled fallback
        // and tool-description owner_id extraction work identically to gateway connectors.
        let discovered_direct = match target {
            PollTarget::Direct { .. } => self.watchers.poll.mcp.list_tools(target).await.ok(),
            PollTarget::Gateway { .. } => None,
        };
        let discovered = discovered_direct.as_deref();

        let mut cursor = self.load_cursor(&watcher.id);
        let cursor_key = target.cursor_key();
        let connector_changed = cursor
            .as_ref()
            .is_some_and(|c| !c.connector.is_empty() && c.connector != cursor_key);

        if cursor.is_none() || connector_changed {
            let owner_user_id = self.discover_slack_owner_id(target, discovered).await?;
            let now_ts = now_slack_ts(self.host.options.clock);
            let initial = WatcherCursor {
                connector: cursor_key,
                owner_user_id: Some(owner_user_id.clone()),
                started_at_ts: now_ts.clone(),
                last_ts: now_ts.clone(),
                seen: Vec::new(),
            };
            self.save_cursor(&watcher.id, initial)?;
            return Ok(PollOutcome::Initialized {
                owner_user_id: Some(owner_user_id),
                cursor_ts: now_ts,
            });
        }

        let mut cursor = cursor.take().expect("cursor checked above");
        let mut cursor_dirty = false;
        if cursor.connector != cursor_key {
            cursor.connector = cursor_key;
            cursor_dirty = true;
        }
        let owner_user_id = match cursor.owner_user_id.clone() {
            Some(id) if is_valid_slack_user_id(&id) => id,
            _ => {
                let id = self.discover_slack_owner_id(target, discovered).await?;
                cursor.owner_user_id = Some(id.clone());
                cursor_dirty = true;
                id
            }
        };

        let now_ts = now_slack_ts(self.host.options.clock);
        if parse_slack_ts(&cursor.started_at_ts).is_none() {
            cursor.started_at_ts = now_ts.clone();
            cursor_dirty = true;
        }
        if parse_slack_ts(&cursor.last_ts).is_none() {
            cursor.last_ts = cursor.started_at_ts.clone();
            cursor_dirty = true;
        }

        let (last_secs, _) = parse_slack_ts(&cursor.last_ts).unwrap_or((0, 0));
        let (started_secs, _) = parse_slack_ts(&cursor.started_at_ts).unwrap_or((0, 0));
        let after_secs = last_secs
            .saturating_sub(SEARCH_OVERLAP_SECS)
            .max(started_secs);

        let poll_plan = build_slack_poll_plan(watcher);
        if !poll_plan.dms && !poll_plan.mentions && !poll_plan.channels.is_active() {
            return Ok(PollOutcome::Polled {
                emitted: 0,
                skipped_duplicates: 0,
                cursor_ts: cursor.last_ts,
            });
        }

        let has_search =
            target_has_slack_tool(target, discovered, "slack_search_public_and_private");
        let has_list = target_has_slack_tool(target, discovered, "slack_list_user_channels");
        let has_read = target_has_slack_tool(target, discovered, "slack_read_channel");

        if !has_search && !(has_list && has_read) {
            return Err(format!(
                "Slack connector {} has no enabled search or channel-read tools",
                target.connector_label()
            ));
        }
        if poll_plan.mentions && !has_search && !poll_plan.dms && !poll_plan.channels.is_active() {
            return Err(format!(
                "Slack connector {} requires slack_search_public_and_private enabled to poll @mentions",
                target.connector_label()
            ));
        }

        // Fetch only the Slack event sources selected on this watcher deterministically via MCP.
        let mut candidates: Vec<(SlackMessage, CandidateKind)> = Vec::new();
        let mut accessible_channel_ids: HashSet<String> = HashSet::new();
        let mut search_truncated = false;
        let after_date = format_after_date(after_secs);
        let date_filter = Some(format!("after:{after_date}"));

        if poll_plan.dms {
            let (dms, dm_truncated) = if has_search {
                self.search_slack_messages(
                    target,
                    "im,mpim",
                    Vec::new(),
                    date_filter.clone(),
                    after_secs,
                    "im",
                )
                .await?
            } else {
                self.fallback_poll_slack_dms(target, &after_secs.to_string())
                    .await?
            };
            search_truncated |= dm_truncated;
            for msg in dms {
                candidates.push((msg, CandidateKind::Dm));
            }
        }

        if poll_plan.mentions {
            if has_search {
                let (mentions, mention_truncated) = self
                    .search_slack_messages(
                        target,
                        "public_channel,private_channel",
                        vec![format!("<@{owner_user_id}>")],
                        date_filter,
                        after_secs,
                        "channel",
                    )
                    .await?;
                search_truncated |= mention_truncated;
                for msg in mentions {
                    candidates.push((msg, CandidateKind::Mention));
                }
            } else {
                // Mentions cannot be polled without search; keep watermark from skipping ahead.
                search_truncated = true;
            }
        }

        match &poll_plan.channels {
            SlackChannelPlan::None => {}
            SlackChannelPlan::Explicit(selectors) => {
                if has_search {
                    for sel in selectors {
                        let channel_filter =
                            format!("{} after:{after_date}", sel.search_modifier());
                        let (channel_msgs, channel_truncated) = self
                            .search_slack_messages(
                                target,
                                "public_channel,private_channel",
                                Vec::new(),
                                Some(channel_filter),
                                after_secs,
                                "channel",
                            )
                            .await?;
                        search_truncated |= channel_truncated;
                        for msg in channel_msgs {
                            candidates.push((msg, CandidateKind::MonitoredChannel));
                        }
                    }
                } else {
                    let (channel_msgs, channel_truncated) = self
                        .fallback_poll_slack_channels(target, selectors, &after_secs.to_string())
                        .await?;
                    search_truncated |= channel_truncated;
                    for msg in channel_msgs {
                        candidates.push((msg, CandidateKind::MonitoredChannel));
                    }
                }
            }
            SlackChannelPlan::AllAccessible => {
                if !has_list || (!has_read && !has_search) {
                    return Err(format!(
                        "Slack connector {} requires slack_list_user_channels and slack_read_channel (or slack_search_public_and_private) enabled to poll all accessible channels",
                        target.connector_label()
                    ));
                }
                let (channel_msgs, ids, channel_truncated) = self
                    .poll_all_accessible_slack_channels(
                        target,
                        has_read,
                        &after_secs.to_string(),
                        after_secs,
                        &after_date,
                    )
                    .await?;
                accessible_channel_ids = ids;
                search_truncated |= channel_truncated;
                for msg in channel_msgs {
                    candidates.push((msg, CandidateKind::MonitoredChannel));
                }
            }
        }

        candidates.sort_by(|(a, ak), (b, bk)| {
            compare_slack_ts(&a.ts, &b.ts)
                .then_with(|| a.channel.cmp(&b.channel))
                .then_with(|| ak.cmp(bk))
        });

        let mut batch_keys: HashSet<String> = HashSet::new();
        let mut to_emit: Vec<(SlackMessage, Value)> = Vec::new();
        let mut skipped_duplicates = 0usize;

        for (msg, kind) in candidates {
            if compare_slack_ts(&msg.ts, &cursor.started_at_ts) != Ordering::Greater {
                continue;
            }
            if is_bot_message(&msg) {
                continue;
            }
            match kind {
                CandidateKind::Dm => {
                    if msg.user == owner_user_id {
                        continue;
                    }
                }
                CandidateKind::Mention => {
                    if msg.user == owner_user_id || !mentions_user(&msg.text, &owner_user_id) {
                        continue;
                    }
                }
                CandidateKind::MonitoredChannel => {
                    // Monitored channels emit human messages including owner posts (e.g. testing/instructions).
                    let allowed = match &poll_plan.channels {
                        SlackChannelPlan::Explicit(selectors) => {
                            selectors.iter().any(|sel| sel.matches_message(&msg))
                        }
                        SlackChannelPlan::AllAccessible => {
                            !is_slack_dm_id(&msg.channel)
                                && !matches!(msg.channel_type.as_str(), "im" | "mpim")
                                && accessible_channel_ids
                                    .contains(&msg.channel.to_ascii_uppercase())
                        }
                        SlackChannelPlan::None => false,
                    };
                    if !allowed {
                        continue;
                    }
                }
            }

            let key = WatcherCursor::key(&msg.channel, &msg.ts);
            if batch_keys.contains(&key) {
                continue;
            }
            if cursor.has_seen(&msg.channel, &msg.ts) {
                batch_keys.insert(key);
                skipped_duplicates += 1;
                continue;
            }

            let payload =
                build_slack_event_payload(target.connector_label(), kind.event_type(), &msg);
            if !crate::watchers::matches_filter(&watcher.filter, &payload) {
                continue;
            }

            batch_keys.insert(key);
            to_emit.push((msg, payload));
            if to_emit.len() >= MAX_MESSAGES_PER_POLL {
                break;
            }
        }

        let emitted = to_emit.len();
        if emitted > 0 {
            for (msg, _) in &to_emit {
                cursor.remember(&msg.channel, &msg.ts);
                if compare_slack_ts(&msg.ts, &cursor.last_ts) == Ordering::Greater {
                    cursor.last_ts = msg.ts.clone();
                }
            }
            cursor_dirty = true;
        } else if !search_truncated {
            let (now_secs, _) = parse_slack_ts(&now_ts).unwrap_or((0, 0));
            if now_secs.saturating_sub(last_secs) >= IDLE_WATERMARK_ADVANCE_SECS {
                let advanced_secs = now_secs
                    .saturating_sub(IDLE_WATERMARK_LAG_SECS)
                    .max(started_secs);
                let advanced = format!("{advanced_secs}.000000");
                if compare_slack_ts(&advanced, &cursor.last_ts) == Ordering::Greater {
                    cursor.last_ts = advanced;
                    cursor_dirty = true;
                }
            }
        }

        let final_cursor_ts = cursor.last_ts.clone();
        if cursor_dirty {
            self.save_cursor(&watcher.id, cursor)?;
        }

        for (_, payload) in to_emit {
            let _ = self.ingest_watcher_event(&watcher.id, payload, None);
        }

        Ok(PollOutcome::Polled {
            emitted,
            skipped_duplicates,
            cursor_ts: final_cursor_ts,
        })
    }

    async fn discover_slack_owner_id(
        &self,
        target: &PollTarget,
        discovered: Option<&[McpToolSpec]>,
    ) -> Result<String, String> {
        if target_has_slack_tool(target, discovered, "slack_read_user_profile") {
            let reply = self
                .watchers
                .poll
                .mcp
                .call_slack_tool(target, "slack_read_user_profile", json!({}))
                .await?;
            if let Some(id) = parse_owner_user_id(&reply) {
                return Ok(id);
            }
        }
        if let Some(tools) = discovered {
            for tool in tools {
                if let Some(id) = extract_owner_id_from_description(&tool.description) {
                    return Ok(id);
                }
            }
        }
        if let Some(server) = target.gateway_server() {
            for tool in &server.tools {
                if let Some(id) = extract_owner_id_from_description(&tool.description) {
                    return Ok(id);
                }
            }
        }
        Err(format!(
            "could not determine logged-in Slack user_id for connector {}",
            target.connector_label()
        ))
    }

    async fn search_slack_messages(
        &self,
        target: &PollTarget,
        channel_types: &str,
        keywords: Vec<String>,
        filters: Option<String>,
        after_secs: u64,
        default_channel_type: &str,
    ) -> Result<(Vec<SlackMessage>, bool), String> {
        let mut all = Vec::new();
        let mut cursor: Option<String> = None;
        let mut truncated = false;

        for page in 0..MAX_SEARCH_PAGES {
            let mut args = Map::new();
            args.insert(
                "channel_types".to_owned(),
                Value::String(channel_types.to_owned()),
            );
            args.insert(
                "keywords".to_owned(),
                Value::Array(keywords.iter().cloned().map(Value::String).collect()),
            );
            if let Some(ref f) = filters {
                args.insert("filters".to_owned(), Value::String(f.clone()));
            }
            args.insert("after".to_owned(), Value::String(after_secs.to_string()));
            args.insert("include_bots".to_owned(), Value::Bool(false));
            args.insert("include_context".to_owned(), Value::Bool(false));
            args.insert("limit".to_owned(), json!(20));
            args.insert(
                "natural_language_query".to_owned(),
                Value::String(String::new()),
            );
            args.insert("sort".to_owned(), Value::String("timestamp".to_owned()));
            args.insert("sort_dir".to_owned(), Value::String("asc".to_owned()));
            if let Some(ref cur) = cursor {
                args.insert("cursor".to_owned(), Value::String(cur.clone()));
            }

            let reply = self
                .watchers
                .poll
                .mcp
                .call_slack_tool(
                    target,
                    "slack_search_public_and_private",
                    Value::Object(args),
                )
                .await?;
            let (msgs, next_cursor) = parse_search_response(&reply, default_channel_type);
            all.extend(msgs);
            match next_cursor {
                Some(next) if !next.is_empty() => {
                    if page + 1 == MAX_SEARCH_PAGES {
                        truncated = true;
                        break;
                    }
                    cursor = Some(next);
                }
                _ => break,
            }
        }
        Ok((all, truncated))
    }

    async fn fallback_poll_slack_dms(
        &self,
        target: &PollTarget,
        oldest_ts: &str,
    ) -> Result<(Vec<SlackMessage>, bool), String> {
        let list_reply = self
            .watchers
            .poll
            .mcp
            .call_slack_tool(
                target,
                "slack_list_user_channels",
                json!({
                    "types": "im,mpim",
                    "exclude_archived": true,
                    "limit": MAX_FALLBACK_CHANNELS,
                }),
            )
            .await?;
        let (channels, list_next) = parse_user_channels(&list_reply);
        let active: Vec<SlackChannel> = channels.into_iter().filter(|ch| !ch.archived).collect();
        let mut all = Vec::new();
        let mut truncated = list_next.is_some() || active.len() > MAX_FALLBACK_CHANNELS;
        for ch in active.into_iter().take(MAX_FALLBACK_CHANNELS) {
            let (msgs, ch_truncated) = self
                .read_slack_channel_history(target, &ch, oldest_ts)
                .await?;
            truncated |= ch_truncated;
            all.extend(msgs);
        }
        Ok((all, truncated))
    }

    async fn list_accessible_slack_channels(
        &self,
        target: &PollTarget,
    ) -> Result<(Vec<SlackChannel>, bool), String> {
        let mut discovered: Vec<SlackChannel> = Vec::new();
        let mut seen_ids: HashSet<String> = HashSet::new();
        let mut list_cursor: Option<String> = None;
        let mut truncated = false;
        for page in 0..MAX_CHANNEL_LIST_PAGES {
            let mut args = Map::new();
            args.insert(
                "types".to_owned(),
                Value::String("public_channel,private_channel".to_owned()),
            );
            args.insert("exclude_archived".to_owned(), Value::Bool(true));
            args.insert("limit".to_owned(), json!(200));
            if let Some(ref cur) = list_cursor {
                args.insert("cursor".to_owned(), Value::String(cur.clone()));
            }
            let reply = self
                .watchers
                .poll
                .mcp
                .call_slack_tool(target, "slack_list_user_channels", Value::Object(args))
                .await?;
            let (channels, next_cursor) = parse_user_channels(&reply);
            for ch in channels {
                if is_accessible_public_or_private_channel(&ch)
                    && seen_ids.insert(ch.id.to_ascii_uppercase())
                {
                    discovered.push(ch);
                }
            }
            match next_cursor {
                Some(next) if list_cursor.as_deref() != Some(next.as_str()) => {
                    if page + 1 == MAX_CHANNEL_LIST_PAGES {
                        truncated = true;
                        break;
                    }
                    list_cursor = Some(next);
                }
                _ => break,
            }
        }
        Ok((discovered, truncated))
    }

    async fn poll_all_accessible_slack_channels(
        &self,
        target: &PollTarget,
        has_read: bool,
        oldest_ts: &str,
        after_secs: u64,
        after_date: &str,
    ) -> Result<(Vec<SlackMessage>, HashSet<String>, bool), String> {
        let (discovered, mut truncated) = self.list_accessible_slack_channels(target).await?;
        if discovered.len() > MAX_MONITORED_CHANNELS {
            tracing::debug!(
                connector = %target.connector_label(),
                total = discovered.len(),
                limit = MAX_MONITORED_CHANNELS,
                "capping all-accessible Slack channel poll to MAX_MONITORED_CHANNELS"
            );
        }
        let channels: Vec<SlackChannel> = discovered
            .into_iter()
            .take(MAX_MONITORED_CHANNELS)
            .collect();
        let accessible_ids: HashSet<String> = channels
            .iter()
            .map(|ch| ch.id.to_ascii_uppercase())
            .collect();

        let mut all = Vec::new();
        let mut successes = 0usize;
        let mut last_err: Option<String> = None;
        for ch in &channels {
            let result = if has_read {
                self.read_slack_channel_history(target, ch, oldest_ts).await
            } else {
                let channel_filter = format!("in:<#{}> after:{after_date}", ch.id);
                self.search_slack_messages(
                    target,
                    "public_channel,private_channel",
                    Vec::new(),
                    Some(channel_filter),
                    after_secs,
                    "channel",
                )
                .await
            };
            match result {
                Ok((msgs, ch_truncated)) => {
                    successes += 1;
                    truncated |= ch_truncated;
                    all.extend(msgs);
                }
                Err(err) => {
                    tracing::debug!(
                        connector = %target.connector_label(),
                        channel = %ch.id,
                        reason = %err,
                        "skipping accessible Slack channel after read error"
                    );
                    truncated = true;
                    last_err = Some(err);
                }
            }
        }
        if !channels.is_empty() && successes == 0 {
            return Err(last_err.unwrap_or_else(|| {
                format!(
                    "failed to read accessible Slack channels for connector {}",
                    target.connector_label()
                )
            }));
        }
        Ok((all, accessible_ids, truncated))
    }

    async fn fallback_poll_slack_channels(
        &self,
        target: &PollTarget,
        selectors: &[SlackChannelSelector],
        oldest_ts: &str,
    ) -> Result<(Vec<SlackMessage>, bool), String> {
        let (discovered, mut truncated) = self.list_accessible_slack_channels(target).await?;

        let mut to_read: Vec<SlackChannel> = Vec::new();
        let mut seen_ids: HashSet<String> = HashSet::new();
        for selector in selectors {
            let mut matched_any = false;
            for ch in &discovered {
                if selector.matches_channel(ch) {
                    matched_any = true;
                    if seen_ids.insert(ch.id.clone()) {
                        to_read.push(ch.clone());
                    }
                }
            }
            if !matched_any
                && let SlackChannelSelector::Id(id) = selector
                && seen_ids.insert(id.clone())
            {
                to_read.push(SlackChannel {
                    id: id.clone(),
                    name: String::new(),
                    channel_type: "channel".to_owned(),
                    archived: false,
                });
            }
            if to_read.len() >= MAX_MONITORED_CHANNELS {
                break;
            }
        }

        let mut all = Vec::new();
        for ch in to_read.into_iter().take(MAX_MONITORED_CHANNELS) {
            let (msgs, ch_truncated) = self
                .read_slack_channel_history(target, &ch, oldest_ts)
                .await?;
            truncated |= ch_truncated;
            all.extend(msgs);
        }
        Ok((all, truncated))
    }

    async fn read_slack_channel_history(
        &self,
        target: &PollTarget,
        ch: &SlackChannel,
        oldest_ts: &str,
    ) -> Result<(Vec<SlackMessage>, bool), String> {
        let mut all = Vec::new();
        let mut cursor: Option<String> = None;
        let mut truncated = false;
        for page in 0..MAX_SEARCH_PAGES {
            let mut args = Map::new();
            args.insert("channel_id".to_owned(), Value::String(ch.id.clone()));
            args.insert("oldest".to_owned(), Value::String(oldest_ts.to_owned()));
            args.insert("limit".to_owned(), json!(50));
            if let Some(ref cur) = cursor {
                args.insert("cursor".to_owned(), Value::String(cur.clone()));
            }
            let hist_reply = self
                .watchers
                .poll
                .mcp
                .call_slack_tool(target, "slack_read_channel", Value::Object(args))
                .await?;
            let (msgs, next_cursor) =
                parse_channel_history_with_cursor(&hist_reply, &ch.id, &ch.name, &ch.channel_type);
            all.extend(msgs);
            match next_cursor {
                Some(next) if cursor.as_deref() != Some(next.as_str()) => {
                    if page + 1 == MAX_SEARCH_PAGES {
                        truncated = true;
                        break;
                    }
                    cursor = Some(next);
                }
                _ => break,
            }
        }
        Ok((all, truncated))
    }
}

fn apply_poll_outcome(
    schedules: &mut HashMap<String, ScheduleEntry>,
    id: &str,
    poll_secs: u64,
    outcome: PollOutcome,
) {
    let base = poll_secs.max(1);
    let now = Instant::now();
    let entry = schedules
        .entry(id.to_owned())
        .or_insert_with(|| ScheduleEntry {
            next_due: now,
            consecutive_errors: 0,
            disconnected: false,
            waiting_for_change: false,
            last_error: None,
        });
    match outcome {
        PollOutcome::Initialized { .. } | PollOutcome::Polled { .. } => {
            entry.consecutive_errors = 0;
            entry.disconnected = false;
            entry.waiting_for_change = false;
            entry.last_error = None;
            entry.next_due = now + Duration::from_secs(base);
        }
        PollOutcome::SkippedDisabled | PollOutcome::SkippedNotPollable => {
            entry.consecutive_errors = 0;
            entry.disconnected = false;
            entry.waiting_for_change = true;
            entry.last_error = None;
        }
        PollOutcome::SkippedDisconnected => {
            entry.consecutive_errors = 0;
            entry.disconnected = true;
            entry.waiting_for_change = false;
            entry.last_error = None;
            entry.next_due = now + Duration::from_secs(base);
        }
        PollOutcome::SkippedInFlight => {}
        PollOutcome::Failed(reason) => {
            entry.consecutive_errors = entry.consecutive_errors.saturating_add(1);
            entry.disconnected = false;
            entry.waiting_for_change = false;
            let delay = backoff_delay(base, entry.consecutive_errors);
            entry.next_due = now + delay;
            let changed = entry.last_error.as_deref() != Some(reason.as_str());
            if entry.consecutive_errors == 1 || changed {
                tracing::warn!(
                    watcher = %id,
                    attempt = entry.consecutive_errors,
                    retry_in_secs = delay.as_secs(),
                    reason = %reason,
                    "watcher MCP poll failed; retrying with backoff"
                );
            } else {
                tracing::debug!(
                    watcher = %id,
                    attempt = entry.consecutive_errors,
                    retry_in_secs = delay.as_secs(),
                    reason = %reason,
                    "watcher MCP poll still failing"
                );
            }
            entry.last_error = Some(reason);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(local_name: &str, required: &[&str]) -> McpToolSpec {
        McpToolSpec {
            wire_name: format!("srv__{local_name}"),
            local_name: local_name.to_owned(),
            description: String::new(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "maximum": 50 }
                },
                "required": required
            }),
            read_only_hint: None,
            destructive_hint: None,
        }
    }

    #[test]
    fn format_after_date_subtracts_two_days_for_negative_utc_offsets() {
        // 2026-12-25 02:30:18 UTC == 2026-12-24 20:30:18 CST.
        // Slack `after:YYYY-MM-DD` is exclusive of that calendar date in the workspace timezone,
        // so subtracting 2 days yields 2026-12-23 and includes all 2026-12-24 CST messages.
        assert_eq!(format_after_date(1_798_165_818), "2026-12-23");
        // 2026-12-24 12:00:00 UTC -> 2026-12-22.
        assert_eq!(format_after_date(1_798_113_600), "2026-12-22");
    }

    #[test]
    fn extract_monitored_slack_channels_parses_names_ids_links_and_dedupes() {
        assert!(extract_monitored_slack_channels("").is_empty());
        assert!(
            extract_monitored_slack_channels("event.type:app_mention OR event.type:message")
                .is_empty()
        );

        assert_eq!(
            extract_monitored_slack_channels(
                "event.type:app_mention OR event.type:message OR event.channel:#comsec-shield"
            ),
            vec![SlackChannelSelector::Name("comsec-shield".into())]
        );
        assert_eq!(
            extract_monitored_slack_channels(
                "event.channel_name:Comsec-Shield OR channel:#comsec-shield OR event.channel:C0C9XKG44CX"
            ),
            vec![
                SlackChannelSelector::Name("comsec-shield".into()),
                SlackChannelSelector::Id("C0C9XKG44CX".into()),
            ]
        );
        assert_eq!(
            extract_monitored_slack_channels(
                "event.channel:<#C0C9XKG44CX|comsec-shield> OR channel_name == #comsec-shield-alerts"
            ),
            vec![
                SlackChannelSelector::Id("C0C9XKG44CX".into()),
                SlackChannelSelector::Name("comsec-shield-alerts".into()),
            ]
        );
        // DM IDs and malformed values with spaces/operators are not treated as monitored channels.
        assert!(
            extract_monitored_slack_channels(
                "event.channel:D0DM00001 OR event.channel:#bad channel from:me"
            )
            .is_empty()
        );

        assert_eq!(
            SlackChannelSelector::Name("comsec-shield".into()).search_modifier(),
            "in:#comsec-shield"
        );
        assert_eq!(
            SlackChannelSelector::Id("C0C9XKG44CX".into()).search_modifier(),
            "in:<#C0C9XKG44CX>"
        );
    }

    #[test]
    fn parse_user_channels_markdown_distinguishes_public_private_and_dms() {
        let md = "\
## My Channels (showing 4 of 4 total)

### #comsec-shield
- **ID:** C0C9XKG44CX
- **Type:** Private Channel
- **Archived:** No

### #comsec-shield-alerts
- **ID:** C0CBBSM0WB0
- **Type:** Public Channel
- **Archived:** No

### #legacy-archived
- **ID:** C0ARCH0001
- **Type:** Public Channel
- **Archived:** Yes

### DM with Alice
- **ID:** D0ALICE001
- **Type:** Direct Message
- **Archived:** No
";
        let channels = parse_user_channels_markdown(md);
        assert_eq!(channels.len(), 4);
        assert_eq!(channels[0].id, "C0C9XKG44CX");
        assert_eq!(channels[0].name, "#comsec-shield");
        assert_eq!(channels[0].channel_type, "channel");
        assert!(!channels[0].archived);
        assert!(is_accessible_public_or_private_channel(&channels[0]));
        assert_eq!(channels[1].id, "C0CBBSM0WB0");
        assert_eq!(channels[1].name, "#comsec-shield-alerts");
        assert_eq!(channels[1].channel_type, "channel");
        assert!(!channels[1].archived);
        assert!(is_accessible_public_or_private_channel(&channels[1]));
        assert_eq!(channels[2].id, "C0ARCH0001");
        assert!(channels[2].archived);
        assert!(!is_accessible_public_or_private_channel(&channels[2]));
        assert_eq!(channels[3].id, "D0ALICE001");
        assert_eq!(channels[3].channel_type, "im");
        assert!(!is_accessible_public_or_private_channel(&channels[3]));

        let json_reply = json!({
            "channels": [
                { "id": "C0PUB0001", "name": "general", "is_channel": true, "is_archived": false },
                { "id": "C0PRIV002", "name": "ops", "is_private": true, "is_archived": false },
                { "id": "C0OLD0003", "name": "old", "is_channel": true, "is_archived": true },
                { "id": "C0MPIM005", "name": "mpdm-alice--bob-1", "type": "mpim", "is_archived": false },
                { "id": "D0DM00004", "name": "", "is_im": true, "is_archived": false }
            ]
        });
        let (parsed_json, _) = parse_user_channels(&json_reply);
        let accessible_ids: Vec<&str> = parsed_json
            .iter()
            .filter(|ch| is_accessible_public_or_private_channel(ch))
            .map(|ch| ch.id.as_str())
            .collect();
        assert_eq!(accessible_ids, vec!["C0PUB0001", "C0PRIV002"]);

        let md_mpim = "\
### mpdm-alice--bob-1
- **ID:** C0MPIM006
- **Archived:** No
";
        let mpim_parsed = parse_user_channels_markdown(md_mpim);
        assert_eq!(mpim_parsed.len(), 1);
        assert_eq!(mpim_parsed[0].channel_type, "mpim");
        assert!(!is_accessible_public_or_private_channel(&mpim_parsed[0]));
    }

    #[test]
    fn build_slack_poll_plan_distinguishes_all_accessible_explicit_filter_and_legacy() {
        // 1. channel_messages with no channels and no filter channel selector -> AllAccessible.
        let all = Watcher {
            source: WatcherSource::Slack,
            events: vec!["dm".into(), "channel_messages".into()],
            channels: Vec::new(),
            filter: String::new(),
            ..Watcher::default()
        };
        assert_eq!(
            build_slack_poll_plan(&all),
            SlackPollPlan {
                dms: true,
                mentions: false,
                channels: SlackChannelPlan::AllAccessible,
            }
        );

        // 2. channel_messages with non-channel filter -> still AllAccessible.
        let all_with_keyword = Watcher {
            source: WatcherSource::Slack,
            events: vec!["channel_messages".into()],
            channels: Vec::new(),
            filter: "keyword:urgent".into(),
            ..Watcher::default()
        };
        assert_eq!(
            build_slack_poll_plan(&all_with_keyword),
            SlackPollPlan {
                dms: false,
                mentions: false,
                channels: SlackChannelPlan::AllAccessible,
            }
        );

        // 3. Explicit channels restrict to those selectors (e.g. comsec #shield, medstone/winlabs IDs).
        let explicit = Watcher {
            source: WatcherSource::Slack,
            events: vec!["dm".into(), "channel_messages".into()],
            channels: vec!["#comsec-shield".into(), "C0CBBSM0WB0".into()],
            filter: String::new(),
            ..Watcher::default()
        };
        assert_eq!(
            build_slack_poll_plan(&explicit),
            SlackPollPlan {
                dms: true,
                mentions: false,
                channels: SlackChannelPlan::Explicit(vec![
                    SlackChannelSelector::Name("comsec-shield".into()),
                    SlackChannelSelector::Id("C0CBBSM0WB0".into()),
                ]),
            }
        );

        // 4. Filter channel selector also restricts to explicit selectors.
        let filter_restricted = Watcher {
            source: WatcherSource::Slack,
            events: vec!["dm".into(), "channel_messages".into()],
            channels: Vec::new(),
            filter: "event.channel:#comsec-shield".into(),
            ..Watcher::default()
        };
        assert_eq!(
            build_slack_poll_plan(&filter_restricted),
            SlackPollPlan {
                dms: true,
                mentions: false,
                channels: SlackChannelPlan::Explicit(vec![SlackChannelSelector::Name(
                    "comsec-shield".into()
                )]),
            }
        );

        // 5. dm,mention without channel_messages (e.g. paradigm) -> SlackChannelPlan::None.
        let dm_mention = Watcher {
            source: WatcherSource::Slack,
            events: vec!["dm".into(), "mention".into()],
            channels: vec!["#ignored-when-off".into()],
            ..Watcher::default()
        };
        assert_eq!(
            build_slack_poll_plan(&dm_mention),
            SlackPollPlan {
                dms: true,
                mentions: true,
                channels: SlackChannelPlan::None,
            }
        );

        // 6. Legacy watcher with empty events -> dms + mentions, never AllAccessible.
        let legacy = Watcher {
            source: WatcherSource::Slack,
            events: Vec::new(),
            channels: Vec::new(),
            filter: "event.type:app_mention OR event.type:message".into(),
            ..Watcher::default()
        };
        assert_eq!(
            build_slack_poll_plan(&legacy),
            SlackPollPlan {
                dms: true,
                mentions: true,
                channels: SlackChannelPlan::None,
            }
        );

        let legacy_with_filter = Watcher {
            source: WatcherSource::Slack,
            events: Vec::new(),
            channels: Vec::new(),
            filter: "event.channel:#comsec-shield".into(),
            ..Watcher::default()
        };
        assert_eq!(
            build_slack_poll_plan(&legacy_with_filter),
            SlackPollPlan {
                dms: true,
                mentions: true,
                channels: SlackChannelPlan::Explicit(vec![SlackChannelSelector::Name(
                    "comsec-shield".into()
                )]),
            }
        );
    }

    #[test]
    fn parse_channel_history_markdown_extracts_channel_name_when_missing() {
        let md = "\
Channel: #comsec-shield (C0C9XKG44CX)

=== Message from Owner <owner@com-sec.io> (U08S4ATG0DT) at 2026-12-24 20:30:37 CST ===
Message TS: 1798165837.596039
> test message in shield
";
        let msgs = parse_channel_history_markdown(md, "C0C9XKG44CX", "", "channel");
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].channel, "C0C9XKG44CX");
        assert_eq!(msgs[0].channel_name, "#comsec-shield");
        assert_eq!(msgs[0].user, "U08S4ATG0DT");
        assert_eq!(msgs[0].text, "test message in shield");
    }

    #[test]
    fn slack_ts_comparison_handles_microseconds_and_lengths() {
        assert_eq!(
            compare_slack_ts("1798050736.967289", "1798050736.967289"),
            Ordering::Equal
        );
        assert_eq!(
            compare_slack_ts("1798050736.967290", "1798050736.967289"),
            Ordering::Greater
        );
        assert_eq!(
            compare_slack_ts("1798050736.1", "1798050736.099999"),
            Ordering::Greater
        );
        assert_eq!(
            compare_slack_ts("1000000000.000000", "999999999.999999"),
            Ordering::Greater
        );
    }

    #[test]
    fn backoff_doubles_exponentially_and_caps() {
        assert_eq!(backoff_delay(30, 0), Duration::from_secs(30));
        assert_eq!(backoff_delay(30, 1), Duration::from_secs(30));
        assert_eq!(backoff_delay(30, 2), Duration::from_secs(60));
        assert_eq!(backoff_delay(30, 3), Duration::from_secs(120));
        assert_eq!(backoff_delay(30, 4), Duration::from_secs(240));
        assert_eq!(backoff_delay(30, 5), Duration::from_secs(480));
        assert_eq!(backoff_delay(30, 6), Duration::from_secs(600));
        assert_eq!(backoff_delay(30, 20), Duration::from_secs(600));
    }

    #[test]
    fn parse_owner_user_id_supports_markdown_and_json() {
        let md = json!({
            "result": "User ID: U0BF9G3B92T\nUsername: fernando\nDisplay Name: Fernando\n"
        });
        assert_eq!(parse_owner_user_id(&md).as_deref(), Some("U0BF9G3B92T"));

        let structured = json!({ "user_id": "W0123456789" });
        assert_eq!(
            parse_owner_user_id(&structured).as_deref(),
            Some("W0123456789")
        );

        let invalid = json!({ "result": "User ID: not-a-user" });
        assert_eq!(parse_owner_user_id(&invalid), None);
    }

    #[test]
    fn parse_search_markdown_extracts_dm_channel_thread_and_cursor() {
        let reply = json!({
            "results": "# Search Results for: \n\n## Messages (2 results)\n### Result 1 of 2\nChannel: #second-cart (ID: C0C8QSWMBEV)\nFrom: Gavin Hewitson <gavin@example.com> (ID: U046AJ024LF) \nTime: 2026-12-23 21:21:40 CST\nMessage_ts: 1798082500.512619\nPermalink: [link](https://winlabs-dev.slack.com/archives/C0C8QSWMBEV/p1798082500512619?thread_ts=1798073860.243929&cid=C0C8QSWMBEV)\nText: \n> <@U0BF9G3B92T|Fernando> can you check this?\n> line two\n\n---\n\n### Result 2 of 2\nChannel: DM (ID: D0CDDR4DBBK)\nParticipants: Gavin (ID: U046AJ024LF), Fernando (ID: U0BF9G3B92T)\nFrom:  (ID: U046AJ024LF) \nTime: 2026-12-23 12:32:16 CST\nMessage_ts: 1798050736.967289\nPermalink: [link](https://winlabs-dev.slack.com/archives/D0CDDR4DBBK/p1798050736967289)\nText: \n> ping\n\n---\n\n",
            "pagination_info": "For the next page of results use cursor `Q1VSUkVOVF9QQUdFOjI=`\n"
        });
        let (msgs, cursor) = parse_search_response(&reply, "channel");
        assert_eq!(cursor.as_deref(), Some("Q1VSUkVOVF9QQUdFOjI="));
        assert_eq!(msgs.len(), 2);

        assert_eq!(msgs[0].channel, "C0C8QSWMBEV");
        assert_eq!(msgs[0].channel_name, "#second-cart");
        assert_eq!(msgs[0].channel_type, "channel");
        assert_eq!(msgs[0].user, "U046AJ024LF");
        assert_eq!(msgs[0].user_name, "Gavin Hewitson");
        assert_eq!(msgs[0].ts, "1798082500.512619");
        assert_eq!(msgs[0].thread_ts.as_deref(), Some("1798073860.243929"));
        assert_eq!(
            msgs[0].text,
            "<@U0BF9G3B92T|Fernando> can you check this?\nline two"
        );
        assert!(mentions_user(&msgs[0].text, "U0BF9G3B92T"));
        assert!(!mentions_user(&msgs[0].text, "U0BF9G3B92"));

        assert_eq!(msgs[1].channel, "D0CDDR4DBBK");
        assert_eq!(msgs[1].channel_type, "im");
        assert_eq!(msgs[1].user, "U046AJ024LF");
        assert_eq!(msgs[1].ts, "1798050736.967289");
        assert_eq!(msgs[1].thread_ts, None);
        assert_eq!(msgs[1].text, "ping");
    }

    #[test]
    fn bot_detection_filters_bots_empty_users_and_slackbot() {
        let base = SlackMessage {
            channel: "C1".into(),
            channel_name: "#ops".into(),
            channel_type: "channel".into(),
            user: "U123456".into(),
            user_name: "Alice".into(),
            ts: "1798082500.000001".into(),
            thread_ts: None,
            text: "hi".into(),
            is_bot: false,
        };
        assert!(!is_bot_message(&base));
        assert!(is_bot_message(&SlackMessage {
            is_bot: true,
            ..base.clone()
        }));
        assert!(is_bot_message(&SlackMessage {
            user: "B099999".into(),
            ..base.clone()
        }));
        assert!(is_bot_message(&SlackMessage {
            user: "USLACKBOT".into(),
            ..base.clone()
        }));
        assert!(is_bot_message(&SlackMessage {
            user: String::new(),
            ..base
        }));
    }

    #[test]
    fn generic_tool_selector_picks_read_only_feeds_and_blocks_mutations_and_bypasses() {
        let tools = vec![
            spec("list-received-emails", &[]),
            spec("list-inbox-threads", &[]),
            spec("get_user_notifications", &[]),
            spec("list-domains", &[]),
            spec("list-api-keys", &[]),
            spec("send-event", &[]),
            spec("create-broadcast", &[]),
            spec("delete-contact", &[]),
            spec("get-email", &["id"]),
            spec("slack_send_message_draft", &[]),
            spec("clear_notifications", &[]),
            spec("purge_messages", &[]),
            spec("trash_email", &[]),
            spec("acknowledge_alerts", &[]),
            spec("modify_issue", &[]),
            spec("consume_events", &[]),
            spec("READDeleteIssues", &[]),
            spec("APIUpdateIssues", &[]),
            spec("delete2_issues", &[]),
            spec("deletes_issues", &[]),
            spec("post_comment", &[]),
        ];
        let picked = select_generic_poll_tools(&tools, None, false).unwrap();
        let names: Vec<&str> = picked.iter().map(|t| t.local_name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "list-inbox-threads",
                "list-received-emails",
                "get_user_notifications"
            ]
        );

        // Pinning ANY mutating, inflected, acronym-bypassed, or hinted-destructive tool is refused.
        for bad in [
            "send-event",
            "delete-contact",
            "slack_send_message_draft",
            "clear_notifications",
            "purge_messages",
            "trash_email",
            "acknowledge_alerts",
            "modify_issue",
            "consume_events",
            "READDeleteIssues",
            "APIUpdateIssues",
            "delete2_issues",
            "deletes_issues",
            "post_comment",
        ] {
            assert!(
                select_generic_poll_tools(&tools, Some(bad), false).is_err(),
                "expected {bad} to be refused"
            );
        }
        let mut hinted = spec("list_events", &[]);
        hinted.read_only_hint = Some(false);
        assert!(!is_safe_poll_tool(&hinted, false));
        let mut destructive = spec("list_events", &[]);
        destructive.destructive_hint = Some(true);
        assert!(!is_safe_poll_tool(&destructive, false));

        // Pinning a safe read-only tool succeeds.
        let pinned = select_generic_poll_tools(&tools, Some("list-domains"), false).unwrap();
        assert_eq!(pinned[0].local_name, "list-domains");
    }

    #[test]
    fn generic_item_extraction_and_keys_detect_updates_and_handle_wrappers() {
        let reply = json!({
            "data": [
                { "id": "em_1", "subject": "Hello", "updated_at": "2026-12-24T01:00:00Z" },
                { "id": "em_1", "subject": "Hello", "updatedAt": "2026-12-24T02:00:00Z" },
                { "text": "no id item" }
            ]
        });
        let items = extract_generic_items(&reply);
        assert_eq!(items.len(), 3);
        let (k1, id1) = generic_item_key("list-received-emails", &items[0]);
        let (k2, id2) = generic_item_key("list-received-emails", &items[1]);
        let (k3, id3) = generic_item_key("list-received-emails", &items[2]);
        assert_eq!(id1.as_deref(), Some("em_1"));
        assert_eq!(id2.as_deref(), Some("em_1"));
        assert_ne!(k1, k2, "updatedAt change produces a new dedupe key");
        assert!(id3.is_none());
        assert!(k3.starts_with("list-received-emails:sha:"));

        // Empty wrappers and "No results found" strings produce zero fake items.
        assert!(extract_generic_items(&json!({ "data": "No results found" })).is_empty());
        assert!(extract_generic_items(&json!({ "status": "ok", "count": 0 })).is_empty());

        // Deeply nested JSON string unwraps cleanly.
        let nested = json!({
            "result": serde_json::to_string(&json!({
                "data": { "items": [{ "messageId": "m-9", "text": "hi" }] }
            })).unwrap()
        });
        let nested_items = extract_generic_items(&nested);
        assert_eq!(nested_items.len(), 1);
        assert_eq!(
            generic_item_key("list_messages", &nested_items[0])
                .1
                .as_deref(),
            Some("m-9")
        );
    }

    #[test]
    fn default_poll_secs_is_thirty() {
        assert_eq!(mh_protocol::connectors::DEFAULT_WATCHER_POLL_SECS, 30);
    }

    #[test]
    fn apply_poll_outcome_backs_off_on_errors_and_resets_on_success() {
        let mut schedules = HashMap::new();
        apply_poll_outcome(
            &mut schedules,
            "w1",
            30,
            PollOutcome::Failed("gateway 502".into()),
        );
        assert_eq!(schedules["w1"].consecutive_errors, 1);
        assert!(!schedules["w1"].disconnected);

        apply_poll_outcome(
            &mut schedules,
            "w1",
            30,
            PollOutcome::Failed("gateway 502".into()),
        );
        assert_eq!(schedules["w1"].consecutive_errors, 2);

        apply_poll_outcome(
            &mut schedules,
            "w1",
            30,
            PollOutcome::Polled {
                emitted: 0,
                skipped_duplicates: 0,
                cursor_ts: "1798000000.000000".into(),
            },
        );
        assert_eq!(schedules["w1"].consecutive_errors, 0);
        assert_eq!(schedules["w1"].last_error, None);

        apply_poll_outcome(&mut schedules, "w1", 30, PollOutcome::SkippedDisconnected);
        assert!(schedules["w1"].disconnected);
        assert!(!schedules["w1"].waiting_for_change);
        assert_eq!(schedules["w1"].consecutive_errors, 0);

        apply_poll_outcome(&mut schedules, "w1", 30, PollOutcome::SkippedNotPollable);
        assert!(schedules["w1"].waiting_for_change);
    }

    #[tokio::test]
    async fn mcp_client_refuses_non_read_only_tools_globally() {
        let client = McpClient::new();
        let target = PollTarget::Direct {
            endpoint_url: "http://127.0.0.1:1/mcp".into(),
            label: "127.0.0.1:1".into(),
            identity_key: "url:test".into(),
            pinned_tool: None,
        };
        for forbidden in [
            "slack_send_message",
            "slack_schedule_message",
            "slack_send_message_draft",
            "slack_add_reaction",
        ] {
            let err = client
                .call_slack_tool(&target, forbidden, json!({}))
                .await
                .unwrap_err();
            assert!(
                err.contains("refused non-read-only tool"),
                "{forbidden}: {err}"
            );
        }
        for forbidden_generic in [
            "send_email",
            "create_issue",
            "delete_contact",
            "github_merge_pull_request",
            "post_comment",
            "clear_notifications",
            "READDeleteIssues",
        ] {
            let tool = spec(forbidden_generic, &[]);
            let err = client
                .call_read_only_tool(&target, &tool, false, json!({}))
                .await
                .unwrap_err();
            assert!(
                err.contains("refused non-read-only tool"),
                "{forbidden_generic}: {err}"
            );
        }
    }
}
