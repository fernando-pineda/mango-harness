use std::collections::{BTreeSet, HashMap};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mh_core::{BoxFuture, Domain, DomainError, Sender};
use mh_protocol::agents::{Agent, Inspector, Status as AgentStatus, find_project};
use mh_protocol::connectors::{
    Command, DEFAULT_WATCHER_POLL_SECS, Event, SLACK_EVENT_CHANNEL_MESSAGES, SLACK_EVENT_DM,
    SLACK_EVENT_MENTION, Watcher, WatcherConfig, WatcherRouting, WatcherSource, WatcherStatus,
};
use mh_protocol::settings::Project;
use mh_protocol::{Event as AnyEvent, WorkspaceState};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::oneshot::OneShots;
use crate::watcher_poll::{MAX_POLL_SECS, PollOutcome, PollState};
use crate::{Runtime, lock, now_ms, unique};

const MAX_BATCH_EVENTS: usize = 50;
const MAX_WATCHER_EVENTS: usize = 20;
const MAX_WATCHER_CHANNELS: usize = 20;
const MAX_SUMMARY_CHARS: usize = 160;
const MAX_EVENT_PREVIEW_CHARS: usize = 800;
const MAX_ACTIVE_AGENT_CANDIDATES: usize = 20;
const MAX_AGENT_TASK_PREVIEW_CHARS: usize = 480;
const MAX_AGENT_OUTPUT_PREVIEW_CHARS: usize = 160;
const MAX_AGENT_NOTE_PREVIEW_CHARS: usize = 220;
const MAX_RECENT_AGENT_NOTES: usize = 3;
const MAX_WATCHER_LIVE_NOTE_CHARS: usize = 2000;
const DEFAULT_DEBOUNCE_SECS: u64 = 30;
const MAX_DEBOUNCE_SECS: u64 = 3600;

/// Common technical hyphenated prefixes that look like `WORD-123` but are not ticket/issue keys.
const NON_TICKET_PREFIXES: &[&str] = &[
    "AES", "AWS", "BASE", "CARGO", "CHROME", "CLAUDE", "CODEX", "ERR", "ERROR", "ES", "GEMINI",
    "GPT", "HAIKU", "HTTP", "HTTPS", "IOS", "IPV", "ISO", "LINE", "MACOS", "MD", "NEXT", "NODE",
    "OPUS", "PAGE", "PHASE", "PORT", "POSTGRES", "RC", "REACT", "RSA", "RUST", "SHA", "SONNET",
    "SSL", "STATUS", "STEP", "TLS", "UTF",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IngestOutcome {
    Queued { grouped_events: u64 },
    IgnoredDisabled,
    IgnoredFiltered,
    NotFound,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MatchConfidence {
    #[default]
    Low,
    Medium,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriageRoute {
    Dismiss,
    NewTask,
    UpdateAgent,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TriageDecision {
    pub actionable: bool,
    pub summary: String,
    pub project: Option<String>,
    pub route: Option<TriageRoute>,
    pub target_agent_id: Option<String>,
    pub confidence: MatchConfidence,
    pub ambiguous: bool,
    pub agent_note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveAgentCandidate {
    pub id: String,
    pub name: String,
    pub folder: String,
    pub status: AgentStatus,
    pub task: String,
    pub output: String,
    pub pr_summary: Option<String>,
    pub recent_notes: Vec<String>,
    pub strong_refs: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActiveAgentSkipReason {
    FeatureDisabled,
    NoCandidates,
    RouteNotUpdateAgent,
    NoTargetSelected,
    AmbiguousFlag,
    InsufficientConfidence,
    UnknownOrIneligibleTarget,
    ProjectMismatch,
    StrongRefConflict,
    AmbiguousMultiCandidate,
    UntrackedWorkItemRef,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct WatcherRecord {
    pub(crate) watcher: Watcher,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    secret: Option<String>,
}

#[derive(Default)]
struct PendingBatch {
    events: Vec<Value>,
    generation: u64,
}

#[derive(Default)]
pub(crate) struct WatchersState {
    pub(crate) records: Mutex<HashMap<String, WatcherRecord>>,
    pending: Mutex<HashMap<String, PendingBatch>>,
    loaded: Mutex<bool>,
    pub(crate) poll: PollState,
}

pub struct Watchers(pub Arc<Runtime>);

impl Watchers {
    pub fn store_path(&self) -> PathBuf {
        self.0
            .host
            .ctx
            .data_dir
            .join("connectors")
            .join("watchers.json")
    }

    pub fn load(&self) -> Result<(), DomainError> {
        self.0.load_watchers()
    }

    pub fn secret_for(&self, id: &str) -> Option<Option<String>> {
        self.0.watcher_secret(id)
    }

    pub fn ingest(&self, id: &str, payload: Value) -> IngestOutcome {
        self.0.ingest_watcher_event(id, payload, None)
    }

    pub fn ingest_with_debounce(
        &self,
        id: &str,
        payload: Value,
        debounce: Duration,
    ) -> IngestOutcome {
        self.0.ingest_watcher_event(id, payload, Some(debounce))
    }

    pub async fn flush(&self, id: &str) -> Option<(Watcher, Option<String>)> {
        self.0.flush_watcher(id).await
    }

    pub async fn flush_with<F>(&self, id: &str, evaluator: F) -> Option<(Watcher, Option<String>)>
    where
        F: FnOnce(Watcher, Vec<Value>) -> Result<TriageDecision, String>,
    {
        self.0.flush_watcher_with(id, evaluator).await
    }

    pub async fn poll_once(&self, id: &str) -> PollOutcome {
        self.0.poll_watcher_once(id).await
    }
}

impl Domain for Watchers {
    type Command = Command;

    fn handle(&self, command: Self::Command) -> BoxFuture<'_, Result<(), DomainError>> {
        self.handle_from(Sender::Owner, command)
    }

    fn handle_from(
        &self,
        _sender: Sender,
        command: Self::Command,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move { self.0.handle_watcher_command(command) })
    }

    fn start(&self) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            self.0.load_watchers()?;
            self.0.start_watcher_poller();
            Ok(())
        })
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            self.0.stop_watcher_poller();
            lock(&self.0.watchers.pending).clear();
        })
    }

    fn detach(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            self.0.stop_watcher_poller();
            lock(&self.0.watchers.pending).clear();
        })
    }
}

fn store_path(data_dir: &Path) -> PathBuf {
    data_dir.join("connectors").join("watchers.json")
}

fn read_records(path: &Path) -> Result<Vec<WatcherRecord>, String> {
    let bytes = match fs::read(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        res => res.map_err(|err| format!("cannot read watchers store: {err}"))?,
    };
    serde_json::from_slice(&bytes).map_err(|err| format!("invalid watchers store: {err}"))
}

fn write_records(path: &Path, records: &[WatcherRecord]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "invalid watchers store path".to_owned())?;
    if !parent.exists() {
        let mut builder = DirBuilder::new();
        builder.recursive(true).mode(0o700);
        builder
            .create(parent)
            .map_err(|err| format!("cannot create watchers directory: {err}"))?;
    }
    let tmp = path.with_extension(format!("json.tmp.{}", unique("w")));
    let encoded = serde_json::to_vec_pretty(records)
        .map_err(|err| format!("cannot encode watchers store: {err}"))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|err| format!("cannot create temporary watchers file: {err}"))?;
    if let Err(err) = file.write_all(&encoded).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("cannot write watchers file: {err}"));
    }
    drop(file);
    fs::rename(&tmp, path).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        format!("cannot replace watchers store: {err}")
    })
}

fn slug_id(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.chars().flat_map(char::to_lowercase) {
        let ch = match ch {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            'ñ' => 'n',
            c if c.is_ascii_alphanumeric() => c,
            _ => '-',
        };
        if ch != '-' || !(slug.is_empty() || slug.ends_with('-')) {
            slug.push(ch);
        }
    }
    let base = slug.trim_matches('-');
    if base.is_empty() {
        unique("watcher")
    } else {
        base.to_owned()
    }
}

fn default_connector_label(source: WatcherSource, id: &str) -> String {
    match source {
        WatcherSource::Webhook => format!("/v1/watchers/{id}/events"),
        WatcherSource::Github => "pull_request".to_owned(),
        WatcherSource::Sentry => "errors".to_owned(),
        WatcherSource::Slack => "channel:#alerts".to_owned(),
    }
}

fn normalize_watcher_events(
    source: WatcherSource,
    raw: Vec<String>,
) -> Result<Vec<String>, DomainError> {
    let mut out = Vec::new();
    for entry in raw {
        for part in entry.split(',') {
            let trimmed = part.trim().to_ascii_lowercase();
            if trimmed.is_empty() {
                continue;
            }
            let canonical = match source {
                WatcherSource::Slack => match trimmed.as_str() {
                    "dm" | "dms" | "im" | "direct_message" | "direct_messages" => {
                        SLACK_EVENT_DM.to_owned()
                    }
                    "mention" | "mentions" | "app_mention" | "@mention" | "@mentions" => {
                        SLACK_EVENT_MENTION.to_owned()
                    }
                    "channel_messages" | "channel_message" | "channel" | "channels" => {
                        SLACK_EVENT_CHANNEL_MESSAGES.to_owned()
                    }
                    other => {
                        return Err(DomainError::Invalid(format!(
                            "unknown Slack watcher event {other:?}; use dm, mention, or channel_messages"
                        )));
                    }
                },
                WatcherSource::Github | WatcherSource::Sentry | WatcherSource::Webhook => {
                    if trimmed.len() > 64
                        || !trimmed.bytes().all(|b| {
                            b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':')
                        })
                    {
                        return Err(DomainError::Invalid(format!(
                            "invalid watcher event {trimmed:?}"
                        )));
                    }
                    trimmed
                }
            };
            if !out.contains(&canonical) {
                out.push(canonical);
            }
            if out.len() > MAX_WATCHER_EVENTS {
                return Err(DomainError::Invalid(format!(
                    "at most {MAX_WATCHER_EVENTS} events can be configured per watcher"
                )));
            }
        }
    }
    Ok(out)
}

fn normalize_watcher_channels(raw: Vec<String>) -> Result<Vec<String>, DomainError> {
    let mut out = Vec::new();
    for entry in raw {
        for part in entry.split(',') {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            let canonical = crate::watcher_poll::normalize_slack_channel_config(trimmed)
                .map_err(DomainError::Invalid)?;
            if !out
                .iter()
                .any(|e: &String| e.eq_ignore_ascii_case(&canonical))
            {
                out.push(canonical);
            }
            if out.len() > MAX_WATCHER_CHANNELS {
                return Err(DomainError::Invalid(format!(
                    "at most {MAX_WATCHER_CHANNELS} channels can be configured per watcher"
                )));
            }
        }
    }
    Ok(out)
}

