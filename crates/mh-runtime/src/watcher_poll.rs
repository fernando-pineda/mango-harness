use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::DateTime;
use mh_protocol::Event as AnyEvent;
use mh_protocol::connectors::{GatewayStatus, Server, Watcher, WatcherSource};
use reqwest::header;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::{Runtime, lock, unique};

pub(crate) const MAX_POLL_SECS: u64 = 3600;
pub(crate) const MAX_BACKOFF_SECS: u64 = 600;

const SEARCH_OVERLAP_SECS: u64 = 15;
const MAX_MESSAGES_PER_POLL: usize = 50;
const MAX_SEEN_KEYS: usize = 500;
const MAX_SEARCH_PAGES: usize = 5;
const MAX_FALLBACK_CHANNELS: usize = 20;
const IDLE_WATERMARK_ADVANCE_SECS: u64 = 300;
const IDLE_WATERMARK_LAG_SECS: u64 = 60;
const HTTP_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const HTTP_REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const MCP_PROTOCOL_VERSION: &str = "2025-06-18";

/// Hard defense-in-depth allowlist: watcher polling may ONLY call read-only Slack tools.
/// Sending, scheduling, or mutating Slack tools can never be invoked from the poller.
const READ_ONLY_SLACK_TOOLS: &[&str] = &[
    "slack_read_user_profile",
    "slack_search_public_and_private",
    "slack_list_user_channels",
    "slack_read_channel",
    "slack_read_thread",
    "slack_search_users",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PollOutcome {
    Initialized {
        owner_user_id: String,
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
    fn key(channel: &str, ts: &str) -> String {
        format!("{channel}:{ts}")
    }

    fn has_seen(&self, channel: &str, ts: &str) -> bool {
        let key = Self::key(channel, ts);
        self.seen.iter().any(|existing| existing == &key)
    }

    fn remember(&mut self, channel: &str, ts: &str) {
        let key = Self::key(channel, ts);
        if self.seen.iter().any(|existing| existing == &key) {
            return;
        }
        self.seen.push(key);
        if self.seen.len() > MAX_SEEN_KEYS {
            let excess = self.seen.len() - MAX_SEEN_KEYS;
            self.seen.drain(0..excess);
        }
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct SlackChannel {
    id: String,
    name: String,
    channel_type: String,
}

struct McpSession {
    url: String,
    session_id: Option<String>,
    next_id: u64,
}

struct McpClient {
    http: reqwest::Client,
    session: tokio::sync::Mutex<Option<McpSession>>,
}

impl McpClient {
    fn new() -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(HTTP_CONNECT_TIMEOUT)
            .timeout(HTTP_REQUEST_TIMEOUT)
            .no_proxy()
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            session: tokio::sync::Mutex::new(None),
        }
    }

    async fn call_tool(
        &self,
        gateway_url: &str,
        server_id: &str,
        tool_name: &str,
        arguments: Value,
    ) -> Result<Value, String> {
        if !READ_ONLY_SLACK_TOOLS.contains(&tool_name) {
            return Err(format!("refused non-read-only tool {tool_name}"));
        }
        let full_name = format!("{server_id}__{tool_name}");
        for attempt in 0..2 {
            let (session_id, id) = self.ensure_session(gateway_url).await?;
            match self
                .post_tool_call(
                    gateway_url,
                    session_id.as_deref(),
                    id,
                    &full_name,
                    &arguments,
                )
                .await
            {
                Ok(value) => return Ok(value),
                Err(CallError::StaleSession(reason)) if attempt == 0 => {
                    tracing::debug!(
                        server = %server_id,
                        tool = %tool_name,
                        reason = %reason,
                        "resetting watcher MCP session after stale session response"
                    );
                    *self.session.lock().await = None;
                }
                Err(CallError::StaleSession(reason) | CallError::Fatal(reason)) => {
                    return Err(reason);
                }
            }
        }
        Err("MCP tool call retry exhausted".to_owned())
    }

    async fn ensure_session(&self, gateway_url: &str) -> Result<(Option<String>, u64), String> {
        let mut guard = self.session.lock().await;
        if let Some(session) = guard.as_mut()
            && session.url == gateway_url
        {
            session.next_id = session.next_id.saturating_add(1);
            return Ok((session.session_id.clone(), session.next_id));
        }

        let response = self
            .http
            .post(gateway_url)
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
        let body = response
            .text()
            .await
            .map_err(|err| format!("MCP initialize read failed: {}", err.without_url()))?;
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

        // Best-effort initialized notification required by strict MCP servers.
        let mut notify = self
            .http
            .post(gateway_url)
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
        *guard = Some(McpSession {
            url: gateway_url.to_owned(),
            session_id: session_id.clone(),
            next_id,
        });
        Ok((session_id, next_id))
    }

    async fn post_tool_call(
        &self,
        gateway_url: &str,
        session_id: Option<&str>,
        id: u64,
        full_name: &str,
        arguments: &Value,
    ) -> Result<Value, CallError> {
        let mut req = self
            .http
            .post(gateway_url)
            .header(header::ACCEPT, "application/json, text/event-stream")
            .json(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": {
                    "name": full_name,
                    "arguments": arguments,
                }
            }));
        if let Some(sid) = session_id {
            req = req.header("mcp-session-id", sid);
        }
        let response = req.send().await.map_err(|err| {
            CallError::Fatal(format!("MCP request failed: {}", err.without_url()))
        })?;
        let status = response.status();
        let body = response.text().await.map_err(|err| {
            CallError::Fatal(format!("MCP response read failed: {}", err.without_url()))
        })?;
        if matches!(status.as_u16(), 400 | 404) && session_id.is_some() {
            return Err(CallError::StaleSession(format!("HTTP {}", status.as_u16())));
        }
        if !status.is_success() {
            return Err(CallError::Fatal(format!(
                "MCP tool {full_name} returned HTTP {}",
                status.as_u16()
            )));
        }
        let reply = parse_jsonrpc_body(&body, id).map_err(CallError::Fatal)?;
        if let Some(error) = reply.get("error") {
            let msg = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("MCP tool error");
            if session_id.is_some() && msg.to_ascii_lowercase().contains("session") {
                return Err(CallError::StaleSession(msg.to_owned()));
            }
            return Err(CallError::Fatal(format!("{full_name}: {msg}")));
        }
        let result = reply.get("result").unwrap_or(&Value::Null);
        if result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            let msg =
                extract_tool_text(result).unwrap_or_else(|| "tool returned isError".to_owned());
            return Err(CallError::Fatal(format!("{full_name}: {msg}")));
        }
        if let Some(structured) = result.get("structuredContent")
            && !structured.is_null()
        {
            return Ok(structured.clone());
        }
        if let Some(text) = extract_tool_text(result) {
            if let Ok(parsed) = serde_json::from_str::<Value>(&text) {
                return Ok(parsed);
            }
            return Ok(Value::String(text));
        }
        Ok(result.clone())
    }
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
    fallback.ok_or_else(|| "invalid JSON-RPC response from MCP gateway".to_owned())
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
    // Subtract 1 day so workspace timezone offsets never exclude today's messages;
    // the exact Unix-second `after` parameter performs sub-day filtering.
    let date_secs = after_unix_secs.saturating_sub(86_400) as i64;
    DateTime::from_timestamp(date_secs, 0)
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "1970-01-01".to_owned())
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
    // Skip preamble before the first `### Result `.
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

