use std::collections::HashMap;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mh_core::{BoxFuture, Domain, DomainError, Sender};
use mh_protocol::Event as AnyEvent;
use mh_protocol::connectors::{
    Command, DEFAULT_WATCHER_POLL_SECS, Event, SLACK_EVENT_CHANNEL_MESSAGES, SLACK_EVENT_DM,
    SLACK_EVENT_MENTION, Watcher, WatcherConfig, WatcherRouting, WatcherSource, WatcherStatus,
};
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
const DEFAULT_DEBOUNCE_SECS: u64 = 30;
const MAX_DEBOUNCE_SECS: u64 = 3600;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IngestOutcome {
    Queued { grouped_events: u64 },
    IgnoredDisabled,
    IgnoredFiltered,
    NotFound,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TriageDecision {
    pub actionable: bool,
    pub summary: String,
    pub project: Option<String>,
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
        sender: Sender,
        command: Self::Command,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            if sender != Sender::Owner
                && !matches!(&sender, Sender::Agent(id) if id == crate::CHIEF)
            {
                return Err(DomainError::Invalid(
                    "agents cannot change watchers".to_owned(),
                ));
            }
            self.0.handle_watcher_command(command)
        })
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
    Ok(TriageDecision {
        actionable,
        summary,
        project,
    })
}

fn watcher_system(settings: &mh_protocol::settings::State, watcher: &Watcher) -> String {
    let mut sections = vec![
        "You are an event watcher for Mango Harness.\n\
         You have access to Mango's global MCP tools (`connectors`) to inspect context or take safe follow-up actions according to the owner's rules and watcher instructions (for example, saving a draft reply with `slack_send_message_draft` when nothing needs to be delegated as a task or fix).\n\
         Hard rule: NEVER send or schedule Slack messages directly by any means — drafts only (`slack_send_message_draft`). Never print secrets.\n\
         If you already handled the event yourself (e.g. saved a draft) and no task or fix needs Chief delegation, return `\"actionable\": false` with a concise summary of what you did."
            .to_owned(),
    ];
    let rules = settings.rules.text.trim();
    if !rules.is_empty() {
        sections.push(format!("Owner rules:\n{rules}"));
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

fn triage_prompt(watcher: &Watcher, events: &[Value]) -> String {
    let mut lines = String::new();
    lines.push_str(
        "Evaluate the grouped incoming events, run any appropriate global MCP tools per your rules/instructions, and decide whether the Chief should be notified.\n\
         Your final message MUST be JSON ONLY (no prose, no markdown): \
         {\"actionable\": true|false, \"summary\": \"short reason or action taken under 120 chars\", \"project\": \"optional folder id or null\"}.\n\n",
    );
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
            routing: config.routing,
            target_project,
            instructions,
            has_secret: secret.as_ref().is_some_and(|s| !s.is_empty()),
            status: existing.map_or(WatcherStatus::Idle, |r| r.watcher.status),
            grouped_events: existing.map_or(0, |r| r.watcher.grouped_events),
            last_summary: existing.and_then(|r| r.watcher.last_summary.clone()),
            escalated_to: existing.and_then(|r| r.watcher.escalated_to.clone()),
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
        let result = self.evaluate_watcher_with_provider(&watcher, &batch).await;
        self.finish_watcher_triage(id, batch.len() as u64, result);
    }

    pub(crate) async fn flush_watcher(&self, id: &str) -> Option<(Watcher, Option<String>)> {
        let batch = {
            let mut pending = lock(&self.watchers.pending);
            pending.remove(id).map(|b| b.events).unwrap_or_default()
        };
        if batch.is_empty() {
            return None;
        }
        let watcher = self.mark_evaluating(id, batch.len() as u64)?;
        let result = self.evaluate_watcher_with_provider(&watcher, &batch).await;
        self.finish_watcher_triage(id, batch.len() as u64, result)
    }

    pub(crate) async fn flush_watcher_with<F>(
        &self,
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
        let result = evaluator(watcher.clone(), batch.clone());
        self.finish_watcher_triage(id, batch.len() as u64, result)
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
    ) -> Result<TriageDecision, String> {
        let provider = if watcher.provider.is_empty() {
            self.host.default_provider()
        } else {
            watcher.provider.clone()
        };
        let settings = self.host.ctx.hub.snapshot().settings;
        let system = watcher_system(&settings, watcher);
        let cwd = watcher_cwd(&self.host.ctx.data_dir, &settings, watcher)?;
        let mut shot = OneShots::on(self.host.clone())
            .open_watcher(&provider, &watcher.model, &watcher.effort, &system, cwd)
            .await
            .map_err(|err| format!("triage unavailable: {err}"))?;
        let prompt = triage_prompt(watcher, events);
        let reply = shot.ask(&prompt).await;
        shot.close().await;
        let text = reply.map_err(|err| format!("triage failed: {err}"))?;
        parse_triage_json(&text)
    }

    fn finish_watcher_triage(
        &self,
        id: &str,
        count: u64,
        result: Result<TriageDecision, String>,
    ) -> Option<(Watcher, Option<String>)> {
        let now = now_ms();
        let (updated, chief_alert) = {
            let mut records = lock(&self.watchers.records);
            let record = records.get_mut(id)?;
            record.watcher.last_evaluated_at = Some(now);
            record.watcher.grouped_events = count;
            let alert = match result {
                Ok(decision) => {
                    let should_escalate = decision.actionable
                        || record.watcher.routing != WatcherRouting::NotifyChiefIfActionable;
                    record.watcher.last_summary = Some(clamp_summary(&decision.summary));
                    if should_escalate {
                        let dest = record
                            .watcher
                            .target_project
                            .clone()
                            .or(decision.project)
                            .unwrap_or_else(|| "chief".to_owned());
                        record.watcher.status = WatcherStatus::Escalated;
                        record.watcher.escalated_to = Some(dest.clone());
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
                        Some(format!(
                            "[Watcher · {}] ({count} events) {}{project_hint}{directive}",
                            record.watcher.name,
                            clamp_summary(&decision.summary),
                        ))
                    } else {
                        record.watcher.status = WatcherStatus::Dismissed;
                        record.watcher.escalated_to = None;
                        None
                    }
                }
                Err(reason) => {
                    record.watcher.status = WatcherStatus::Error;
                    record.watcher.last_summary = Some(clamp_summary(&reason));
                    record.watcher.escalated_to = None;
                    None
                }
            };
            let snapshot = record.watcher.clone();
            let _ = self.persist_watchers(&records);
            (snapshot, alert)
        };
        self.emit_connector(Event::WatcherUpserted(Box::new(updated.clone())));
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

        let fenced = "```json\n{\"actionable\":true,\"summary\":\"Checkout broken\",\"project\":\"#medstone-web\"}\n```";
        let d = parse_triage_json(fenced).unwrap();
        assert!(d.actionable);
        assert_eq!(d.summary, "Checkout broken");
        assert_eq!(d.project.as_deref(), Some("medstone-web"));
    }
}