fn matches_configured_events(watcher: &Watcher, payload: &Value) -> bool {
    if watcher.events.is_empty() {
        return true;
    }
    let is_mcp_poll = payload.get("source").and_then(Value::as_str) == Some("mcp_poll");
    match watcher.source {
        WatcherSource::Slack => {
            if is_mcp_poll {
                // `poll_slack_watcher` already queries and validates strictly against the
                // configured Slack event plan.
                return true;
            }
            let event = payload.get("event").unwrap_or(payload);
            let is_bot = event
                .get("subtype")
                .and_then(Value::as_str)
                .is_some_and(|s| s == "bot_message")
                || event
                    .get("bot_id")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty())
                || event
                    .get("user")
                    .and_then(Value::as_str)
                    .is_some_and(|u| u.starts_with('B') || u.eq_ignore_ascii_case("USLACKBOT"));
            if is_bot {
                return false;
            }
            let event_type = event
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let channel_type = event
                .get("channel_type")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let channel_id = event
                .get("channel")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let is_dm = matches!(channel_type, "im" | "mpim") || channel_id.starts_with('D');
            if is_dm {
                return watcher.events.iter().any(|e| e == SLACK_EVENT_DM);
            }
            if event_type == "app_mention"
                && watcher.events.iter().any(|e| e == SLACK_EVENT_MENTION)
            {
                return true;
            }
            if watcher
                .events
                .iter()
                .any(|e| e == SLACK_EVENT_CHANNEL_MESSAGES)
            {
                if !watcher.channels.is_empty() {
                    if watcher
                        .channels
                        .iter()
                        .any(|ch| matches_channel_term(payload, ch))
                    {
                        return true;
                    }
                } else {
                    let filter_channels =
                        crate::watcher_poll::extract_monitored_slack_channels(&watcher.filter);
                    if !filter_channels.is_empty() {
                        if filter_channels.iter().any(|sel| match sel {
                            crate::watcher_poll::SlackChannelSelector::Id(id) => {
                                matches_channel_term(payload, id)
                            }
                            crate::watcher_poll::SlackChannelSelector::Name(name) => {
                                matches_channel_term(payload, name)
                            }
                        }) {
                            return true;
                        }
                    } else if matches!(event_type, "" | "message" | "app_mention") {
                        return true;
                    }
                }
            }
            false
        }
        WatcherSource::Github | WatcherSource::Sentry | WatcherSource::Webhook => {
            if is_mcp_poll {
                return true;
            }
            let candidates = [
                payload.get("event").and_then(Value::as_str),
                payload
                    .get("event")
                    .and_then(|e| e.get("type"))
                    .and_then(Value::as_str),
                payload.get("type").and_then(Value::as_str),
                payload.get("resource").and_then(Value::as_str),
                payload.get("x_github_event").and_then(Value::as_str),
            ];
            let found: Vec<&str> = candidates.into_iter().flatten().collect();
            if found.is_empty() {
                return true;
            }
            found.iter().any(|actual| {
                let actual_lower = actual.to_ascii_lowercase();
                watcher.events.iter().any(|wanted| {
                    actual_lower == *wanted
                        || actual_lower
                            .strip_prefix(wanted.as_str())
                            .is_some_and(|rest| rest.starts_with('.'))
                })
            })
        }
    }
}

fn clamp_summary(raw: &str) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for ch in collapsed.chars().take(MAX_SUMMARY_CHARS) {
        out.push(ch);
    }
    out
}

pub fn matches_filter(filter: &str, payload: &Value) -> bool {
    let trimmed = filter.trim();
    if trimmed.is_empty() {
        return true;
    }
    let serialized = payload.to_string().to_ascii_lowercase();
    let branches: Vec<&str> = split_keyword(trimmed, " or ");
    branches.into_iter().any(|branch| {
        let terms = split_keyword(branch, " and ");
        terms
            .into_iter()
            .all(|term| matches_term(term.trim(), payload, &serialized))
    })
}

pub(crate) fn split_keyword<'a>(input: &'a str, needle_lower: &str) -> Vec<&'a str> {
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

fn strip_outer_parens(raw: &str) -> &str {
    let mut s = raw.trim();
    while s.starts_with('(') && s.ends_with(')') && s.len() >= 2 {
        let inner = &s[1..s.len() - 1];
        let mut depth = 0i32;
        let mut balanced = true;
        for ch in inner.chars() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth < 0 {
                        balanced = false;
                        break;
                    }
                }
                _ => {}
            }
        }
        if balanced && depth == 0 {
            s = inner.trim();
        } else {
            break;
        }
    }
    s
}

pub(crate) fn is_channel_filter_key(key_lower: &str) -> bool {
    matches!(
        key_lower,
        "channel" | "channel_name" | "event.channel" | "event.channel_name"
    )
}

fn normalize_channel_token(raw: &str) -> String {
    raw.trim()
        .trim_matches(|c| matches!(c, '"' | '\''))
        .trim()
        .trim_start_matches('#')
        .to_ascii_lowercase()
}

fn payload_channel_values(payload: &Value) -> Vec<String> {
    fn push_str(out: &mut Vec<String>, v: Option<&Value>) {
        if let Some(s) = v.and_then(Value::as_str) {
            let norm = normalize_channel_token(s);
            if !norm.is_empty() && !out.contains(&norm) {
                out.push(norm);
            }
        }
    }
    let mut out = Vec::new();
    if let Some(event) = payload.get("event").and_then(Value::as_object) {
        push_str(&mut out, event.get("channel"));
        push_str(&mut out, event.get("channel_name"));
    }
    if out.is_empty() {
        push_str(&mut out, payload.get("channel"));
        push_str(&mut out, payload.get("channel_name"));
    }
    out
}

fn matches_channel_term(payload: &Value, raw_val: &str) -> bool {
    let trimmed = raw_val
        .trim()
        .trim_matches(|c| matches!(c, '"' | '\''))
        .trim();
    if trimmed.is_empty() {
        return true;
    }
    let mut expected = Vec::new();
    if let Some(inner) = trimmed.strip_prefix("<#").and_then(|s| s.strip_suffix('>')) {
        for part in inner.split('|') {
            let norm = normalize_channel_token(part);
            if !norm.is_empty() && !expected.contains(&norm) {
                expected.push(norm);
            }
        }
    } else {
        let norm = normalize_channel_token(trimmed);
        if !norm.is_empty() {
            expected.push(norm);
        }
    }
    if expected.is_empty() {
        return true;
    }
    let actual = payload_channel_values(payload);
    expected.iter().any(|want| actual.iter().any(|a| a == want))
}

fn matches_term(term: &str, payload: &Value, serialized_lower: &str) -> bool {
    let term = strip_outer_parens(term);
    if term.is_empty() {
        return true;
    }
    if let Some((lhs, rhs)) = term.split_once(">=")
        && !lhs.contains(':')
        && !rhs.trim().is_empty()
    {
        return numeric_compare(payload, lhs.trim(), rhs.trim(), |a, b| a >= b);
    }
    if let Some((lhs, rhs)) = term.split_once("<=")
        && !lhs.contains(':')
        && !rhs.trim().is_empty()
    {
        return numeric_compare(payload, lhs.trim(), rhs.trim(), |a, b| a <= b);
    }
    if let Some((lhs, rhs)) = term.split_once("==")
        && !lhs.contains(':')
    {
        let key = lhs.trim();
        let key_lower = key.to_ascii_lowercase();
        if is_channel_filter_key(&key_lower) {
            return matches_channel_term(payload, rhs);
        }
        let expected = rhs.trim().trim_matches('"').to_ascii_lowercase();
        if let Some(val) = lookup_field(payload, key) {
            return val.to_string().trim_matches('"').to_ascii_lowercase() == expected;
        }
        return serialized_lower.contains(&expected);
    }
    if let Some((lhs, rhs)) = term.split_once('>')
        && !lhs.contains(':')
        && !rhs.trim().is_empty()
    {
        return numeric_compare(payload, lhs.trim(), rhs.trim(), |a, b| a > b);
    }
    if let Some((key, val)) = term.split_once(':') {
        let key_lower = key.trim().to_ascii_lowercase();
        if is_channel_filter_key(&key_lower) {
            return matches_channel_term(payload, val);
        }
        let val_lower = val.trim().trim_matches('"').to_ascii_lowercase();
        if val_lower.is_empty() {
            return true;
        }
        if matches!(key_lower.as_str(), "keyword" | "mention") {
            return serialized_lower.contains(&val_lower);
        }
        if key_lower == "label" {
            if let Some(labels) = payload.get("labels").and_then(Value::as_array) {
                return labels.iter().any(|l| {
                    l.as_str()
                        .or_else(|| l.get("name").and_then(Value::as_str))
                        .is_some_and(|s| s.to_ascii_lowercase().contains(&val_lower))
                });
            }
            return serialized_lower.contains(&val_lower);
        }
        if key_lower == "check" {
            let candidates = [
                payload.get("check"),
                payload.get("conclusion"),
                payload.get("state"),
                payload.get("status"),
            ];
            if candidates.iter().any(|c| c.is_some()) {
                return candidates.into_iter().flatten().any(|v| {
                    v.as_str()
                        .is_some_and(|s| s.to_ascii_lowercase().contains(&val_lower))
                });
            }
            return serialized_lower.contains(&val_lower);
        }
        if let Some(found) = lookup_field(payload, &key_lower) {
            return found.to_string().to_ascii_lowercase().contains(&val_lower);
        }
        return serialized_lower.contains(&val_lower);
    }
    serialized_lower.contains(&term.to_ascii_lowercase())
}

fn lookup_field<'a>(payload: &'a Value, key: &str) -> Option<&'a Value> {
    if let Some(v) = payload.get(key) {
        return Some(v);
    }
    if key.contains('.') {
        let mut current = payload;
        let mut matched = true;
        for segment in key.split('.') {
            if let Value::Object(map) = current
                && let Some((_, next)) = map.iter().find(|(k, _)| k.eq_ignore_ascii_case(segment))
            {
                current = next;
            } else {
                matched = false;
                break;
            }
        }
        if matched {
            return Some(current);
        }
    }
    if let Value::Object(map) = payload {
        for (k, v) in map {
            if k.eq_ignore_ascii_case(key) {
                return Some(v);
            }
            if let Some(nested) = lookup_field(v, key) {
                return Some(nested);
            }
        }
    }
    None
}

fn numeric_compare(payload: &Value, key: &str, rhs: &str, cmp: impl Fn(f64, f64) -> bool) -> bool {
    let Ok(target) = rhs.parse::<f64>() else {
        return false;
    };
    let candidate = lookup_field(payload, key).or_else(|| {
        (key.eq_ignore_ascii_case("status"))
            .then(|| {
                payload
                    .get("status_code")
                    .or_else(|| payload.get("http_status"))
            })
            .flatten()
    });
    let Some(val) = candidate else {
        return false;
    };
    let num = val
        .as_f64()
        .or_else(|| val.as_str().and_then(|s| s.parse::<f64>().ok()));
    num.is_some_and(|n| cmp(n, target))
}

fn clamp_text(raw: &str, max_chars: usize) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    let mut chars = collapsed.chars();
    for ch in chars.by_ref().take(max_chars) {
        out.push(ch);
    }
    if chars.next().is_some() {
        out.push_str("...");
    }
    out
}

fn projects_match(projects: &[Project], left: &str, right: &str) -> bool {
    let l = left.trim().trim_start_matches('#');
    let r = right.trim().trim_start_matches('#');
    if l.is_empty() || r.is_empty() {
        return false;
    }
    if l.eq_ignore_ascii_case(r) {
        return true;
    }
    let resolved_l = find_project(projects, l)
        .map(|p| p.id.as_str())
        .unwrap_or(l);
    let resolved_r = find_project(projects, r)
        .map(|p| p.id.as_str())
        .unwrap_or(r);
    resolved_l.eq_ignore_ascii_case(resolved_r)
}

fn is_valid_slack_ts(raw: &str) -> bool {
    let trimmed = raw.trim();
    let Some((secs, frac)) = trimmed.split_once('.') else {
        return false;
    };
    (9..=12).contains(&secs.len())
        && (4..=8).contains(&frac.len())
        && secs.bytes().all(|b| b.is_ascii_digit())
        && frac.bytes().all(|b| b.is_ascii_digit())
}

fn is_work_item_ref(reference: &str) -> bool {
    reference.starts_with("ticket:") || reference.starts_with("pr:")
}