fn parse_user_channels(value: &Value) -> Vec<SlackChannel> {
    if let Some(obj) = value.as_object() {
        if let Some(arr) = obj.get("channels").and_then(Value::as_array) {
            return arr
                .iter()
                .filter_map(|ch| {
                    let id = ch.get("id").and_then(Value::as_str)?.trim().to_owned();
                    let name = ch
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    let channel_type = if ch.get("is_im").and_then(Value::as_bool).unwrap_or(false)
                        || id.starts_with('D')
                    {
                        "im".to_owned()
                    } else if ch.get("is_mpim").and_then(Value::as_bool).unwrap_or(false) {
                        "mpim".to_owned()
                    } else {
                        ch.get("type")
                            .and_then(Value::as_str)
                            .unwrap_or("im")
                            .to_owned()
                    };
                    Some(SlackChannel {
                        id,
                        name,
                        channel_type,
                    })
                })
                .collect();
        }
        if let Some(text) = obj.get("result").and_then(Value::as_str) {
            return parse_user_channels_markdown(text);
        }
    }
    if let Some(text) = value.as_str() {
        return parse_user_channels_markdown(text);
    }
    Vec::new()
}

fn parse_user_channels_markdown(markdown: &str) -> Vec<SlackChannel> {
    let mut channels = Vec::new();
    let mut sections = markdown.split("### ");
    let _ = sections.next();
    for section in sections {
        let mut lines = section.lines();
        let name = lines.next().unwrap_or("").trim().to_owned();
        let mut id = String::new();
        let mut channel_type = "im".to_owned();
        for line in lines {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("- **ID:**") {
                id = rest.trim().to_owned();
            } else if let Some(rest) = trimmed.strip_prefix("- **Type:**") {
                let lower = rest.trim().to_ascii_lowercase();
                if lower.contains("group") || lower.contains("mpim") {
                    channel_type = "mpim".to_owned();
                } else if lower.contains("direct") || lower.contains("im") {
                    channel_type = "im".to_owned();
                }
            }
        }
        if !id.is_empty() {
            channels.push(SlackChannel {
                id,
                name,
                channel_type,
            });
        }
    }
    channels
}

