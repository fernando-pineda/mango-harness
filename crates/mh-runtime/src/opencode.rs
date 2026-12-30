use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use mh_protocol::chat::{ActivityKind, ChiefActivity};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;

use crate::host::{Options, canonical_provider};
use crate::session::{SubagentState, describe_opencode_part_tool};

const BUSY_TIMEOUT: Duration = Duration::from_millis(200);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DbStamp {
    db: Option<(u64, Option<SystemTime>)>,
    wal: Option<(u64, Option<SystemTime>)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CompletedTurn {
    pub assistant_ids: Vec<String>,
    pub text: String,
    pub failed: bool,
    pub end_seq: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChildSnapshot {
    pub session_id: String,
    pub title: Option<String>,
    pub state: SubagentState,
    pub activity: Option<ChiefActivity>,
    pub time_created: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SessionPoll {
    pub completed_turns: Vec<CompletedTurn>,
    pub advance_seq: i64,
    pub live_turn_active: bool,
    pub live_activity: Option<ChiefActivity>,
    pub children: Vec<ChildSnapshot>,
}

pub(crate) fn is_opencode_provider(provider: &str) -> bool {
    canonical_provider(provider) == "opencode"
}

pub(crate) fn resolve_db_path(options: &Options) -> Option<PathBuf> {
    if let Some(path) = &options.opencode_db {
        return Some(path.clone());
    }
    let env_var = |key: &str| -> Option<String> {
        if let Some(vars) = &options.env
            && let Some((_, val)) = vars.iter().rev().find(|(k, _)| k == key)
        {
            return (!val.trim().is_empty()).then(|| val.clone());
        }
        std::env::var(key).ok().filter(|v| !v.trim().is_empty())
    };
    if let Some(xdg) = env_var("XDG_DATA_HOME") {
        return Some(PathBuf::from(xdg).join("opencode/opencode.db"));
    }
    let home = env_var("HOME")?;
    Some(PathBuf::from(home).join(".local/share/opencode/opencode.db"))
}

pub(crate) fn db_stamp(path: &Path) -> Option<DbStamp> {
    let meta = std::fs::metadata(path).ok()?;
    let db = Some((meta.len(), meta.modified().ok()));
    let mut wal_os = path.as_os_str().to_os_string();
    wal_os.push("-wal");
    let wal_path = PathBuf::from(wal_os);
    let wal = std::fs::metadata(&wal_path)
        .ok()
        .map(|m| (m.len(), m.modified().ok()));
    Some(DbStamp { db, wal })
}

fn open_readonly(path: &Path) -> Option<Connection> {
    if !path.is_file() {
        return None;
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags).ok()?;
    let _ = conn.busy_timeout(BUSY_TIMEOUT);
    let _ = conn.pragma_update(None, "query_only", true);
    Some(conn)
}

fn session_busy_state(conn: &Connection, session_id: &str) -> Option<(bool, Option<String>)> {
    let row: Option<(Option<i64>, Option<i64>, Option<String>)> = conn
        .query_row(
            "SELECT time_busy, time_idle, idle_outcome FROM session_v2 WHERE id = ?1",
            [session_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .ok()?;
    let (time_busy, time_idle, idle_outcome) = row?;
    let busy = time_busy.unwrap_or(0) > time_idle.unwrap_or(0);
    Some((busy, idle_outcome))
}

/// Computes a safe initial `opencode_last_seq` for an already-existing OpenCode
/// session so historical self-initiated turns are never replayed, while an
/// in-progress self-initiated turn of any length is still captured.
pub(crate) fn baseline_seq(path: &Path, session_id: &str) -> Option<i64> {
    let conn = open_readonly(path)?;
    let (busy, _) = session_busy_state(&conn, session_id)?;
    let max_seq: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(seq), 0) FROM session_message WHERE session_id = ?1",
            [session_id],
            |row| row.get(0),
        )
        .ok()?;
    if busy {
        let last_boundary: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) FROM session_message WHERE session_id = ?1 AND type IN ('idle', 'user')",
                [session_id],
                |row| row.get(0),
            )
            .ok()?;
        let synthetic_start: Option<i64> = conn
            .query_row(
                "SELECT MIN(seq) FROM session_message WHERE session_id = ?1 AND type = 'synthetic' AND seq > ?2",
                rusqlite::params![session_id, last_boundary],
                |row| row.get(0),
            )
            .ok()?;
        if let Some(start) = synthetic_start {
            return Some(start.saturating_sub(1));
        }
    }
    Some(max_seq)
}

/// Returns `true` when OpenCode has at least one active automation bound to `session_id`.
pub(crate) fn has_active_automation(path: &Path, session_id: &str) -> bool {
    let Some(conn) = open_readonly(path) else {
        return false;
    };
    conn.query_row(
        "SELECT 1 FROM automation WHERE session_id = ?1 AND status = 'active' LIMIT 1",
        [session_id],
        |_| Ok(()),
    )
    .optional()
    .ok()
    .flatten()
    .is_some()
}

/// Advances `opencode_last_seq` after a live provider turn completes, stopping right after
/// the messages already delivered over the provider stream (and their immediately trailing
/// `idle` row, if any), without skipping any newer `synthetic` or unseen turn.
pub(crate) fn advance_after_acp_turn(
    path: &Path,
    session_id: &str,
    current_seq: i64,
    seen_ids: &[String],
    reply_text: Option<&str>,
) -> Option<i64> {
    let conn = open_readonly(path)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, type, seq FROM session_message WHERE session_id = ?1 AND seq > ?2 ORDER BY seq ASC",
        )
        .ok()?;
    let rows: Vec<(String, String, i64)> = stmt
        .query_map(rusqlite::params![session_id, current_seq], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .ok()?
        .filter_map(Result::ok)
        .collect();
    if rows.is_empty() {
        return Some(current_seq);
    }

    let seen: HashSet<&str> = seen_ids.iter().map(String::as_str).collect();
    let mut matched_idx = None;
    for (idx, (id, kind, _)) in rows.iter().enumerate() {
        if !seen.is_empty() && seen.contains(id.as_str()) {
            matched_idx = Some(idx);
        } else if matched_idx.is_some() && matches!(kind.as_str(), "synthetic" | "user") {
            break;
        }
    }

    // Fallback when provider chunks had no matching `messageId`: match by assistant text
    // ONLY within the first turn (never crossing a later `synthetic` boundary).
    if matched_idx.is_none()
        && let Some(expected) = reply_text.map(str::trim).filter(|t| !t.is_empty())
    {
        for (idx, (id, kind, _)) in rows.iter().enumerate() {
            if idx > 0 && matches!(kind.as_str(), "synthetic" | "user") {
                break;
            }
            if kind == "assistant" {
                let text = read_assistant_text(&conn, session_id, id);
                let trimmed = text.trim();
                if trimmed == expected || trimmed.ends_with(expected) {
                    matched_idx = Some(idx);
                }
            }
        }
    }

    if let Some(idx) = matched_idx {
        let mut end = rows[idx].2;
        if let Some((_, next_kind, next_seq)) = rows.get(idx + 1)
            && next_kind == "idle"
        {
            end = *next_seq;
        }
        return Some(end.max(current_seq));
    }

    // Fallback when a provider turn emitted no `messageId` or text (e.g. tool-only turn):
    // consume a leading `user` turn only once closed by `idle` or a subsequent trigger.
    if rows[0].1 == "user" {
        let mut last_before_next = rows[0].2;
        for (_, kind, seq) in rows.iter().skip(1) {
            match kind.as_str() {
                "synthetic" | "user" => return Some(last_before_next.max(current_seq)),
                "idle" => return Some((*seq).max(current_seq)),
                _ => last_before_next = *seq,
            }
        }
    }

    Some(current_seq)
}

/// Returns `Some(true)` when OpenCode's DB shows the session is idle (not busy)
/// and any observed provider messages are completed, `Some(false)` when still busy
/// or not yet flushed, or `None` when the DB/session is unavailable.
pub(crate) fn is_session_idle_after(
    path: &Path,
    session_id: &str,
    seen_ids: &[String],
) -> Option<bool> {
    let conn = open_readonly(path)?;
    let (busy, _) = session_busy_state(&conn, session_id)?;
    if busy {
        return Some(false);
    }
    if let Some(last_seen) = seen_ids.last() {
        let data: Option<String> = conn
            .query_row(
                "SELECT data FROM session_message WHERE session_id = ?1 AND id = ?2",
                rusqlite::params![session_id, last_seen],
                |row| row.get(0),
            )
            .optional()
            .ok()?;
        let Some(raw) = data else {
            // Message not yet flushed to SQLite; wait rather than ending prematurely.
            return Some(false);
        };
        if let Ok(parsed) = serde_json::from_str::<Value>(&raw)
            && parsed["time"]["completed"].is_null()
        {
            return Some(false);
        }
    }
    Some(true)
}

/// Checks whether a persisted OpenCode session has active background activity
/// (active automations, running child subagents, busy root session, or unread
/// self-initiated turns) and therefore should keep a live worker after restart.
pub(crate) fn has_pending_background_work(
    path: &Path,
    session_id: &str,
    last_seq: Option<i64>,
) -> bool {
    let Some(conn) = open_readonly(path) else {
        return false;
    };
    if let Some((busy, _)) = session_busy_state(&conn, session_id)
        && busy
    {
        return true;
    }
    let has_active_automation = conn
        .query_row(
            "SELECT 1 FROM automation WHERE session_id = ?1 AND status = 'active' LIMIT 1",
            [session_id],
            |_| Ok(()),
        )
        .optional()
        .ok()
        .flatten()
        .is_some();
    if has_active_automation {
        return true;
    }
    let has_running_child = conn
        .query_row(
            "SELECT 1 FROM session_v2 WHERE parent_id = ?1 AND (time_idle IS NULL OR COALESCE(time_busy, 0) > COALESCE(time_idle, 0)) LIMIT 1",
            [session_id],
            |_| Ok(()),
        )
        .optional()
        .ok()
        .flatten()
        .is_some();
    if has_running_child {
        return true;
    }
    if let Some(seq) = last_seq {
        let has_unread_synthetic = conn
            .query_row(
                "SELECT 1 FROM session_message WHERE session_id = ?1 AND seq > ?2 AND type = 'synthetic' LIMIT 1",
                rusqlite::params![session_id, seq],
                |_| Ok(()),
            )
            .optional()
            .ok()
            .flatten()
            .is_some();
        if has_unread_synthetic {
            return true;
        }
    }
    false
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Trigger {
    User,
    Synthetic,
    Unknown,
}

struct AssistantRow {
    id: String,
    completed: bool,
}

struct GroupedTurn {
    trigger: Trigger,
    assistant_msgs: Vec<AssistantRow>,
    end_seq: i64,
    closed_by_idle: bool,
    closed_by_next_trigger: bool,
    idle_outcome: Option<String>,
}

fn assistant_completed(data_json: &str) -> bool {
    serde_json::from_str::<Value>(data_json)
        .ok()
        .is_some_and(|v| !v["time"]["completed"].is_null())
}

fn idle_outcome(data_json: &str) -> Option<String> {
    serde_json::from_str::<Value>(data_json)
        .ok()
        .and_then(|v| v["outcome"].as_str().map(str::to_owned))
}

fn read_assistant_text(conn: &Connection, session_id: &str, message_id: &str) -> String {
    let Ok(mut stmt) = conn.prepare(
        "SELECT data FROM session_part WHERE session_id = ?1 AND message_id = ?2 AND type = 'text' ORDER BY ordinal ASC",
    ) else {
        return String::new();
    };
    let mut out = String::new();
    if let Ok(rows) = stmt.query_map(rusqlite::params![session_id, message_id], |row| {
        row.get::<_, String>(0)
    }) {
        for raw in rows.flatten() {
            if let Ok(parsed) = serde_json::from_str::<Value>(&raw)
                && let Some(text) = parsed["text"].as_str()
            {
                out.push_str(text);
            }
        }
    }
    out
}

fn latest_message_activity(
    conn: &Connection,
    session_id: &str,
    message_id: &str,
) -> Option<ChiefActivity> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT type, data FROM session_part WHERE session_id = ?1 AND message_id = ?2 ORDER BY ordinal DESC LIMIT 1",
            rusqlite::params![session_id, message_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .ok()?;
    let (kind, raw) = row?;
    match kind.as_str() {
        "reasoning" => Some(ChiefActivity {
            kind: ActivityKind::Thinking,
            target: None,
        }),
        "text" => Some(ChiefActivity {
            kind: ActivityKind::Replying,
            target: None,
        }),
        "tool" => serde_json::from_str::<Value>(&raw)
            .ok()
            .and_then(|v| describe_opencode_part_tool(&v)),
        _ => None,
    }
}

fn latest_child_activity(conn: &Connection, child_session_id: &str) -> Option<ChiefActivity> {
    let message_id: Option<String> = conn
        .query_row(
            "SELECT id FROM session_message WHERE session_id = ?1 AND type = 'assistant' ORDER BY seq DESC LIMIT 1",
            [child_session_id],
            |row| row.get(0),
        )
        .optional()
        .ok()?;
    let message_id = message_id?;
    latest_message_activity(conn, child_session_id, &message_id)
}

struct ChildRow {
    session_id: String,
    title: Option<String>,
    time_busy: Option<i64>,
    time_idle: Option<i64>,
    outcome: Option<String>,
    time_created: i64,
}

fn poll_children(conn: &Connection, parent_session_id: &str) -> Vec<ChildSnapshot> {
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, title, time_busy, time_idle, idle_outcome, time_created FROM session_v2 WHERE parent_id = ?1 ORDER BY time_created ASC",
    ) else {
        return Vec::new();
    };
    let rows: Vec<ChildRow> = stmt
        .query_map([parent_session_id], |row| {
            Ok(ChildRow {
                session_id: row.get(0)?,
                title: row.get(1)?,
                time_busy: row.get(2)?,
                time_idle: row.get(3)?,
                outcome: row.get(4)?,
                time_created: row.get(5)?,
            })
        })
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .collect();

    rows.into_iter()
        .map(|row| {
            let busy = row.time_busy.unwrap_or(0) > row.time_idle.unwrap_or(0);
            let state = if busy || row.time_idle.is_none() {
                SubagentState::Running
            } else if matches!(
                row.outcome.as_deref(),
                Some("failed" | "interrupted" | "cancelled" | "error")
            ) {
                SubagentState::Failed
            } else {
                SubagentState::Done
            };
            let activity = (state == SubagentState::Running)
                .then(|| latest_child_activity(conn, &row.session_id))
                .flatten();
            let title = row.title.filter(|t| !t.trim().is_empty());
            ChildSnapshot {
                session_id: row.session_id,
                title,
                state,
                activity,
                time_created: row.time_created,
            }
        })
        .collect()
}

pub(crate) fn poll_session(
    path: &Path,
    session_id: &str,
    last_seq: i64,
    seen_ids: &HashSet<String>,
) -> Option<SessionPoll> {
    let conn = open_readonly(path)?;
    let (root_busy, root_outcome) = session_busy_state(&conn, session_id)?;
    let children = poll_children(&conn, session_id);

    let mut stmt = conn
        .prepare(
            "SELECT id, type, seq, data FROM session_message WHERE session_id = ?1 AND seq > ?2 ORDER BY seq ASC",
        )
        .ok()?;
    let rows: Vec<(String, String, i64, String)> = stmt
        .query_map(rusqlite::params![session_id, last_seq], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .ok()?
        .filter_map(Result::ok)
        .collect();

    let mut turns: Vec<GroupedTurn> = Vec::new();
    let mut current: Option<GroupedTurn> = None;

    for (id, kind, seq, data) in rows {
        match kind.as_str() {
            "user" | "synthetic" => {
                if let Some(mut prev) = current.take() {
                    prev.closed_by_next_trigger = true;
                    turns.push(prev);
                }
                let trigger = if kind == "synthetic" {
                    Trigger::Synthetic
                } else {
                    Trigger::User
                };
                current = Some(GroupedTurn {
                    trigger,
                    assistant_msgs: Vec::new(),
                    end_seq: seq,
                    closed_by_idle: false,
                    closed_by_next_trigger: false,
                    idle_outcome: None,
                });
            }
            "assistant" => {
                let turn = current.get_or_insert_with(|| GroupedTurn {
                    trigger: Trigger::Unknown,
                    assistant_msgs: Vec::new(),
                    end_seq: seq,
                    closed_by_idle: false,
                    closed_by_next_trigger: false,
                    idle_outcome: None,
                });
                turn.assistant_msgs.push(AssistantRow {
                    id,
                    completed: assistant_completed(&data),
                });
                turn.end_seq = seq;
            }
            "idle" => {
                if let Some(mut prev) = current.take() {
                    prev.end_seq = seq;
                    prev.closed_by_idle = true;
                    prev.idle_outcome = idle_outcome(&data);
                    turns.push(prev);
                } else {
                    // Stray idle row after last_seq (e.g. trailing idle from previous turn).
                    turns.push(GroupedTurn {
                        trigger: Trigger::Unknown,
                        assistant_msgs: Vec::new(),
                        end_seq: seq,
                        closed_by_idle: true,
                        closed_by_next_trigger: false,
                        idle_outcome: idle_outcome(&data),
                    });
                }
            }
            _ => {
                // Non-turn system/compaction/model-switched rows.
                if let Some(prev) = current.as_mut() {
                    prev.end_seq = seq;
                } else {
                    turns.push(GroupedTurn {
                        trigger: Trigger::Unknown,
                        assistant_msgs: Vec::new(),
                        end_seq: seq,
                        closed_by_idle: true,
                        closed_by_next_trigger: false,
                        idle_outcome: None,
                    });
                }
            }
        }
    }
    if let Some(last) = current.take() {
        turns.push(last);
    }

    let mut poll = SessionPoll {
        completed_turns: Vec::new(),
        advance_seq: last_seq,
        live_turn_active: false,
        live_activity: None,
        children,
    };

    for turn in turns {
        match turn.trigger {
            Trigger::Synthetic => {
                let all_completed = !turn.assistant_msgs.is_empty()
                    && turn.assistant_msgs.iter().all(|m| m.completed);
                let is_complete = turn.closed_by_idle
                    || turn.closed_by_next_trigger
                    || (!root_busy && all_completed);
                if !is_complete {
                    poll.live_turn_active = true;
                    poll.live_activity = turn
                        .assistant_msgs
                        .last()
                        .and_then(|m| latest_message_activity(&conn, session_id, &m.id))
                        .or(Some(ChiefActivity {
                            kind: ActivityKind::Thinking,
                            target: None,
                        }));
                    break;
                }

                let mut assistant_ids = Vec::new();
                let mut chunks = Vec::new();
                let mut any_seen = false;
                for msg in &turn.assistant_msgs {
                    if seen_ids.contains(&msg.id) {
                        any_seen = true;
                        continue;
                    }
                    assistant_ids.push(msg.id.clone());
                    let text = read_assistant_text(&conn, session_id, &msg.id);
                    if !text.trim().is_empty() {
                        chunks.push(text);
                    }
                }
                let text = chunks.join("\n\n");
                let outcome = if turn.closed_by_idle {
                    turn.idle_outcome.as_deref()
                } else if turn.closed_by_next_trigger {
                    None
                } else {
                    root_outcome.as_deref()
                };
                let failed = outcome == Some("failed") && text.trim().is_empty() && !any_seen;
                if !text.trim().is_empty() || failed {
                    poll.completed_turns.push(CompletedTurn {
                        assistant_ids,
                        text,
                        failed,
                        end_seq: turn.end_seq,
                    });
                }
                poll.advance_seq = turn.end_seq;
            }
            Trigger::User => {
                if turn.closed_by_idle || turn.closed_by_next_trigger {
                    poll.advance_seq = turn.end_seq;
                } else {
                    break;
                }
            }
            Trigger::Unknown => {
                let all_seen = turn.assistant_msgs.iter().all(|m| seen_ids.contains(&m.id));
                if (turn.closed_by_idle || turn.closed_by_next_trigger) && all_seen {
                    poll.advance_seq = turn.end_seq;
                } else if !turn.assistant_msgs.is_empty()
                    && (turn.closed_by_idle
                        || turn.closed_by_next_trigger
                        || (!root_busy && turn.assistant_msgs.iter().all(|m| m.completed)))
                {
                    // Unseen assistant messages without a preceding user row (e.g. resumed mid-turn).
                    let mut assistant_ids = Vec::new();
                    let mut chunks = Vec::new();
                    for msg in &turn.assistant_msgs {
                        if seen_ids.contains(&msg.id) {
                            continue;
                        }
                        assistant_ids.push(msg.id.clone());
                        let text = read_assistant_text(&conn, session_id, &msg.id);
                        if !text.trim().is_empty() {
                            chunks.push(text);
                        }
                    }
                    let text = chunks.join("\n\n");
                    if !text.trim().is_empty() {
                        poll.completed_turns.push(CompletedTurn {
                            assistant_ids,
                            text,
                            failed: false,
                            end_seq: turn.end_seq,
                        });
                    }
                    poll.advance_seq = turn.end_seq;
                } else {
                    break;
                }
            }
        }
    }

    Some(poll)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn create_test_db(path: &Path) -> Connection {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE session_v2 (
                id TEXT PRIMARY KEY,
                parent_id TEXT,
                title TEXT,
                time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL,
                time_busy INTEGER,
                time_idle INTEGER,
                idle_outcome TEXT
            );
            CREATE TABLE session_message (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL,
                type TEXT NOT NULL,
                seq INTEGER NOT NULL,
                time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL,
                data TEXT NOT NULL
            );
            CREATE TABLE session_part (
                message_id TEXT NOT NULL,
                session_id TEXT NOT NULL,
                ordinal INTEGER NOT NULL,
                type TEXT NOT NULL,
                call_id TEXT,
                time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL,
                data TEXT NOT NULL,
                PRIMARY KEY (message_id, ordinal)
            );
            CREATE TABLE automation (
                id TEXT PRIMARY KEY,
                session_id TEXT,
                status TEXT NOT NULL DEFAULT 'active'
            );",
        )
        .unwrap();
        conn
    }

    fn insert_session(
        conn: &Connection,
        id: &str,
        parent_id: Option<&str>,
        title: Option<&str>,
        time_busy: Option<i64>,
        time_idle: Option<i64>,
        outcome: Option<&str>,
    ) {
        conn.execute(
            "INSERT OR REPLACE INTO session_v2 (id, parent_id, title, time_created, time_updated, time_busy, time_idle, idle_outcome)
             VALUES (?1, ?2, ?3, 1000, 1000, ?4, ?5, ?6)",
            rusqlite::params![id, parent_id, title, time_busy, time_idle, outcome],
        )
        .unwrap();
    }

    fn insert_msg(
        conn: &Connection,
        id: &str,
        session_id: &str,
        kind: &str,
        seq: i64,
        data: Value,
    ) {
        conn.execute(
            "INSERT INTO session_message (id, session_id, type, seq, time_created, time_updated, data)
             VALUES (?1, ?2, ?3, ?4, 1000, 1000, ?5)",
            rusqlite::params![id, session_id, kind, seq, data.to_string()],
        )
        .unwrap();
    }

    fn insert_part(
        conn: &Connection,
        message_id: &str,
        session_id: &str,
        ordinal: i64,
        kind: &str,
        data: Value,
    ) {
        conn.execute(
            "INSERT INTO session_part (message_id, session_id, ordinal, type, call_id, time_created, time_updated, data)
             VALUES (?1, ?2, ?3, ?4, NULL, 1000, 1000, ?5)",
            rusqlite::params![message_id, session_id, ordinal, kind, data.to_string()],
        )
        .unwrap();
    }

    #[test]
    fn collects_consecutive_synthetic_turns_without_intervening_idle() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("opencode.db");
        let conn = create_test_db(&db);
        insert_session(
            &conn,
            "ses_root",
            None,
            Some("Dead Drop"),
            Some(100),
            Some(200),
            Some("succeeded"),
        );

        // Owner turn (already seen over ACP)
        insert_msg(&conn, "m_u1", "ses_root", "user", 1, json!({"text": "run"}));
        insert_msg(
            &conn,
            "m_a1",
            "ses_root",
            "assistant",
            2,
            json!({"time": {"completed": 110}}),
        );
        insert_part(
            &conn,
            "m_a1",
            "ses_root",
            0,
            "text",
            json!({"type": "text", "text": "Started."}),
        );
        insert_msg(
            &conn,
            "m_i1",
            "ses_root",
            "idle",
            3,
            json!({"outcome": "succeeded"}),
        );

        // Self-initiated subagent turn (no idle before next synthetic!)
        insert_msg(
            &conn,
            "m_s1",
            "ses_root",
            "synthetic",
            4,
            json!({"metadata": {"source": "subagent"}, "text": "<background-result>ok</background-result>"}),
        );
        insert_msg(
            &conn,
            "m_a2",
            "ses_root",
            "assistant",
            5,
            json!({"time": {"completed": 150}}),
        );
        insert_part(
            &conn,
            "m_a2",
            "ses_root",
            0,
            "text",
            json!({"type": "text", "text": "La partida completa pasó."}),
        );

        // Self-initiated automation turn
        insert_msg(
            &conn,
            "m_s2",
            "ses_root",
            "synthetic",
            6,
            json!({"metadata": {"source": "automation"}, "text": "Automation prompt"}),
        );
        insert_msg(
            &conn,
            "m_a3",
            "ses_root",
            "assistant",
            7,
            json!({"time": {"completed": 190}}),
        );
        insert_part(
            &conn,
            "m_a3",
            "ses_root",
            0,
            "text",
            json!({"type": "text", "text": "Primer tramo superado."}),
        );
        insert_msg(
            &conn,
            "m_i2",
            "ses_root",
            "idle",
            8,
            json!({"outcome": "succeeded"}),
        );

        let seen = HashSet::from(["m_a1".to_owned()]);
        let poll = poll_session(&db, "ses_root", 3, &seen).unwrap();
        assert!(!poll.live_turn_active);
        assert_eq!(poll.advance_seq, 8);
        assert_eq!(poll.completed_turns.len(), 2);
        assert_eq!(poll.completed_turns[0].text, "La partida completa pasó.");
        assert_eq!(poll.completed_turns[1].text, "Primer tramo superado.");
    }

    #[test]
    fn reports_live_turn_active_while_synthetic_turn_is_running() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("opencode.db");
        let conn = create_test_db(&db);
        insert_session(&conn, "ses_root", None, None, Some(300), Some(200), None);
        insert_msg(
            &conn,
            "m_s1",
            "ses_root",
            "synthetic",
            10,
            json!({"metadata": {"source": "automation"}}),
        );
        insert_msg(
            &conn,
            "m_a1",
            "ses_root",
            "assistant",
            11,
            json!({"time": {"created": 300}}),
        );
        insert_part(
            &conn,
            "m_a1",
            "ses_root",
            0,
            "tool",
            json!({"type": "tool", "name": "bash", "state": {"input": {"command": "cargo test"}}}),
        );

        let poll = poll_session(&db, "ses_root", 9, &HashSet::new()).unwrap();
        assert!(poll.live_turn_active);
        assert!(poll.completed_turns.is_empty());
        assert_eq!(poll.advance_seq, 9);
        assert_eq!(
            poll.live_activity,
            Some(ChiefActivity {
                kind: ActivityKind::Running,
                target: Some("cargo test".to_owned()),
            })
        );
    }

    #[test]
    fn deduplicates_assistant_messages_already_delivered_over_acp() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("opencode.db");
        let conn = create_test_db(&db);
        insert_session(
            &conn,
            "ses_root",
            None,
            None,
            Some(100),
            Some(200),
            Some("succeeded"),
        );
        insert_msg(
            &conn,
            "m_s1",
            "ses_root",
            "synthetic",
            10,
            json!({"metadata": {"source": "subagent"}}),
        );
        insert_msg(
            &conn,
            "m_a1",
            "ses_root",
            "assistant",
            11,
            json!({"time": {"completed": 150}}),
        );
        insert_part(
            &conn,
            "m_a1",
            "ses_root",
            0,
            "text",
            json!({"type": "text", "text": "Already streamed."}),
        );
        insert_msg(
            &conn,
            "m_i1",
            "ses_root",
            "idle",
            12,
            json!({"outcome": "succeeded"}),
        );

        let seen = HashSet::from(["m_a1".to_owned()]);
        let poll = poll_session(&db, "ses_root", 9, &seen).unwrap();
        assert!(poll.completed_turns.is_empty());
        assert_eq!(poll.advance_seq, 12);
    }

    #[test]
    fn advance_after_acp_turn_never_skips_later_synthetic_turn() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("opencode.db");
        let conn = create_test_db(&db);
        insert_session(&conn, "ses_root", None, None, Some(300), Some(200), None);
        insert_msg(&conn, "m_u1", "ses_root", "user", 1, json!({}));
        insert_msg(
            &conn,
            "m_a1",
            "ses_root",
            "assistant",
            2,
            json!({"time": {"completed": 110}}),
        );
        insert_msg(
            &conn,
            "m_i1",
            "ses_root",
            "idle",
            3,
            json!({"outcome": "succeeded"}),
        );
        insert_msg(
            &conn,
            "m_s1",
            "ses_root",
            "synthetic",
            4,
            json!({"metadata": {"source": "automation"}}),
        );
        insert_msg(
            &conn,
            "m_a2",
            "ses_root",
            "assistant",
            5,
            json!({"time": {"completed": 250}}),
        );

        let advanced =
            advance_after_acp_turn(&db, "ses_root", 0, &["m_a1".to_owned()], None).unwrap();
        assert_eq!(advanced, 3);
    }

    #[test]
    fn tracks_child_sessions_running_to_done_and_failed() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("opencode.db");
        let conn = create_test_db(&db);
        insert_session(
            &conn,
            "ses_root",
            None,
            None,
            Some(100),
            Some(200),
            Some("succeeded"),
        );
        insert_session(
            &conn,
            "ses_c1",
            Some("ses_root"),
            Some("Full campaign test on Mac"),
            Some(300),
            Some(100),
            None,
        );
        insert_session(
            &conn,
            "ses_c2",
            Some("ses_root"),
            Some("Close-ups"),
            Some(100),
            Some(200),
            Some("succeeded"),
        );
        insert_session(
            &conn,
            "ses_c3",
            Some("ses_root"),
            Some("Broken check"),
            Some(100),
            Some(200),
            Some("failed"),
        );

        let poll = poll_session(&db, "ses_root", 0, &HashSet::new()).unwrap();
        assert_eq!(poll.children.len(), 3);
        assert_eq!(poll.children[0].state, SubagentState::Running);
        assert_eq!(poll.children[1].state, SubagentState::Done);
        assert_eq!(poll.children[2].state, SubagentState::Failed);
    }

    #[test]
    fn baseline_seq_avoids_replaying_history_but_captures_running_synthetic_turn() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("opencode.db");
        let conn = create_test_db(&db);
        insert_session(
            &conn,
            "ses_root",
            None,
            None,
            Some(100),
            Some(200),
            Some("succeeded"),
        );
        insert_msg(&conn, "m_s0", "ses_root", "synthetic", 10, json!({}));
        insert_msg(
            &conn,
            "m_a0",
            "ses_root",
            "assistant",
            11,
            json!({"time": {"completed": 150}}),
        );
        insert_msg(
            &conn,
            "m_i0",
            "ses_root",
            "idle",
            12,
            json!({"outcome": "succeeded"}),
        );
        assert_eq!(baseline_seq(&db, "ses_root"), Some(12));

        // Now start a new running synthetic turn
        insert_session(&conn, "ses_root", None, None, Some(300), Some(200), None);
        insert_msg(&conn, "m_s1", "ses_root", "synthetic", 13, json!({}));
        insert_msg(
            &conn,
            "m_a1",
            "ses_root",
            "assistant",
            14,
            json!({"time": {"created": 300}}),
        );
        assert_eq!(baseline_seq(&db, "ses_root"), Some(12));
    }

    #[test]
    fn baseline_seq_captures_synthetic_turn_longer_than_64_messages() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("opencode.db");
        let conn = create_test_db(&db);
        insert_session(&conn, "ses_root", None, None, Some(500), Some(200), None);
        insert_msg(
            &conn,
            "m_i0",
            "ses_root",
            "idle",
            10,
            json!({"outcome": "succeeded"}),
        );
        insert_msg(&conn, "m_s1", "ses_root", "synthetic", 11, json!({}));
        for i in 1..=80 {
            insert_msg(
                &conn,
                &format!("m_step_{i}"),
                "ses_root",
                "assistant",
                11 + i,
                json!({"time": {"created": 300 + i}}),
            );
        }
        assert_eq!(baseline_seq(&db, "ses_root"), Some(10));
    }

    #[test]
    fn cross_turn_root_outcome_never_falsely_fails_earlier_synthetic_turn() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("opencode.db");
        let conn = create_test_db(&db);
        insert_session(
            &conn,
            "ses_root",
            None,
            None,
            Some(100),
            Some(300),
            Some("failed"),
        );
        insert_msg(&conn, "m_s1", "ses_root", "synthetic", 1, json!({}));
        insert_msg(
            &conn,
            "m_a1",
            "ses_root",
            "assistant",
            2,
            json!({"time": {"completed": 150}}),
        );
        insert_msg(&conn, "m_s2", "ses_root", "synthetic", 3, json!({}));
        insert_msg(
            &conn,
            "m_a2",
            "ses_root",
            "assistant",
            4,
            json!({"time": {"completed": 250}}),
        );
        insert_msg(
            &conn,
            "m_i2",
            "ses_root",
            "idle",
            5,
            json!({"outcome": "failed"}),
        );

        let poll = poll_session(&db, "ses_root", 0, &HashSet::new()).unwrap();
        assert_eq!(poll.completed_turns.len(), 1);
        assert!(poll.completed_turns[0].failed);
        assert_eq!(poll.completed_turns[0].end_seq, 5);
    }

    #[test]
    fn advance_after_acp_turn_text_fallback_never_crosses_synthetic_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("opencode.db");
        let conn = create_test_db(&db);
        insert_session(
            &conn,
            "ses_root",
            None,
            None,
            Some(100),
            Some(300),
            Some("succeeded"),
        );
        insert_msg(&conn, "m_u1", "ses_root", "user", 1, json!({}));
        insert_msg(
            &conn,
            "m_a1",
            "ses_root",
            "assistant",
            2,
            json!({"time": {"completed": 110}}),
        );
        insert_part(
            &conn,
            "m_a1",
            "ses_root",
            0,
            "text",
            json!({"type": "text", "text": "Different."}),
        );
        insert_msg(
            &conn,
            "m_i1",
            "ses_root",
            "idle",
            3,
            json!({"outcome": "succeeded"}),
        );
        insert_msg(&conn, "m_s1", "ses_root", "synthetic", 4, json!({}));
        insert_msg(
            &conn,
            "m_a2",
            "ses_root",
            "assistant",
            5,
            json!({"time": {"completed": 200}}),
        );
        insert_part(
            &conn,
            "m_a2",
            "ses_root",
            0,
            "text",
            json!({"type": "text", "text": "OK"}),
        );
        insert_msg(
            &conn,
            "m_i2",
            "ses_root",
            "idle",
            6,
            json!({"outcome": "succeeded"}),
        );

        let advanced = advance_after_acp_turn(&db, "ses_root", 0, &[], Some("OK")).unwrap();
        assert_eq!(advanced, 3);
    }

    #[test]
    fn has_pending_background_work_matches_newly_created_child() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("opencode.db");
        let conn = create_test_db(&db);
        insert_session(
            &conn,
            "ses_root",
            None,
            None,
            Some(100),
            Some(200),
            Some("succeeded"),
        );
        insert_session(
            &conn,
            "ses_child",
            Some("ses_root"),
            Some("New child"),
            None,
            None,
            None,
        );

        assert!(has_pending_background_work(&db, "ses_root", Some(0)));
        let poll = poll_session(&db, "ses_root", 0, &HashSet::new()).unwrap();
        assert_eq!(poll.children[0].state, SubagentState::Running);
    }

    #[test]
    fn advance_after_acp_turn_matches_pre_tool_plus_closing_assistant_row() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("opencode.db");
        let conn = create_test_db(&db);
        insert_session(&conn, "ses_root", None, None, Some(100), None, None);
        insert_msg(&conn, "m_u1", "ses_root", "user", 1, json!({}));
        insert_msg(
            &conn,
            "m_a1",
            "ses_root",
            "assistant",
            2,
            json!({"time": {"completed": 110}}),
        );
        insert_part(
            &conn,
            "m_a1",
            "ses_root",
            0,
            "text",
            json!({"type": "text", "text": "Checking repo..."}),
        );
        insert_part(
            &conn,
            "m_a1",
            "ses_root",
            1,
            "text",
            json!({"type": "text", "text": "PR #2 is ready."}),
        );
        insert_msg(
            &conn,
            "m_i1",
            "ses_root",
            "idle",
            3,
            json!({"outcome": "succeeded"}),
        );

        let advanced =
            advance_after_acp_turn(&db, "ses_root", 0, &[], Some("PR #2 is ready.")).unwrap();
        assert_eq!(advanced, 3);
    }
}