fn extract_strong_refs_from_text(text: &str, out: &mut BTreeSet<String>) {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        // Ticket / issue keys like MED-412, JIRA-99, ENG-1234 (including inside URLs like
        // `/issue/MED-412/fix` or at sentence end `MED-412.`), and `PR-42` / `pr-42` -> `pr:42`.
        if bytes[i].is_ascii_alphabetic() {
            let prev_ok = i == 0
                || !(bytes[i - 1].is_ascii_alphanumeric()
                    || matches!(bytes[i - 1], b'_' | b'-' | b'.'));
            if prev_ok {
                let start = i;
                while i < len && bytes[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let prefix_len = i - start;
                if (2..=10).contains(&prefix_len) && i < len && bytes[i] == b'-' {
                    let digit_start = i + 1;
                    let mut d = digit_start;
                    while d < len && bytes[d].is_ascii_digit() {
                        d += 1;
                    }
                    let digit_len = d - digit_start;
                    let decimal_dot =
                        d + 1 < len && bytes[d] == b'.' && bytes[d + 1].is_ascii_digit();
                    let hyphen_num_or_upper = d + 1 < len
                        && bytes[d] == b'-'
                        && (bytes[d + 1].is_ascii_digit() || bytes[d + 1].is_ascii_uppercase());
                    let next_ok = d == len
                        || (!decimal_dot
                            && !hyphen_num_or_upper
                            && !(bytes[d].is_ascii_alphanumeric() || bytes[d] == b'_'));
                    if (1..=6).contains(&digit_len) && next_ok {
                        let raw_prefix = &text[start..i];
                        let digits = &text[digit_start..d];
                        if raw_prefix.eq_ignore_ascii_case("pr") {
                            out.insert(format!("pr:{digits}"));
                        } else if raw_prefix.bytes().all(|b| b.is_ascii_uppercase())
                            && !NON_TICKET_PREFIXES.contains(&raw_prefix)
                        {
                            out.insert(format!(
                                "ticket:{}-{}",
                                raw_prefix.to_ascii_lowercase(),
                                digits
                            ));
                        }
                        i = d;
                        continue;
                    }
                }
                continue;
            }
        }
        i += 1;
    }

    // Explicit PR references: `PR #42`, `pr#42`, `pull/42`, `pull request #42`.
    let lower = text.to_ascii_lowercase();
    let lbytes = lower.as_bytes();
    let mut pos = 0;
    while pos < lbytes.len() {
        for marker in ["pull/", "pull request #", "pr #", "pr#"] {
            if lbytes[pos..].starts_with(marker.as_bytes()) {
                let boundary_ok = pos == 0 || !lbytes[pos - 1].is_ascii_alphanumeric();
                if boundary_ok {
                    let mut d = pos + marker.len();
                    while d < lbytes.len() && lbytes[d] == b' ' {
                        d += 1;
                    }
                    let num_start = d;
                    while d < lbytes.len() && lbytes[d].is_ascii_digit() {
                        d += 1;
                    }
                    let num_len = d - num_start;
                    let end_ok = d == lbytes.len() || !lbytes[d].is_ascii_alphanumeric();
                    if (1..=6).contains(&num_len) && end_ok {
                        out.insert(format!("pr:{}", &lower[num_start..d]));
                    }
                }
            }
        }
        // Embedded Slack thread_ts references (e.g. `thread:1798165837.596039` or `thread_ts=1798...`).
        for marker in ["thread:", "thread_ts=", "thread_ts:"] {
            if lbytes[pos..].starts_with(marker.as_bytes()) {
                let boundary_ok = pos == 0 || !lbytes[pos - 1].is_ascii_alphanumeric();
                if boundary_ok {
                    let start = pos + marker.len();
                    let mut end = start;
                    while end < lbytes.len()
                        && (lbytes[end].is_ascii_digit() || lbytes[end] == b'.')
                    {
                        end += 1;
                    }
                    let end_ok = end == lbytes.len() || !lbytes[end].is_ascii_alphanumeric();
                    let candidate = &lower[start..end];
                    if end_ok && is_valid_slack_ts(candidate) {
                        out.insert(format!("thread:{candidate}"));
                    }
                }
            }
        }
        pos += 1;
    }
}

fn extract_strong_refs_from_event(payload: &Value, out: &mut BTreeSet<String>) {
    let event = payload.get("event").unwrap_or(payload);
    for key in ["thread_ts", "ts"] {
        if let Some(ts) = event.get(key).and_then(Value::as_str)
            && is_valid_slack_ts(ts)
        {
            // Include both `thread_ts` and root `ts` so a reply referencing `thread_ts == root.ts`
            // shares a `thread:` continuity ref with the earlier note.
            out.insert(format!("thread:{}", ts.trim()));
        }
    }
    for key in ["text", "title", "message", "subject", "body", "summary"] {
        if let Some(s) = event.get(key).and_then(Value::as_str) {
            extract_strong_refs_from_text(s, out);
        }
        if let Some(s) = payload.get(key).and_then(Value::as_str) {
            extract_strong_refs_from_text(s, out);
        }
    }
    if let Some(pr_num) = payload
        .get("pull_request")
        .and_then(|pr| pr.get("number"))
        .and_then(Value::as_u64)
        .or_else(|| payload.get("pr").and_then(Value::as_u64))
    {
        out.insert(format!("pr:{pr_num}"));
    }
    if let Some(pr) = payload.get("pull_request") {
        if let Some(pr_title) = pr.get("title").and_then(Value::as_str) {
            extract_strong_refs_from_text(pr_title, out);
        }
        if let Some(branch) = pr
            .get("head")
            .and_then(|h| h.get("ref"))
            .and_then(Value::as_str)
        {
            extract_strong_refs_from_text(branch, out);
        }
    }
    if let Some(issue) = payload.get("issue") {
        if issue.get("pull_request").is_some()
            && let Some(pr_num) = issue.get("number").and_then(Value::as_u64)
        {
            out.insert(format!("pr:{pr_num}"));
        }
        if let Some(title) = issue.get("title").and_then(Value::as_str) {
            extract_strong_refs_from_text(title, out);
        }
    }
    if let Some(comment_body) = payload
        .get("comment")
        .and_then(|c| c.get("body"))
        .and_then(Value::as_str)
    {
        extract_strong_refs_from_text(comment_body, out);
    }
    if let Some(item) = event.get("item") {
        for key in ["title", "text", "body", "key", "identifier", "name"] {
            if let Some(s) = item.get(key).and_then(Value::as_str) {
                extract_strong_refs_from_text(s, out);
            }
        }
    }
}

fn extract_strong_refs_from_events(events: &[Value]) -> BTreeSet<String> {
    let mut refs = BTreeSet::new();
    for event in events {
        extract_strong_refs_from_event(event, &mut refs);
    }
    refs
}

fn candidate_from_agent(agent: &Agent) -> ActiveAgentCandidate {
    let task = clamp_text(&agent.task, MAX_AGENT_TASK_PREVIEW_CHARS);
    let output = clamp_text(&agent.output, MAX_AGENT_OUTPUT_PREVIEW_CHARS);
    let pr_summary = match &agent.inspector {
        Some(Inspector::Pr(pr)) => Some(format!(
            "PR #{} ({}): {}",
            pr.number,
            pr.branch,
            clamp_text(&pr.title, 120)
        )),
        _ => None,
    };
    let recent_notes: Vec<String> = agent
        .messages
        .iter()
        .rev()
        .take(MAX_RECENT_AGENT_NOTES)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|m| clamp_text(&m.text, MAX_AGENT_NOTE_PREVIEW_CHARS))
        .filter(|s| !s.is_empty())
        .collect();

    let mut strong_refs = BTreeSet::new();
    extract_strong_refs_from_text(&agent.task, &mut strong_refs);
    extract_strong_refs_from_text(&agent.output, &mut strong_refs);
    if let Some(Inspector::Pr(pr)) = &agent.inspector {
        strong_refs.insert(format!("pr:{}", pr.number));
        extract_strong_refs_from_text(&pr.title, &mut strong_refs);
        extract_strong_refs_from_text(&pr.branch, &mut strong_refs);
    }
    for msg in agent.messages.iter().rev().take(MAX_RECENT_AGENT_NOTES) {
        extract_strong_refs_from_text(&msg.text, &mut strong_refs);
    }

    ActiveAgentCandidate {
        id: agent.id.clone(),
        name: agent.name.clone(),
        folder: agent.folder.clone(),
        status: agent.status,
        task,
        output,
        pr_summary,
        recent_notes,
        strong_refs,
    }
}

pub fn collect_active_agent_candidates(
    state: &WorkspaceState,
    watcher: &Watcher,
) -> Vec<ActiveAgentCandidate> {
    if !watcher.update_active_agents {
        return Vec::new();
    }
    let projects = &state.settings.projects;
    let mut eligible: Vec<&Agent> = state
        .agents
        .agents
        .iter()
        .filter(|agent| {
            !agent.is_bot()
                && agent.parent.is_none()
                && !agent.archived
                && matches!(agent.status, AgentStatus::Planning | AgentStatus::Running)
                && watcher
                    .target_project
                    .as_deref()
                    .is_none_or(|target| projects_match(projects, &agent.folder, target))
        })
        .collect();
    eligible.sort_by(|a, b| {
        b.started_at
            .cmp(&a.started_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    eligible.truncate(MAX_ACTIVE_AGENT_CANDIDATES);
    eligible.into_iter().map(candidate_from_agent).collect()
}

fn resolve_active_agent_target<'a>(
    watcher: &Watcher,
    decision: &TriageDecision,
    events: &[Value],
    candidates: &'a [ActiveAgentCandidate],
    projects: &[Project],
) -> Result<&'a ActiveAgentCandidate, ActiveAgentSkipReason> {
    if !watcher.update_active_agents {
        return Err(ActiveAgentSkipReason::FeatureDisabled);
    }
    if candidates.is_empty() {
        return Err(ActiveAgentSkipReason::NoCandidates);
    }
    if decision.route != Some(TriageRoute::UpdateAgent) {
        return Err(ActiveAgentSkipReason::RouteNotUpdateAgent);
    }
    if decision.ambiguous {
        return Err(ActiveAgentSkipReason::AmbiguousFlag);
    }
    if decision.confidence != MatchConfidence::High {
        return Err(ActiveAgentSkipReason::InsufficientConfidence);
    }
    let Some(target_id) = decision
        .target_agent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(ActiveAgentSkipReason::NoTargetSelected);
    };
    let Some(chosen) = candidates.iter().find(|c| c.id == target_id) else {
        return Err(ActiveAgentSkipReason::UnknownOrIneligibleTarget);
    };
    if let Some(target_project) = watcher
        .target_project
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && !projects_match(projects, &chosen.folder, target_project)
    {
        return Err(ActiveAgentSkipReason::ProjectMismatch);
    }
    if let Some(decision_project) = decision.project.as_deref()
        && !projects_match(projects, &chosen.folder, decision_project)
    {
        return Err(ActiveAgentSkipReason::ProjectMismatch);
    }
    let batch_refs = extract_strong_refs_from_events(events);
    if !batch_refs.is_empty() {
        let matching_candidates: Vec<&ActiveAgentCandidate> = candidates
            .iter()
            .filter(|c| !c.strong_refs.is_disjoint(&batch_refs))
            .collect();
        if matching_candidates.len() > 1 {
            return Err(ActiveAgentSkipReason::AmbiguousMultiCandidate);
        }
        if let Some(only) = matching_candidates.first()
            && only.id != chosen.id
        {
            return Err(ActiveAgentSkipReason::StrongRefConflict);
        }

        // Guard against mixed update+new-ticket batches and hallucinated matches on untracked
        // tickets/PRs (e.g. batch mentions MED-500 while chosen agent is working on MED-101).
        let batch_work_items: Vec<&String> =
            batch_refs.iter().filter(|r| is_work_item_ref(r)).collect();
        if !batch_work_items.is_empty() {
            let has_untracked = batch_work_items
                .iter()
                .any(|r| !chosen.strong_refs.contains(r.as_str()));
            if has_untracked {
                let chosen_has_work_item = chosen.strong_refs.iter().any(|r| is_work_item_ref(r));
                let shares_thread = batch_refs
                    .iter()
                    .any(|r| r.starts_with("thread:") && chosen.strong_refs.contains(r));
                if chosen_has_work_item || batch_work_items.len() > 1 || !shares_thread {
                    return Err(ActiveAgentSkipReason::UntrackedWorkItemRef);
                }
            }
        }
    }
    Ok(chosen)
}