fn parse_channel_history(
    value: &Value,
    channel_id: &str,
    channel_name: &str,
    channel_type: &str,
) -> Vec<SlackMessage> {
    if let Some(obj) = value.as_object() {
        if let Some(arr) = obj.get("messages").and_then(Value::as_array) {
            return arr
                .iter()
                .filter_map(|item| {
                    let mut m = item.clone();
                    if let Some(map) = m.as_object_mut() {
                        map.entry("channel").or_insert_with(|| json!(channel_id));
                        map.entry("channel_name")
                            .or_insert_with(|| json!(channel_name));
                        map.entry("channel_type")
                            .or_insert_with(|| json!(channel_type));
                    }
                    parse_json_message(&m, channel_type)
                })
                .collect();
        }
        if let Some(text) = obj.get("messages").and_then(Value::as_str) {
            return parse_channel_history_markdown(text, channel_id, channel_name, channel_type);
        }
        if let Some(result) = obj.get("result") {
            return parse_channel_history(result, channel_id, channel_name, channel_type);
        }
    }
    if let Some(text) = value.as_str() {
        return parse_channel_history_markdown(text, channel_id, channel_name, channel_type);
    }
    Vec::new()
}

fn parse_channel_history_markdown(
    markdown: &str,
    channel_id: &str,
    channel_name: &str,
    channel_type: &str,
) -> Vec<SlackMessage> {
    let mut out = Vec::new();
    let mut blocks = markdown.split("=== Message from ");
    let _ = blocks.next();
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
            channel_name: channel_name.to_owned(),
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

fn resolve_server<'a>(watcher: &Watcher, servers: &'a [Server]) -> Option<&'a Server> {
    let wanted = watcher.connector.trim();
    if wanted.is_empty() || wanted.starts_with('/') {
        return None;
    }
    servers
        .iter()
        .find(|s| s.id.eq_ignore_ascii_case(wanted))
        .or_else(|| servers.iter().find(|s| s.name.eq_ignore_ascii_case(wanted)))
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