fn format_event_source_context(events: &[Value]) -> Option<String> {
    let mut parts = Vec::new();
    for payload in events.iter().take(3) {
        let event = payload.get("event").unwrap_or(payload);
        let channel = event
            .get("channel_name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                event
                    .get("channel")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
            });
        let user = event
            .get("user_name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                event
                    .get("user")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
            });
        let thread = event
            .get("thread_ts")
            .and_then(Value::as_str)
            .filter(|s| is_valid_slack_ts(s))
            .or_else(|| {
                event
                    .get("ts")
                    .and_then(Value::as_str)
                    .filter(|s| is_valid_slack_ts(s))
            });
        let mut line_bits = Vec::new();
        if let Some(ch) = channel {
            line_bits.push(ch.to_owned());
        }
        if let Some(u) = user {
            line_bits.push(format!("from {u}"));
        }
        if let Some(ts) = thread {
            line_bits.push(format!("thread:{ts}"));
        }
        if !line_bits.is_empty() {
            let entry = line_bits.join(" · ");
            if !parts.contains(&entry) {
                parts.push(entry);
            }
        }
    }
    (!parts.is_empty()).then(|| parts.join("; "))
}

fn format_watcher_agent_note(
    watcher: &Watcher,
    events: &[Value],
    decision: &TriageDecision,
) -> String {
    let count = events.len();
    let header = format!(
        "[Watcher · {}] Live update ({count} {}):",
        watcher.name,
        if count == 1 { "event" } else { "events" }
    );
    let body = decision
        .agent_note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| clamp_text(s, MAX_WATCHER_LIVE_NOTE_CHARS))
        .unwrap_or_else(|| clamp_summary(&decision.summary));
    let mut lines = vec![format!("{header} {body}")];
    if let Some(ctx) = format_event_source_context(events) {
        lines.push(format!("Context: {ctx}"));
    }
    if decision
        .agent_note
        .as_deref()
        .is_none_or(|s| s.trim().is_empty())
    {
        for payload in events.iter().take(3) {
            let event = payload.get("event").unwrap_or(payload);
            if let Some(txt) = event
                .get("text")
                .or_else(|| event.get("message"))
                .or_else(|| event.get("title"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                lines.push(format!("- {}", clamp_text(txt, 360)));
            }
        }
    }
    lines.join("\n")
}

fn parse_triage_json(raw: &str) -> Result<TriageDecision, String> {
    let trimmed = raw.trim();
    let stripped = if let Some(rest) = trimmed.strip_prefix("```json") {
        rest.trim_end().strip_suffix("```").unwrap_or(rest).trim()
    } else if let Some(rest) = trimmed.strip_prefix("```") {
        rest.trim_end().strip_suffix("```").unwrap_or(rest).trim()
    } else {
        trimmed
    };
    let json_slice = match (stripped.find('{'), stripped.rfind('}')) {
        (Some(start), Some(end)) if end >= start => &stripped[start..=end],
        _ => return Err("triage reply did not contain JSON".to_owned()),
    };
    let value: Value =
        serde_json::from_str(json_slice).map_err(|err| format!("invalid triage JSON: {err}"))?;
    let actionable = value
        .get("actionable")
        .and_then(Value::as_bool)
        .ok_or_else(|| "missing actionable boolean".to_owned())?;
    let summary = value
        .get("summary")
        .and_then(Value::as_str)
        .map(clamp_summary)
        .unwrap_or_else(|| {
            if actionable {
                "Actionable event detected".to_owned()
            } else {
                "Not actionable".to_owned()
            }
        });
    let project = value
        .get("project")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("null"))
        .map(|s| s.trim_start_matches('#').to_owned());
    let route = value
        .get("route")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase().replace('-', "_"))
        .and_then(|s| match s.as_str() {
            "update_agent" | "update" | "live_note" | "send_note" => Some(TriageRoute::UpdateAgent),
            "new_task" | "dispatch" | "notify_chief" | "escalate" => Some(TriageRoute::NewTask),
            "dismiss" | "ignore" => Some(TriageRoute::Dismiss),
            _ => None,
        });
    let mut target_agent_id = value
        .get("target_agent_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| {
            !s.is_empty() && !s.eq_ignore_ascii_case("null") && !s.eq_ignore_ascii_case("none")
        })
        .map(str::to_owned);
    if matches!(route, Some(TriageRoute::NewTask | TriageRoute::Dismiss)) {
        target_agent_id = None;
    }
    let confidence = value
        .get("confidence")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .map(|s| match s.as_str() {
            "high" => MatchConfidence::High,
            "medium" => MatchConfidence::Medium,
            _ => MatchConfidence::Low,
        })
        .unwrap_or(MatchConfidence::Low);
    let ambiguous = match value.get("ambiguous") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) if s.trim().eq_ignore_ascii_case("false") => false,
        Some(_) => true,
    };
    let agent_note = value
        .get("agent_note")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("null"))
        .map(|s| clamp_text(s, MAX_WATCHER_LIVE_NOTE_CHARS));
    Ok(TriageDecision {
        actionable,
        summary,
        project,
        route,
        target_agent_id,
        confidence,
        ambiguous,
        agent_note,
    })
}

fn watcher_system(
    settings: &mh_protocol::settings::State,
    watcher: &Watcher,
    has_active_agents: bool,
) -> String {
    let mut sections = vec![
        "You are an event watcher for Mango Harness.\n\
         You have access to Mango's global MCP tools (`connectors`) to inspect context or take follow-up actions according to the project and watcher instructions (for example, saving a draft reply with `slack_send_message_draft` when nothing needs to be delegated as a task or fix).\n\
         Never print secrets.\n\
         If you already handled the event yourself (e.g. saved a draft) and neither an active agent nor the Chief needs to act, return `\"actionable\": false` with a concise summary of what you did."
            .to_owned(),
    ];
    if has_active_agents {
        sections.push(
            "Active running agents check:\n\
             Before requesting a new task or waking the Chief, review the `Active running agents` list provided in the prompt.\n\
             - If the incoming event(s) are clearly an update, extra context, clarification, or follow-up for ONE specific running agent's ongoing task (matching ticket/issue ID, PR/branch, thread, or the exact same in-progress task) AND do not contain separate new work, route directly to that agent (`\"route\": \"update_agent\"`, exact `\"target_agent_id\"`, `\"confidence\": \"high\"`, `\"ambiguous\": false`, and a clear `\"agent_note\"`).\n\
             - If the event is new work (e.g., a new ticket or new request), keep `\"route\": \"new_task\"` and `\"target_agent_id\": null` so the Chief can route or dispatch a new agent.\n\
             - If there is ANY ambiguity (multiple running agents could match, the batch mixes an update with a new request, or you are unsure), set `\"ambiguous\": true`, `\"target_agent_id\": null`, `\"confidence\": \"low\"`, and `\"route\": \"new_task\"` so it safely falls back to the Chief."
                .to_owned(),
        );
    }
    if let Some(target) = watcher.target_project.as_deref()
        && let Some(project) = settings.projects.iter().find(|p| p.id == target)
    {
        let instructions = project.instructions.trim();
        if !instructions.is_empty() {
            sections.push(format!(
                "Target project (#{target}) instructions:\n{instructions}"
            ));
        }
    }
    let watcher_instructions = watcher.instructions.trim();
    if !watcher_instructions.is_empty() {
        sections.push(format!("Watcher instructions:\n{watcher_instructions}"));
    }
    if let Some(eval_name) = watcher
        .evaluator_agent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && let Some(profile) = settings
            .agents
            .iter()
            .find(|p| p.id == eval_name || p.name.eq_ignore_ascii_case(eval_name))
    {
        let inst = profile.instructions.trim();
        if !inst.is_empty() {
            sections.push(format!(
                "Evaluator agent profile ({}):\n{inst}",
                profile.name
            ));
        }
    }
    if !watcher.summarize {
        sections.push(
            "Output preference: preserve concrete raw event details (IDs, titles, messages) in your summary instead of over-summarizing."
                .to_owned(),
        );
    }
    sections.join("\n\n")
}

fn watcher_cwd(
    data_dir: &Path,
    settings: &mh_protocol::settings::State,
    watcher: &Watcher,
) -> Result<PathBuf, String> {
    if let Some(target) = watcher.target_project.as_deref()
        && let Some(project) = settings.projects.iter().find(|p| p.id == target)
    {
        let path = PathBuf::from(project.path.trim());
        if path.is_dir() {
            return Ok(path);
        }
    }
    crate::session::scratch(data_dir, "scratch")
        .map_err(|err| format!("watcher scratch directory unavailable: {err}"))
}

fn triage_prompt(
    watcher: &Watcher,
    events: &[Value],
    candidates: &[ActiveAgentCandidate],
) -> String {
    let mut lines = String::new();
    if candidates.is_empty() {
        lines.push_str(
            "Evaluate the grouped incoming events, run any appropriate global MCP tools per your rules/instructions, and decide whether the Chief should be notified.\n\
             Your final message MUST be JSON ONLY (no prose, no markdown): \
             {\"actionable\": true|false, \"summary\": \"short reason or action taken under 120 chars\", \"project\": \"optional folder id or null\"}.\n\n",
        );
    } else {
        lines.push_str(
            "Evaluate the grouped incoming events, check whether they belong to one of the active running agents below, run any appropriate global MCP tools per your rules/instructions, and return your routing decision.\n\
             Your final message MUST be JSON ONLY (no prose, no markdown): \
             {\"actionable\": true|false, \"route\": \"update_agent\"|\"new_task\"|\"dismiss\", \"summary\": \"short reason or action taken under 120 chars\", \"project\": \"optional folder id or null\", \"target_agent_id\": \"exact id from Active running agents or null\", \"confidence\": \"high\"|\"medium\"|\"low\", \"ambiguous\": true|false, \"agent_note\": \"concise live update with relevant event details for the matched agent, or null\"}.\n\
             Only choose \"update_agent\" with \"confidence\": \"high\" and \"ambiguous\": false when the events clearly belong to that single active agent and contain no separate new request.\n\n",
        );
    }
    lines.push_str(&format!("Watcher: {}\n", watcher.name));
    lines.push_str(&format!("Source: {:?}\n", watcher.source));
    if !watcher.events.is_empty() {
        lines.push_str(&format!("Events: {}\n", watcher.events.join(", ")));
    }
    if !watcher.channels.is_empty() {
        lines.push_str(&format!("Channels: {}\n", watcher.channels.join(", ")));
    } else if watcher.source == WatcherSource::Slack
        && watcher
            .events
            .iter()
            .any(|e| e == SLACK_EVENT_CHANNEL_MESSAGES)
        && crate::watcher_poll::extract_monitored_slack_channels(&watcher.filter).is_empty()
    {
        lines.push_str("Channels: all\n");
    }
    lines.push_str(&format!("Filter: {}\n", watcher.filter));
    if let Some(target) = &watcher.target_project {
        lines.push_str(&format!("Configured target project: #{target}\n"));
    }
    if !candidates.is_empty() {
        lines.push_str(&format!(
            "\nActive running agents ({}):\n",
            candidates.len()
        ));
        for (idx, agent) in candidates.iter().enumerate() {
            let status_label = match agent.status {
                AgentStatus::Planning => "planning",
                AgentStatus::Running => "running",
                _ => "active",
            };
            lines.push_str(&format!(
                "{}. id=\"{}\" | name=\"{}\" | project=\"#{}\" | status={}\n   task: {}\n",
                idx + 1,
                agent.id,
                agent.name,
                agent.folder,
                status_label,
                agent.task
            ));
            if !agent.output.is_empty() {
                lines.push_str(&format!("   progress: {}\n", agent.output));
            }
            if let Some(pr) = &agent.pr_summary {
                lines.push_str(&format!("   pr: {pr}\n"));
            }
            if !agent.recent_notes.is_empty() {
                lines.push_str("   recent_notes:\n");
                for note in &agent.recent_notes {
                    lines.push_str(&format!("     - {note}\n"));
                }
            }
        }
        lines.push('\n');
    }
    lines.push_str(&format!("Grouped events ({}):\n", events.len()));
    for (idx, event) in events.iter().enumerate() {
        let mut preview = event.to_string();
        if preview.chars().count() > MAX_EVENT_PREVIEW_CHARS {
            preview = preview.chars().take(MAX_EVENT_PREVIEW_CHARS).collect();
            preview.push_str("...");
        }
        lines.push_str(&format!("{}. {preview}\n", idx + 1));
    }
    lines
}

impl Runtime {
    fn emit_connector(&self, event: Event) {
        self.host.ctx.hub.emit(AnyEvent::Connectors(event));
    }

    fn persist_watchers(&self, records: &HashMap<String, WatcherRecord>) -> Result<(), String> {
        let mut list: Vec<WatcherRecord> = records.values().cloned().collect();
        list.sort_by(|a, b| a.watcher.id.cmp(&b.watcher.id));
        write_records(&store_path(&self.host.ctx.data_dir), &list)
    }

    pub(crate) fn load_watchers(&self) -> Result<(), DomainError> {
        let path = store_path(&self.host.ctx.data_dir);
        let loaded = read_records(&path).map_err(DomainError::Internal)?;
        let mut map = lock(&self.watchers.records);
        for mut record in loaded {
            if matches!(
                record.watcher.status,
                WatcherStatus::Debouncing | WatcherStatus::Evaluating
            ) {
                record.watcher.status = WatcherStatus::Idle;
                record.watcher.grouped_events = 0;
            }
            record.watcher.has_secret = record.secret.as_ref().is_some_and(|s| !s.is_empty());
            self.emit_connector(Event::WatcherUpserted(Box::new(record.watcher.clone())));
            map.insert(record.watcher.id.clone(), record);
        }
        *lock(&self.watchers.loaded) = true;
        Ok(())
    }

    pub(crate) fn watcher_secret(&self, id: &str) -> Option<Option<String>> {
        lock(&self.watchers.records)
            .get(id)
            .map(|r| r.secret.clone())
    }

    pub(crate) fn handle_watcher_command(&self, command: Command) -> Result<(), DomainError> {
        match command {
            Command::UpsertWatcher(config) => self.upsert_watcher(*config),
            Command::RemoveWatcher { id } => self.remove_watcher(&id),
            Command::SetWatcherEnabled { id, enabled } => self.set_watcher_enabled(&id, enabled),
            _ => Err(DomainError::Invalid(
                "unsupported watcher command".to_owned(),
            )),
        }
    }

    fn upsert_watcher(&self, config: WatcherConfig) -> Result<(), DomainError> {
        let name = config.name.trim().to_owned();
        if name.is_empty() {
            return Err(DomainError::Invalid("watcher name is required".to_owned()));
        }
        let id = if config.id.trim().is_empty() {
            slug_id(&name)
        } else {
            config.id.trim().to_owned()
        };
        let debounce_secs = if config.debounce_secs == 0 {
            DEFAULT_DEBOUNCE_SECS
        } else {
            config.debounce_secs.min(MAX_DEBOUNCE_SECS)
        };
        let connector = if config.connector.trim().is_empty() {
            default_connector_label(config.source, &id)
        } else {
            config.connector.trim().to_owned()
        };
        let target_project = config
            .target_project
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.trim_start_matches('#').to_owned());