fn is_slack_pollable(watcher: &Watcher, server: &Server) -> bool {
    watcher.source == WatcherSource::Slack
        || server
            .tools
            .iter()
            .any(|t| t.enabled && !t.blocked && t.name.starts_with("slack_"))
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
                // If poll_secs was shortened while healthy, clamp the pending deadline immediately.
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
                    // Mark a provisional next_due so the loop doesn't hot-spin while the task runs.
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
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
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
        let Some(server) = resolve_server(&watcher, &connectors.servers).cloned() else {
            return PollOutcome::SkippedNotPollable;
        };
        if !is_slack_pollable(&watcher, &server) {
            return PollOutcome::SkippedNotPollable;
        }
        if connectors.status != GatewayStatus::Ready
            || connectors.gateway_url.is_empty()
            || !server.connected
            || !server.exposed
        {
            return PollOutcome::SkippedDisconnected;
        }

        match self
            .poll_slack_watcher(&watcher, &server, &connectors.gateway_url)
            .await
        {
            Ok(outcome) => outcome,
            Err(err) => PollOutcome::Failed(err),
        }
    }

    async fn poll_slack_watcher(
        self: &Arc<Self>,
        watcher: &Watcher,
        server: &Server,
        gateway_url: &str,
    ) -> Result<PollOutcome, String> {
        let mut cursor = self.load_cursor(&watcher.id);
        let connector_changed = cursor
            .as_ref()
            .is_some_and(|c| !c.connector.is_empty() && c.connector != server.id);

        if cursor.is_none() || connector_changed {
            let owner_user_id = self.discover_slack_owner_id(gateway_url, server).await?;
            let now_ts = now_slack_ts(self.host.options.clock);
            let initial = WatcherCursor {
                connector: server.id.clone(),
                owner_user_id: Some(owner_user_id.clone()),
                started_at_ts: now_ts.clone(),
                last_ts: now_ts.clone(),
                seen: Vec::new(),
            };
            self.save_cursor(&watcher.id, initial)?;
            return Ok(PollOutcome::Initialized {
                owner_user_id,
                cursor_ts: now_ts,
            });
        }

        let mut cursor = cursor.take().expect("cursor checked above");
        let mut cursor_dirty = false;
        if cursor.connector != server.id {
            cursor.connector = server.id.clone();
            cursor_dirty = true;
        }
        let owner_user_id = match cursor.owner_user_id.clone() {
            Some(id) if is_valid_slack_user_id(&id) => id,
            _ => {
                let id = self.discover_slack_owner_id(gateway_url, server).await?;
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

        // Fetch DMs/MPIMs and channel @mentions deterministically via MCP.
        let mut candidates: Vec<(SlackMessage, &'static str)> = Vec::new();
        let mut search_truncated = false;
        let date_filter = Some(format!("after:{}", format_after_date(after_secs)));
        if server_has_tool(server, "slack_search_public_and_private") {
            let (dms, dm_truncated) = self
                .search_slack_messages(
                    gateway_url,
                    &server.id,
                    "im,mpim",
                    Vec::new(),
                    date_filter.clone(),
                    after_secs,
                    "im",
                )
                .await?;
            search_truncated |= dm_truncated;
            for msg in dms {
                candidates.push((msg, "message"));
            }

            let (mentions, mention_truncated) = self
                .search_slack_messages(
                    gateway_url,
                    &server.id,
                    "public_channel,private_channel",
                    vec![format!("<@{owner_user_id}>")],
                    date_filter,
                    after_secs,
                    "channel",
                )
                .await?;
            search_truncated |= mention_truncated;
            for msg in mentions {
                candidates.push((msg, "app_mention"));
            }
        } else if server_has_tool(server, "slack_list_user_channels")
            && server_has_tool(server, "slack_read_channel")
        {
            let dms = self
                .fallback_poll_slack_dms(gateway_url, &server.id, &after_secs.to_string())
                .await?;
            for msg in dms {
                candidates.push((msg, "message"));
            }
        } else {
            return Err(format!(
                "Slack connector {} has no enabled search or channel-read tools",
                server.id
            ));
        }

        // Order oldest-first so batch caps advance the cursor chronologically without skipping gaps.
        candidates.sort_by(|(a, _), (b, _)| {
            compare_slack_ts(&a.ts, &b.ts).then_with(|| a.channel.cmp(&b.channel))
        });

        let mut batch_keys: HashSet<String> = HashSet::new();
        let mut to_emit: Vec<(SlackMessage, &'static str)> = Vec::new();
        let mut skipped_duplicates = 0usize;

        for (msg, event_type) in candidates {
            // Only accept messages strictly newer than initial startup timestamp.
            if compare_slack_ts(&msg.ts, &cursor.started_at_ts) != Ordering::Greater {
                continue;
            }
            // Ignore owner's own messages and bots.
            if msg.user == owner_user_id || is_bot_message(&msg) {
                continue;
            }
            // For channels, enforce an explicit @mention of the owner (no channel noise).
            if event_type == "app_mention" && !mentions_user(&msg.text, &owner_user_id) {
                continue;
            }
            let key = WatcherCursor::key(&msg.channel, &msg.ts);
            if cursor.has_seen(&msg.channel, &msg.ts) || !batch_keys.insert(key) {
                skipped_duplicates += 1;
                continue;
            }
            to_emit.push((msg, event_type));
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
            // Only advance the idle watermark when all search pages were exhausted with no
            // unread candidates, so filtered noise behind a page cap never skips real messages.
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

        for (msg, event_type) in to_emit {
            let payload = build_slack_event_payload(&server.id, event_type, &msg);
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
        gateway_url: &str,
        server: &Server,
    ) -> Result<String, String> {
        if server_has_tool(server, "slack_read_user_profile") {
            let reply = self
                .watchers
                .poll
                .mcp
                .call_tool(
                    gateway_url,
                    &server.id,
                    "slack_read_user_profile",
                    json!({}),
                )
                .await?;
            if let Some(id) = parse_owner_user_id(&reply) {
                return Ok(id);
            }
        }
        // Fallback: some Slack MCP tool descriptions embed "user_id is U...".
        for tool in &server.tools {
            if let Some(id) = extract_owner_id_from_description(&tool.description) {
                return Ok(id);
            }
        }
        Err(format!(
            "could not determine logged-in Slack user_id for connector {}",
            server.id
        ))
    }

    #[allow(clippy::too_many_arguments)]
    async fn search_slack_messages(
        &self,
        gateway_url: &str,
        server_id: &str,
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
                .call_tool(
                    gateway_url,
                    server_id,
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
        gateway_url: &str,
        server_id: &str,
        oldest_ts: &str,
    ) -> Result<Vec<SlackMessage>, String> {
        let list_reply = self
            .watchers
            .poll
            .mcp
            .call_tool(
                gateway_url,
                server_id,
                "slack_list_user_channels",
                json!({
                    "types": "im,mpim",
                    "exclude_archived": true,
                    "limit": MAX_FALLBACK_CHANNELS,
                }),
            )
            .await?;
        let channels = parse_user_channels(&list_reply);
        let mut all = Vec::new();
        for ch in channels.into_iter().take(MAX_FALLBACK_CHANNELS) {
            let hist_reply = self
                .watchers
                .poll
                .mcp
                .call_tool(
                    gateway_url,
                    server_id,
                    "slack_read_channel",
                    json!({
                        "channel_id": ch.id,
                        "oldest": oldest_ts,
                        "limit": 50,
                    }),
                )
                .await?;
            all.extend(parse_channel_history(
                &hist_reply,
                &ch.id,
                &ch.name,
                &ch.channel_type,
            ));
        }
        Ok(all)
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
            // Stop scheduling timers for non-MCP/disabled watchers until config or servers change.
            entry.consecutive_errors = 0;
            entry.disconnected = false;
            entry.waiting_for_change = true;
            entry.last_error = None;
        }
        PollOutcome::SkippedDisconnected => {
            // Do not treat disconnected connectors as errors or spam logs.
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
    async fn mcp_client_refuses_non_read_only_slack_tools() {
        let client = McpClient::new();
        for forbidden in [
            "slack_send_message",
            "slack_schedule_message",
            "slack_send_message_draft",
            "slack_add_reaction",
        ] {
            let err = client
                .call_tool(
                    "http://127.0.0.1:1/mcp",
                    "winlabs-slack",
                    forbidden,
                    json!({}),
                )
                .await
                .unwrap_err();
            assert!(
                err.contains("refused non-read-only tool"),
                "{forbidden}: {err}"
            );
        }
    }
}