        let mut records = lock(&self.watchers.records);
        let existing = records.get(&id);
        let same_source = existing.is_some_and(|r| r.watcher.source == config.source);
        let events = match config.events {
            Some(list) => normalize_watcher_events(config.source, list)?,
            None if same_source => existing
                .map(|r| r.watcher.events.clone())
                .unwrap_or_default(),
            None => Vec::new(),
        };
        let channels = if config.source != WatcherSource::Slack {
            Vec::new()
        } else {
            match config.channels {
                Some(list) => normalize_watcher_channels(list)?,
                None if same_source => existing
                    .map(|r| r.watcher.channels.clone())
                    .unwrap_or_default(),
                None => Vec::new(),
            }
        };
        let filter = config.filter.trim().to_owned();
        let poll_secs = match config.poll_secs {
            Some(secs) => secs.min(MAX_POLL_SECS),
            None => existing.map_or(DEFAULT_WATCHER_POLL_SECS, |r| r.watcher.poll_secs),
        };
        let secret = match config.secret {
            None => existing.and_then(|r| r.secret.clone()),
            Some(s) if s.is_empty() => None,
            Some(s) => Some(s.expose().to_owned()),
        };
        let instructions = match config.instructions {
            Some(raw) => raw.trim().to_owned(),
            None => existing
                .map(|r| r.watcher.instructions.clone())
                .unwrap_or_default(),
        };
        let update_active_agents = config
            .update_active_agents
            .unwrap_or_else(|| existing.is_none_or(|r| r.watcher.update_active_agents));
        let bot_id = match config.bot_id {
            Some(raw) => {
                let trimmed = raw.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_owned())
            }
            None => existing.and_then(|r| r.watcher.bot_id.clone()),
        };
        let evaluator_agent = match config.evaluator_agent {
            Some(raw) => {
                let trimmed = raw.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_owned())
            }
            None => existing.and_then(|r| r.watcher.evaluator_agent.clone()),
        };
        let summarize = config
            .summarize
            .unwrap_or_else(|| existing.is_none_or(|r| r.watcher.summarize));
        let routing =
            if bot_id.is_some() && config.routing == WatcherRouting::NotifyChiefIfActionable {
                WatcherRouting::NotifyBot
            } else {
                config.routing
            };
        let watcher = Watcher {
            id: id.clone(),
            name,
            enabled: config.enabled,
            source: config.source,
            connector,
            filter,
            events,
            channels,
            debounce_secs,
            poll_secs,
            provider: config.provider.trim().to_owned(),
            model: config.model.trim().to_owned(),
            effort: config.effort.trim().to_owned(),
            routing,
            update_active_agents,
            target_project,
            bot_id,
            evaluator_agent,
            summarize,
            instructions,
            has_secret: secret.as_ref().is_some_and(|s| !s.is_empty()),
            status: existing.map_or(WatcherStatus::Idle, |r| r.watcher.status),
            grouped_events: existing.map_or(0, |r| r.watcher.grouped_events),
            passed_count: existing.map_or(0, |r| r.watcher.passed_count),
            filtered_count: existing.map_or(0, |r| r.watcher.filtered_count),
            recent_decisions: existing
                .map(|r| r.watcher.recent_decisions.clone())
                .unwrap_or_default(),
            last_summary: existing.and_then(|r| r.watcher.last_summary.clone()),
            escalated_to: existing.and_then(|r| r.watcher.escalated_to.clone()),
            routed_agent: existing.and_then(|r| r.watcher.routed_agent.clone()),
            last_event_at: existing.and_then(|r| r.watcher.last_event_at),
            last_evaluated_at: existing.and_then(|r| r.watcher.last_evaluated_at),
        };
        records.insert(
            id,
            WatcherRecord {
                watcher: watcher.clone(),
                secret,
            },
        );
        self.persist_watchers(&records)
            .map_err(DomainError::Internal)?;
        drop(records);
        self.emit_connector(Event::WatcherUpserted(Box::new(watcher)));
        self.notify_watcher_poller();
        Ok(())
    }

    fn set_watcher_enabled(&self, id: &str, enabled: bool) -> Result<(), DomainError> {
        let mut records = lock(&self.watchers.records);
        let Some(record) = records.get_mut(id) else {
            return Err(DomainError::NotFound(format!("watcher {id}")));
        };
        record.watcher.enabled = enabled;
        if !enabled {
            lock(&self.watchers.pending).remove(id);
            if matches!(
                record.watcher.status,
                WatcherStatus::Debouncing | WatcherStatus::Evaluating
            ) {
                record.watcher.status = WatcherStatus::Idle;
                record.watcher.grouped_events = 0;
            }
        }
        let updated = record.watcher.clone();
        self.persist_watchers(&records)
            .map_err(DomainError::Internal)?;
        drop(records);
        self.emit_connector(Event::WatcherUpserted(Box::new(updated)));
        self.notify_watcher_poller();
        Ok(())
    }

    fn remove_watcher(&self, id: &str) -> Result<(), DomainError> {
        let mut records = lock(&self.watchers.records);
        if records.remove(id).is_none() {
            return Err(DomainError::NotFound(format!("watcher {id}")));
        }
        lock(&self.watchers.pending).remove(id);
        self.persist_watchers(&records)
            .map_err(DomainError::Internal)?;
        drop(records);
        self.remove_watcher_cursor(id);
        self.emit_connector(Event::WatcherRemoved { id: id.to_owned() });
        self.notify_watcher_poller();
        Ok(())
    }

    pub(crate) fn ingest_watcher_event(
        self: &Arc<Self>,
        id: &str,
        payload: Value,
        debounce_override: Option<Duration>,
    ) -> IngestOutcome {
        let (watcher_snapshot, debounce_secs) = {
            let records = lock(&self.watchers.records);
            let Some(record) = records.get(id) else {
                return IngestOutcome::NotFound;
            };
            (record.watcher.clone(), record.watcher.debounce_secs.max(1))
        };
        if !watcher_snapshot.enabled {
            return IngestOutcome::IgnoredDisabled;
        }
        if !matches_configured_events(&watcher_snapshot, &payload)
            || !matches_filter(&watcher_snapshot.filter, &payload)
        {
            return IngestOutcome::IgnoredFiltered;
        }
        let now = now_ms();
        let (grouped_events, generation, start_timer) = {
            let mut pending = lock(&self.watchers.pending);
            let entry = pending.entry(id.to_owned()).or_default();
            let first = entry.events.is_empty();
            if entry.events.len() < MAX_BATCH_EVENTS {
                entry.events.push(payload);
            }
            let count = entry.events.len() as u64;
            if first {
                entry.generation = entry.generation.wrapping_add(1);
            }
            (count, entry.generation, first)
        };
        let updated = {
            let mut records = lock(&self.watchers.records);
            let Some(record) = records.get_mut(id) else {
                return IngestOutcome::NotFound;
            };
            record.watcher.status = WatcherStatus::Debouncing;
            record.watcher.grouped_events = grouped_events;
            record.watcher.last_event_at = Some(now);
            record.watcher.clone()
        };
        self.emit_connector(Event::WatcherUpserted(Box::new(updated)));

        if start_timer {
            let wait = debounce_override.unwrap_or_else(|| Duration::from_secs(debounce_secs));
            let runtime = self.clone();
            let watcher_id = id.to_owned();
            self.host.spawn(async move {
                tokio::time::sleep(wait).await;
                runtime
                    .flush_watcher_if_current(&watcher_id, generation)
                    .await;
            });
        }

        IngestOutcome::Queued { grouped_events }
    }

    async fn flush_watcher_if_current(self: Arc<Self>, id: &str, generation: u64) {
        let batch = {
            let mut pending = lock(&self.watchers.pending);
            let Some(entry) = pending.get(id) else {
                return;
            };
            if entry.generation != generation || entry.events.is_empty() {
                return;
            }
            let removed = pending.remove(id);
            removed.map(|b| b.events).unwrap_or_default()
        };
        if batch.is_empty() {
            return;
        }
        let Some(watcher) = self.mark_evaluating(id, batch.len() as u64) else {
            return;
        };
        let candidates = self.active_agent_candidates_for(&watcher);
        let result = self
            .evaluate_watcher_with_provider(&watcher, &batch, &candidates)
            .await;
        self.finish_watcher_triage(id, &batch, &candidates, result);
    }

    pub(crate) async fn flush_watcher(
        self: &Arc<Self>,
        id: &str,
    ) -> Option<(Watcher, Option<String>)> {
        let batch = {
            let mut pending = lock(&self.watchers.pending);
            pending.remove(id).map(|b| b.events).unwrap_or_default()
        };
        if batch.is_empty() {
            return None;
        }
        let watcher = self.mark_evaluating(id, batch.len() as u64)?;
        let candidates = self.active_agent_candidates_for(&watcher);
        let result = self
            .evaluate_watcher_with_provider(&watcher, &batch, &candidates)
            .await;
        self.finish_watcher_triage(id, &batch, &candidates, result)
    }

    pub(crate) async fn flush_watcher_with<F>(
        self: &Arc<Self>,
        id: &str,
        evaluator: F,
    ) -> Option<(Watcher, Option<String>)>
    where
        F: FnOnce(Watcher, Vec<Value>) -> Result<TriageDecision, String>,
    {
        let batch = {
            let mut pending = lock(&self.watchers.pending);
            pending.remove(id).map(|b| b.events).unwrap_or_default()
        };
        if batch.is_empty() {
            return None;
        }
        let watcher = self.mark_evaluating(id, batch.len() as u64)?;
        let candidates = self.active_agent_candidates_for(&watcher);
        let result = evaluator(watcher.clone(), batch.clone());
        self.finish_watcher_triage(id, &batch, &candidates, result)
    }

    fn active_agent_candidates_for(&self, watcher: &Watcher) -> Vec<ActiveAgentCandidate> {
        let state = self.host.ctx.hub.snapshot();
        collect_active_agent_candidates(&state, watcher)
    }

    fn mark_evaluating(&self, id: &str, count: u64) -> Option<Watcher> {
        let watcher = {
            let mut records = lock(&self.watchers.records);
            let record = records.get_mut(id)?;
            if !record.watcher.enabled {
                return None;
            }
            record.watcher.status = WatcherStatus::Evaluating;
            record.watcher.grouped_events = count;
            record.watcher.clone()
        };
        self.emit_connector(Event::WatcherUpserted(Box::new(watcher.clone())));
        Some(watcher)
    }

    async fn evaluate_watcher_with_provider(
        &self,
        watcher: &Watcher,
        events: &[Value],
        candidates: &[ActiveAgentCandidate],
    ) -> Result<TriageDecision, String> {
        let settings = self.host.ctx.hub.snapshot().settings;
        let eval_profile = watcher
            .evaluator_agent
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|wanted| {
                settings
                    .agents
                    .iter()
                    .find(|p| p.id == wanted || p.name.eq_ignore_ascii_case(wanted))
            });
        let provider = if !watcher.provider.is_empty() {
            watcher.provider.clone()
        } else if let Some(p) = eval_profile.filter(|p| !p.provider.trim().is_empty()) {
            p.provider.clone()
        } else {
            self.host.default_provider()
        };
        let model = if !watcher.model.is_empty() {
            watcher.model.clone()
        } else if let Some(p) =
            eval_profile.filter(|p| p.provider.trim().is_empty() || p.provider == provider)
        {
            p.model.clone()
        } else {
            String::new()
        };
        let effort = if !watcher.effort.is_empty() {
            watcher.effort.clone()
        } else if let Some(p) = eval_profile {
            p.effort.clone()
        } else {
            String::new()
        };
        let system = watcher_system(&settings, watcher, !candidates.is_empty());
        let cwd = watcher_cwd(&self.host.ctx.data_dir, &settings, watcher)?;
        let mut shot = OneShots::on(self.host.clone())
            .open_watcher(&provider, &model, &effort, &system, cwd)
            .await
            .map_err(|err| format!("triage unavailable: {err}"))?;
        let prompt = triage_prompt(watcher, events, candidates);
        let reply = shot.ask(&prompt).await;
        shot.close().await;
        let text = reply.map_err(|err| format!("triage failed: {err}"))?;
        parse_triage_json(&text)
    }

    fn finish_watcher_triage(
        self: &Arc<Self>,
        id: &str,
        batch: &[Value],
        candidates: &[ActiveAgentCandidate],
        result: Result<TriageDecision, String>,
    ) -> Option<(Watcher, Option<String>)> {
        let count = batch.len() as u64;
        let watcher_snapshot = {
            let records = lock(&self.watchers.records);
            records.get(id)?.watcher.clone()
        };
        if !watcher_snapshot.enabled {
            return None;
        }
        let projects = self.host.ctx.hub.snapshot().settings.projects;

        // Try direct live-note delivery outside the watcher records lock to avoid lock inversion.
        let mut delivered_to: Option<(String, String, String)> = None;
        if let Ok(decision) = &result {
            let wants_update = matches!(decision.route, Some(TriageRoute::UpdateAgent));
            let should_act = decision.actionable
                || wants_update
                || watcher_snapshot.routing != WatcherRouting::NotifyChiefIfActionable;
            if should_act {
                match resolve_active_agent_target(
                    &watcher_snapshot,
                    decision,
                    batch,
                    candidates,
                    &projects,
                ) {
                    Ok(candidate) => {
                        let live_note =
                            format_watcher_agent_note(&watcher_snapshot, batch, decision);
                        match self.deliver_watcher_note(id, &candidate.id, live_note) {
                            Ok(agent_name) => {
                                delivered_to = Some((
                                    candidate.id.clone(),
                                    agent_name,
                                    candidate.folder.clone(),
                                ));
                            }
                            Err(err) => {
                                tracing::warn!(
                                    ?err,
                                    watcher = %id,
                                    agent = %candidate.id,
                                    "watcher live note delivery refused; falling back to Chief"
                                );
                            }
                        }
                    }
                    Err(reason) => {
                        if decision.target_agent_id.is_some() || decision.ambiguous {
                            tracing::info!(
                                watcher = %id,
                                ?reason,
                                target = ?decision.target_agent_id,
                                "watcher skipped direct active-agent delivery; falling back to Chief"
                            );
                        }
                    }
                }
            }
        }

        // Attempt bot delivery outside the watcher records lock so a refused delivery
        // (e.g., paused or missing bot) marks the watcher as Error instead of counting as Passed.
        let mut bot_delivery_outcome: Option<(String, Result<String, crate::error::Refusal>)> =
            None;
        if delivered_to.is_none()
            && let Ok(decision) = &result
            && let Some(target_bot) = watcher_snapshot.bot_id.clone()
        {
            let wants_update = matches!(decision.route, Some(TriageRoute::UpdateAgent));
            let should_escalate = decision.actionable
                || wants_update
                || matches!(
                    watcher_snapshot.routing,
                    WatcherRouting::AlwaysNotifyChief | WatcherRouting::DispatchToProject
                );
            if should_escalate {
                let summary = clamp_summary(&decision.summary);
                let source_hint = format_event_source_context(batch)
                    .map(|ctx| format!(" [{ctx}]"))
                    .unwrap_or_default();
                let raw_tail = if !watcher_snapshot.summarize {
                    batch
                        .first()
                        .and_then(|v| serde_json::to_string(v).ok())
                        .map(|raw| format!("\n{}", crate::context::truncate(&raw, 360)))
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                let msg = format!(
                    "[Watcher · {}] ({count} events) {summary}{source_hint}{raw_tail}",
                    watcher_snapshot.name,
                );
                let delivery = self
                    .notify_bot_watcher(&target_bot, msg.clone())
                    .map(|()| msg);
                bot_delivery_outcome = Some((target_bot, delivery));
            }
        }

        let now = now_ms();
        let (updated, chief_alert, delivered_bot_msg) = {
            let mut records = lock(&self.watchers.records);
            let record = records.get_mut(id)?;
            if !record.watcher.enabled {
                return None;
            }
            record.watcher.last_evaluated_at = Some(now);
            record.watcher.grouped_events = count;
            let (alert, bot_msg) = match result {
                Ok(decision) => {
                    let summary = clamp_summary(&decision.summary);
                    record.watcher.last_summary = Some(summary.clone());
                    let push_decision = |w: &mut Watcher, passed: bool, text: String| {
                        if passed {
                            w.passed_count = w.passed_count.saturating_add(1);
                        } else {
                            w.filtered_count = w.filtered_count.saturating_add(1);
                        }
                        w.recent_decisions.insert(
                            0,
                            mh_protocol::connectors::WatcherDecision {
                                id: unique("wd"),
                                source: w.name.clone(),
                                passed,
                                summary: text,
                                at: now,
                            },
                        );
                        w.recent_decisions
                            .truncate(mh_protocol::connectors::MAX_WATCHER_DECISIONS);
                    };
                    if let Some((agent_id, agent_name, agent_folder)) = delivered_to {
                        record.watcher.status = WatcherStatus::Escalated;
                        record.watcher.escalated_to = Some(agent_folder.clone());
                        record.watcher.routed_agent = Some(agent_id);
                        push_decision(&mut record.watcher, true, summary.clone());
                        let chief_msg = if record.watcher.routing
                            == WatcherRouting::AlwaysNotifyChief
                        {
                            Some(format!(
                                "[Watcher · {}] ({count} events) {summary} Live update delivered to active agent {agent_name} (#{agent_folder}); no new dispatch needed.",
                                record.watcher.name,
                            ))
                        } else {
                            None
                        };
                        (chief_msg, None)
                    } else if let Some((target_bot, outcome)) = bot_delivery_outcome {
                        match outcome {
                            Ok(msg) => {
                                record.watcher.status = WatcherStatus::Escalated;
                                record.watcher.escalated_to = Some(target_bot.clone());
                                record.watcher.routed_agent = Some(target_bot);
                                push_decision(&mut record.watcher, true, summary);
                                (None, Some(msg))
                            }
                            Err(err) => {
                                tracing::warn!(
                                    ?err,
                                    watcher = %id,
                                    bot = %target_bot,
                                    "failed to deliver watcher digest to bot"
                                );
                                record.watcher.status = WatcherStatus::Error;
                                record.watcher.last_summary =
                                    Some(clamp_summary(&format!("bot delivery failed: {err:?}")));
                                record.watcher.escalated_to = None;
                                record.watcher.routed_agent = None;
                                (None, None)
                            }
                        }
                    } else {
                        let wants_update = matches!(decision.route, Some(TriageRoute::UpdateAgent));
                        let should_escalate = decision.actionable
                            || wants_update
                            || matches!(
                                record.watcher.routing,
                                WatcherRouting::AlwaysNotifyChief
                                    | WatcherRouting::DispatchToProject
                            );
                        if should_escalate {
                            push_decision(&mut record.watcher, true, summary.clone());
                            let source_hint = format_event_source_context(batch)
                                .map(|ctx| format!(" [{ctx}]"))
                                .unwrap_or_default();
                            let dest = record
                                .watcher
                                .target_project
                                .clone()
                                .or(decision.project)
                                .unwrap_or_else(|| "chief".to_owned());
                            record.watcher.status = WatcherStatus::Escalated;
                            record.watcher.escalated_to = Some(dest.clone());
                            record.watcher.routed_agent = None;
                            let project_hint = if dest == "chief" {
                                String::new()
                            } else {
                                format!(" Target: #{dest}.")
                            };
                            let directive = if record.watcher.routing
                                == WatcherRouting::DispatchToProject
                                && dest != "chief"
                            {
                                format!(" Dispatch an agent to #{dest} to handle this.")
                            } else {
                                String::new()
                            };
                            let msg = format!(
                                "[Watcher · {}] ({count} events) {summary}{source_hint}{project_hint}{directive}",
                                record.watcher.name,
                            );
                            (Some(msg), None)
                        } else {
                            record.watcher.status = WatcherStatus::Dismissed;
                            record.watcher.escalated_to = None;
                            record.watcher.routed_agent = None;
                            push_decision(&mut record.watcher, false, summary);
                            (None, None)
                        }
                    }
                }
                Err(reason) => {
                    record.watcher.status = WatcherStatus::Error;
                    record.watcher.last_summary = Some(clamp_summary(&reason));
                    record.watcher.escalated_to = None;
                    record.watcher.routed_agent = None;
                    (None, None)
                }
            };
            let snapshot = record.watcher.clone();
            let _ = self.persist_watchers(&records);
            (snapshot, alert, bot_msg)
        };
        self.emit_connector(Event::WatcherUpserted(Box::new(updated.clone())));
        if let Some(msg) = delivered_bot_msg {
            return Some((updated, Some(msg)));
        }
        if let Some(alert) = &chief_alert
            && let Err(err) = self.tell_chief(alert.clone())
        {
            tracing::warn!(?err, watcher = %id, "failed to notify Chief about watcher escalation");
        }
        Some((updated, chief_alert))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn filter_matching_handles_empty_or_and_numeric_and_labels() {
        let sentry = json!({ "level": "fatal", "message": "boom" });
        assert!(matches_filter("", &sentry));
        assert!(matches_filter("level:fatal OR error.unhandled", &sentry));
        assert!(!matches_filter("level:warning OR error.unhandled", &sentry));

        let pr = json!({ "labels": [{ "name": "bug" }], "conclusion": "success" });
        assert!(matches_filter("label:bug OR check:failed", &pr));
        assert!(!matches_filter("label:docs AND check:failed", &pr));

        let deploy = json!({ "status": 503 });
        assert!(matches_filter("status >= 500", &deploy));
        assert!(!matches_filter("status >= 504", &deploy));

        let slack = json!({ "text": "prod returned 500" });
        assert!(matches_filter("mention:prod OR keyword:500", &slack));
        assert!(!matches_filter("mention:staging AND keyword:404", &slack));

        let slack_mention = json!({
            "source": "mcp_poll",
            "connector": "winlabs-slack",
            "event": {
                "type": "app_mention",
                "channel": "C123",
                "user": "U456",
                "ts": "1798082500.512619",
                "text": "<@U0OWNER001> check this"
            }
        });
        let slack_dm = json!({
            "source": "mcp_poll",
            "connector": "winlabs-slack",
            "event": {
                "type": "message",
                "channel": "D123",
                "user": "U456",
                "ts": "1798082501.000001",
                "text": "hey"
            }
        });
        let slack_other = json!({
            "source": "mcp_poll",
            "connector": "winlabs-slack",
            "event": {
                "type": "reaction_added",
                "channel": "C123",
                "text": "message about app_mention"
            }
        });
        let filter = "event.type:app_mention OR event.type:message";
        assert!(matches_filter(filter, &slack_mention));
        assert!(matches_filter(filter, &slack_dm));
        assert!(!matches_filter(filter, &slack_other));
    }

    #[test]
    fn filter_matching_handles_slack_channel_name_id_exact_match_and_no_text_leak() {
        let shield_msg = json!({
            "source": "mcp_poll",
            "connector": "comsec-slack",
            "event": {
                "type": "message",
                "channel": "C0C9XKG44CX",
                "channel_name": "#comsec-shield",
                "channel_type": "channel",
                "user": "U08S4ATG0DT",
                "ts": "1798165837.596039",
                "text": "deploy check"
            }
        });
        let alerts_msg = json!({
            "source": "mcp_poll",
            "connector": "comsec-slack",
            "event": {
                "type": "message",
                "channel": "C0CBBSM0WB0",
                "channel_name": "#comsec-shield-alerts",
                "channel_type": "channel",
                "user": "U091RBGQRSL",
                "ts": "1798165838.000001",
                "text": "alert fired"
            }
        });
        let dm_mentioning_channel = json!({
            "source": "mcp_poll",
            "connector": "comsec-slack",
            "event": {
                "type": "message",
                "channel": "D0DM00001",
                "channel_type": "im",
                "user": "U091RBGQRSL",
                "ts": "1798165839.000001",
                "text": "please check #comsec-shield and C0C9XKG44CX"
            }
        });

        for expr in [
            "event.channel:#comsec-shield",
            "event.channel:comsec-shield",
            "event.channel:C0C9XKG44CX",
            "event.channel:<#C0C9XKG44CX>",
            "event.channel:<#C0C9XKG44CX|comsec-shield>",
            "event.channel_name:#comsec-shield",
            "event.channel_name:comsec-shield",
            "channel:#comsec-shield",
            "channel_name:comsec-shield",
            "event.channel == C0C9XKG44CX",
            "event.channel_name == #comsec-shield",
            "(event.channel:#comsec-shield)",
        ] {
            assert!(matches_filter(expr, &shield_msg), "should match: {expr}");
            assert!(
                !matches_filter(expr, &alerts_msg),
                "must not substring-match #comsec-shield-alerts: {expr}"
            );
            assert!(
                !matches_filter(expr, &dm_mentioning_channel),
                "must not leak into DM message text: {expr}"
            );
        }

        // Combined OR expression matches both DM and monitored channel.
        let combined =
            "event.type:app_mention OR event.type:message OR event.channel:#comsec-shield";
        assert!(matches_filter(combined, &shield_msg));
        assert!(matches_filter(combined, &dm_mentioning_channel));

        // Combined AND expression narrows within the monitored channel.
        assert!(matches_filter(
            "event.channel:#comsec-shield AND keyword:deploy",
            &shield_msg
        ));
        assert!(!matches_filter(
            "event.channel:#comsec-shield AND keyword:billing",
            &shield_msg
        ));
    }

    #[test]
    fn matches_configured_events_handles_slack_webhooks_and_ignores_bots() {
        let watcher = Watcher {
            id: "comsec".into(),
            source: WatcherSource::Slack,
            events: vec!["dm".into(), "channel_messages".into()],
            channels: vec!["#comsec-shield".into()],
            ..Watcher::default()
        };
        assert!(matches_configured_events(
            &watcher,
            &json!({ "event": { "type": "message", "channel": "D0DM00001", "channel_type": "im", "user": "U0ALICE01", "text": "hi" } })
        ));
        assert!(matches_configured_events(
            &watcher,
            &json!({ "event": { "type": "message", "channel": "C0C9XKG44CX", "channel_name": "#comsec-shield", "user": "U08S4ATG0DT", "text": "test" } })
        ));
        // Mention in unmonitored channel is rejected when `mention` is not selected.
        assert!(!matches_configured_events(
            &watcher,
            &json!({ "event": { "type": "app_mention", "channel": "C04BJFW1K24", "channel_name": "#general", "user": "U0ALICE01", "text": "<@U08S4ATG0DT> hi" } })
        ));
        // Bots are rejected in webhook events too.
        assert!(!matches_configured_events(
            &watcher,
            &json!({ "event": { "type": "message", "subtype": "bot_message", "channel": "C0C9XKG44CX", "channel_name": "#comsec-shield", "text": "deploy" } })
        ));

        // All-accessible channel_messages (empty channels + no filter channel selector) accepts
        // any non-DM human channel message, rejects bots and non-message events.
        let all_channels = Watcher {
            id: "all-ch".into(),
            source: WatcherSource::Slack,
            events: vec!["dm".into(), "channel_messages".into()],
            channels: Vec::new(),
            filter: String::new(),
            ..Watcher::default()
        };
        assert!(matches_configured_events(
            &all_channels,
            &json!({ "event": { "type": "message", "channel": "C04BJFW1K24", "channel_name": "#general", "user": "U0ALICE01", "text": "hello all" } })
        ));
        assert!(!matches_configured_events(
            &all_channels,
            &json!({ "event": { "type": "reaction_added", "channel": "C04BJFW1K24", "user": "U0ALICE01" } })
        ));
        assert!(!matches_configured_events(
            &all_channels,
            &json!({ "event": { "type": "message", "subtype": "bot_message", "channel": "C04BJFW1K24", "text": "bot" } })
        ));

        // Filter channel selector restricts even when channels vec is empty.
        let filter_only = Watcher {
            id: "filter-ch".into(),
            source: WatcherSource::Slack,
            events: vec!["channel_messages".into()],
            channels: Vec::new(),
            filter: "event.channel:#comsec-shield".into(),
            ..Watcher::default()
        };
        assert!(matches_configured_events(
            &filter_only,
            &json!({ "event": { "type": "message", "channel": "C0C9XKG44CX", "channel_name": "#comsec-shield", "user": "U0ALICE01", "text": "ok" } })
        ));
        assert!(!matches_configured_events(
            &filter_only,
            &json!({ "event": { "type": "message", "channel": "C04BJFW1K24", "channel_name": "#general", "user": "U0ALICE01", "text": "skip" } })
        ));
    }

    #[test]
    fn parse_triage_json_handles_fenced_and_plain_replies() {
        let plain = r#"{"actionable":false,"summary":"Transient 502 recovered","project":null}"#;
        let d = parse_triage_json(plain).unwrap();
        assert!(!d.actionable);
        assert_eq!(d.summary, "Transient 502 recovered");
        assert_eq!(d.project, None);
        assert_eq!(d.route, None);
        assert_eq!(d.target_agent_id, None);
        assert_eq!(d.confidence, MatchConfidence::Low);
        assert!(!d.ambiguous);
        assert_eq!(d.agent_note, None);

        let fenced = "```json\n{\"actionable\":true,\"summary\":\"Checkout broken\",\"project\":\"#medstone-web\"}\n```";
        let d = parse_triage_json(fenced).unwrap();
        assert!(d.actionable);
        assert_eq!(d.summary, "Checkout broken");
        assert_eq!(d.project.as_deref(), Some("medstone-web"));

        let update = r#"{"actionable":true,"route":"update_agent","summary":"Extra log for MED-412","project":"medstone","target_agent_id":"brisa-1","confidence":"high","ambiguous":false,"agent_note":"Ruben added stacktrace for MED-412."}"#;
        let d = parse_triage_json(update).unwrap();
        assert!(d.actionable);
        assert_eq!(d.route, Some(TriageRoute::UpdateAgent));
        assert_eq!(d.target_agent_id.as_deref(), Some("brisa-1"));
        assert_eq!(d.confidence, MatchConfidence::High);
        assert!(!d.ambiguous);
        assert_eq!(
            d.agent_note.as_deref(),
            Some("Ruben added stacktrace for MED-412.")
        );

        // `route: "new_task"` clears any stray target_agent_id.
        let new_task = r#"{"actionable":true,"route":"new_task","summary":"New ticket MED-500","target_agent_id":"brisa-1","confidence":"high","ambiguous":false}"#;
        let d = parse_triage_json(new_task).unwrap();
        assert_eq!(d.route, Some(TriageRoute::NewTask));
        assert_eq!(d.target_agent_id, None);

        // Non-bool truthy `"ambiguous": "true"` fails closed as ambiguous=true.
        let string_ambig = r#"{"actionable":true,"route":"update_agent","summary":"Maybe","target_agent_id":"brisa-1","confidence":"high","ambiguous":"true"}"#;
        let d = parse_triage_json(string_ambig).unwrap();
        assert!(d.ambiguous);
    }

    #[test]
    fn extract_strong_refs_finds_tickets_prs_threads_and_skips_technical_tokens() {
        let mut refs = BTreeSet::new();
        extract_strong_refs_from_text(
            "Check https://linear.app/team/issue/MED-412/fix-login, sentence JIRA-99., PR #88, PR-42, pull/91 on thread:1798165837.596039, ignore UTF-8, GPT-4, SHA-256, claude-haiku-4.5, error-500, status-404, line-42, port-8080, brisa-1a2b, and work-123-abc",
            &mut refs,
        );
        assert!(refs.contains("ticket:med-412"), "{refs:?}");
        assert!(refs.contains("ticket:jira-99"), "{refs:?}");
        assert!(refs.contains("pr:88"), "{refs:?}");
        assert!(refs.contains("pr:42"), "{refs:?}");
        assert!(refs.contains("pr:91"), "{refs:?}");
        assert!(refs.contains("thread:1798165837.596039"), "{refs:?}");
        for ignored in [
            "utf-8",
            "gpt-4",
            "sha-256",
            "haiku",
            "error-500",
            "status-404",
            "line-42",
            "port-8080",
            "brisa",
            "work-123",
        ] {
            assert!(
                !refs.iter().any(|r| r.contains(ignored)),
                "must ignore {ignored}: {refs:?}"
            );
        }

        // GitHub issue_comment & pull_request.head.ref extraction.
        let mut gh_refs = BTreeSet::new();
        extract_strong_refs_from_event(
            &json!({
                "pull_request": { "number": 77, "head": { "ref": "fix/MED-610-auth" } },
                "issue": { "number": 77, "pull_request": {}, "title": "Auth bug" },
                "comment": { "body": "Also see JIRA-12." }
            }),
            &mut gh_refs,
        );
        assert!(gh_refs.contains("pr:77"), "{gh_refs:?}");
        assert!(gh_refs.contains("ticket:med-610"), "{gh_refs:?}");
        assert!(gh_refs.contains("ticket:jira-12"), "{gh_refs:?}");
    }

    fn sample_agent(id: &str, name: &str, folder: &str, status: AgentStatus, task: &str) -> Agent {
        Agent {
            id: id.into(),
            name: name.into(),
            folder: folder.into(),
            provider: "anthropic".into(),
            model: None,
            effort: None,
            task: task.into(),
            status,
            started_at: 100,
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
        }
    }

    #[test]
    fn collect_active_agent_candidates_filters_ineligible_and_scopes_by_project() {
        let mut state = WorkspaceState::default();
        state.settings.projects = vec![
            Project {
                id: "medstone".into(),
                name: "Medstone".into(),
                path: "/tmp/medstone".into(),
                instructions: String::new(),
            },
            Project {
                id: "shield".into(),
                name: "Shield".into(),
                path: "/tmp/shield".into(),
                instructions: String::new(),
            },
        ];
        let mut running_med = sample_agent(
            "brisa-1",
            "Brisa",
            "medstone",
            AgentStatus::Running,
            "Fix MED-412 login",
        );
        running_med.started_at = 200;
        let mut planning_med = sample_agent(
            "tito-2",
            "Tito",
            "medstone",
            AgentStatus::Planning,
            "Investigate MED-415 export",
        );
        planning_med.started_at = 150;
        let gate_med = sample_agent(
            "nori-3",
            "Nori",
            "medstone",
            AgentStatus::Gate,
            "Migration MED-416",
        );
        let done_med = sample_agent(
            "milo-4",
            "Milo",
            "medstone",
            AgentStatus::Done,
            "Done MED-410",
        );
        let mut archived_med = sample_agent(
            "sora-5",
            "Sora",
            "medstone",
            AgentStatus::Running,
            "Archived MED-411",
        );
        archived_med.archived = true;
        let mut sub_med = sample_agent(
            "paco-6",
            "Paco",
            "medstone",
            AgentStatus::Running,
            "Subagent MED-412",
        );
        sub_med.parent = Some("brisa-1".into());
        let mut bot_med = sample_agent(
            "bot-sol",
            "Sol",
            "medstone",
            AgentStatus::Running,
            "Bot task",
        );
        bot_med.bot = Some(mh_protocol::agents::BotConfig::default());
        let running_other = sample_agent(
            "kira-7",
            "Kira",
            "shield",
            AgentStatus::Running,
            "Shield RLS audit",
        );
        state.agents.agents = vec![
            running_med,
            planning_med,
            gate_med,
            done_med,
            archived_med,
            sub_med,
            bot_med,
            running_other,
        ];

        let scoped = Watcher {
            id: "slack-medstone".into(),
            target_project: Some("medstone".into()),
            update_active_agents: true,
            ..Watcher::default()
        };
        let ids: Vec<String> = collect_active_agent_candidates(&state, &scoped)
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(ids, vec!["brisa-1", "tito-2"]);

        let unscoped = Watcher {
            id: "slack-all".into(),
            target_project: None,
            update_active_agents: true,
            ..Watcher::default()
        };
        let all_ids: Vec<String> = collect_active_agent_candidates(&state, &unscoped)
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(all_ids, vec!["brisa-1", "tito-2", "kira-7"]);

        let disabled = Watcher {
            update_active_agents: false,
            ..scoped
        };
        assert!(collect_active_agent_candidates(&state, &disabled).is_empty());
    }

    #[test]
    fn resolve_active_agent_target_blocks_ambiguity_low_confidence_and_strong_ref_conflicts() {
        let projects = vec![Project {
            id: "medstone".into(),
            name: "Medstone".into(),
            path: "/tmp/medstone".into(),
            instructions: String::new(),
        }];
        let watcher = Watcher {
            id: "slack-medstone".into(),
            name: "Slack Medstone".into(),
            target_project: Some("medstone".into()),
            update_active_agents: true,
            ..Watcher::default()
        };
        let c1 = candidate_from_agent(&sample_agent(
            "brisa-1",
            "Brisa",
            "medstone",
            AgentStatus::Running,
            "Fix MED-101 checkout crash",
        ));
        let c2 = candidate_from_agent(&sample_agent(
            "tito-2",
            "Tito",
            "medstone",
            AgentStatus::Running,
            "Review MED-202 invoice export",
        ));
        let candidates = vec![c1, c2];

        // High-confidence unambiguous match on MED-202 -> accepted.
        let ok_decision = TriageDecision {
            actionable: true,
            summary: "Extra detail for MED-202".into(),
            project: Some("medstone".into()),
            route: Some(TriageRoute::UpdateAgent),
            target_agent_id: Some("tito-2".into()),
            confidence: MatchConfidence::High,
            ambiguous: false,
            agent_note: Some("Include CSV totals in MED-202.".into()),
        };
        let event_202 = vec![json!({ "event": { "text": "Also check MED-202 CSV totals" } })];
        let matched =
            resolve_active_agent_target(&watcher, &ok_decision, &event_202, &candidates, &projects)
                .unwrap();
        assert_eq!(matched.id, "tito-2");

        // Medium confidence -> rejected.
        let med_conf = TriageDecision {
            confidence: MatchConfidence::Medium,
            ..ok_decision.clone()
        };
        assert_eq!(
            resolve_active_agent_target(&watcher, &med_conf, &event_202, &candidates, &projects),
            Err(ActiveAgentSkipReason::InsufficientConfidence)
        );

        // Explicit ambiguous flag -> rejected.
        let ambig = TriageDecision {
            ambiguous: true,
            ..ok_decision.clone()
        };
        assert_eq!(
            resolve_active_agent_target(&watcher, &ambig, &event_202, &candidates, &projects),
            Err(ActiveAgentSkipReason::AmbiguousFlag)
        );

        // Strong-ref conflict: event explicitly names MED-202 (Tito), LLM mistakenly picks Brisa (MED-101) -> blocked!
        let wrong_agent = TriageDecision {
            target_agent_id: Some("brisa-1".into()),
            ..ok_decision.clone()
        };
        assert_eq!(
            resolve_active_agent_target(&watcher, &wrong_agent, &event_202, &candidates, &projects),
            Err(ActiveAgentSkipReason::StrongRefConflict)
        );

        // Mixed batch mentioning both MED-101 and MED-202 -> blocked as multi-candidate ambiguous!
        let mixed = vec![
            json!({ "event": { "text": "Update on MED-101" } }),
            json!({ "event": { "text": "And also check MED-202" } }),
        ];
        assert_eq!(
            resolve_active_agent_target(&watcher, &ok_decision, &mixed, &candidates, &projects),
            Err(ActiveAgentSkipReason::AmbiguousMultiCandidate)
        );

        // Project mismatch -> blocked.
        let wrong_project = TriageDecision {
            project: Some("shield".into()),
            ..ok_decision.clone()
        };
        assert_eq!(
            resolve_active_agent_target(
                &watcher,
                &wrong_project,
                &event_202,
                &candidates,
                &projects
            ),
            Err(ActiveAgentSkipReason::ProjectMismatch)
        );

        // Missing or non-UpdateAgent route -> blocked even with high confidence and target_agent_id.
        let missing_route = TriageDecision {
            route: None,
            ..ok_decision.clone()
        };
        assert_eq!(
            resolve_active_agent_target(
                &watcher,
                &missing_route,
                &event_202,
                &candidates,
                &projects
            ),
            Err(ActiveAgentSkipReason::RouteNotUpdateAgent)
        );

        // Untracked ticket hallucination (event mentions MED-500, chosen agent works on MED-202) -> blocked.
        let event_500 = vec![json!({ "event": { "text": "Please review MED-500." } })];
        assert_eq!(
            resolve_active_agent_target(&watcher, &ok_decision, &event_500, &candidates, &projects),
            Err(ActiveAgentSkipReason::UntrackedWorkItemRef)
        );

        // Mixed batch: tracked MED-202 + untracked new MED-500 -> blocked so MED-500 is not lost!
        let mixed_new = vec![
            json!({ "event": { "text": "Extra note on MED-202" } }),
            json!({ "event": { "text": "And new ticket MED-500" } }),
        ];
        assert_eq!(
            resolve_active_agent_target(&watcher, &ok_decision, &mixed_new, &candidates, &projects),
            Err(ActiveAgentSkipReason::UntrackedWorkItemRef)
        );

        // Mid-triage watcher target_project narrowing -> blocked.
        let narrowed_watcher = Watcher {
            target_project: Some("shield".into()),
            ..watcher.clone()
        };
        assert_eq!(
            resolve_active_agent_target(
                &narrowed_watcher,
                &ok_decision,
                &event_202,
                &candidates,
                &projects
            ),
            Err(ActiveAgentSkipReason::ProjectMismatch)
        );
    }

    #[test]
    fn watcher_system_includes_evaluator_profile_and_raw_preference() {
        let mut settings = mh_protocol::settings::State::default();
        settings.agents.push(mh_protocol::settings::AgentProfile {
            id: "triager".into(),
            name: "Triager".into(),
            provider: "anthropic".into(),
            model: "claude-haiku-4-5".into(),
            effort: "low".into(),
            instructions: "Drop bot noise immediately.".into(),
            default_project: None,
            avatar: mh_protocol::settings::Avatar::default(),
        });
        let watcher = Watcher {
            id: "w-1".into(),
            name: "Sentry".into(),
            enabled: true,
            source: WatcherSource::Sentry,
            connector: "sentry".into(),
            filter: String::new(),
            events: Vec::new(),
            channels: Vec::new(),
            debounce_secs: 30,
            poll_secs: 30,
            provider: String::new(),
            model: String::new(),
            effort: String::new(),
            routing: WatcherRouting::NotifyBot,
            bot_id: Some("bot-sol".into()),
            evaluator_agent: Some("triager".into()),
            summarize: false,
            update_active_agents: true,
            target_project: None,
            instructions: "Escalate 5xx spikes.".into(),
            has_secret: false,
            status: WatcherStatus::Idle,
            grouped_events: 0,
            passed_count: 0,
            filtered_count: 0,
            recent_decisions: Vec::new(),
            last_summary: None,
            escalated_to: None,
            routed_agent: None,
            last_event_at: None,
            last_evaluated_at: None,
        };
        settings.rules.text = "Legacy workspace rule must not be injected.".into();
        let sys = watcher_system(&settings, &watcher, false);
        assert!(sys.contains("Evaluator agent profile (Triager):"));
        assert!(sys.contains("Drop bot noise immediately."));
        assert!(sys.contains("preserve concrete raw event details"));
        assert!(!sys.contains("Owner rules:"));
        assert!(!sys.contains("Legacy workspace rule must not be injected."));
    }
}
