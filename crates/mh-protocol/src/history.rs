use serde::{Deserialize, Serialize};

use crate::agents::{Agent, DiffLine, FileDiff, Gate, Group, Inspector, PullRequest};
use crate::chat::ActivityKind;
use crate::{AgentId, Event, MessageId, UnixMs, WorkspaceState};

pub const SNAPSHOT_CHAT_MESSAGES: usize = 100;
pub const SNAPSHOT_CHAT_BYTES: usize = 512 * 1024;
pub const SNAPSHOT_AGENT_MESSAGES: usize = 60;
pub const SNAPSHOT_ARCHIVED_AGENT_MESSAGES: usize = 15;
pub const SNAPSHOT_AGENT_BYTES: usize = 256 * 1024;
pub const SNAPSHOT_GROUP_MESSAGES: usize = 60;
pub const SNAPSHOT_GROUP_BYTES: usize = 256 * 1024;

pub const SNAPSHOT_PR_DIFF_LINES: usize = 120;
pub const SNAPSHOT_GATE_DIFF_LINES: usize = 400;
pub const SNAPSHOT_DIFF_BYTES: usize = 64 * 1024;
pub const SNAPSHOT_DIFF_FILES: usize = 200;

pub const STORED_PR_DIFF_LINES: usize = 4_000;
pub const STORED_DIFF_BYTES: usize = 512 * 1024;

pub const SNAPSHOT_MAX_TOTAL_BYTES: usize = 4 * 1024 * 1024;

pub const HISTORY_DEFAULT_LIMIT: usize = 50;
pub const HISTORY_MAX_LIMIT: usize = 200;
pub const HISTORY_PAGE_MAX_BYTES: usize = 4 * 1024 * 1024;

pub const MAX_AGENT_TOOL_CALLS: usize = 120;
pub const MAX_AGENT_THINKING_SEGMENTS: usize = 40;
pub const MAX_THINKING_CHARS: usize = 12_000;
pub const MAX_TOOL_OUTPUT_CHARS: usize = 2_000;
pub const MAX_ACTIVITY_TOTAL_BYTES: usize = 512 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCallStatus {
    #[default]
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentToolCall {
    pub id: String,
    pub kind: ActivityKind,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    pub status: ToolCallStatus,
    pub started_at: UnixMs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<UnixMs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_message: Option<MessageId>,
}

fn is_false_bool(v: &bool) -> bool {
    !*v
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentThinkingSegment {
    pub id: String,
    pub text: String,
    pub started_at: UnixMs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<UnixMs>,
    #[serde(default, skip_serializing_if = "is_false_bool")]
    pub active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_message: Option<MessageId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentActivityResponse {
    pub agent_id: AgentId,
    #[serde(default)]
    pub tool_calls: Vec<AgentToolCall>,
    #[serde(default)]
    pub thinking: Vec<AgentThinkingSegment>,
    #[serde(default)]
    pub subagents_count: u32,
    #[serde(default)]
    pub revision: u64,
}

fn truncate_chars_in_place(text: &mut String, max_chars: usize) {
    if let Some((idx, _)) = text.char_indices().nth(max_chars) {
        text.truncate(idx);
        text.push('…');
    }
}

fn tool_call_bytes(tc: &AgentToolCall) -> usize {
    tc.id.len()
        + tc.title.len()
        + tc.target.as_deref().map_or(0, str::len)
        + tc.targets.iter().map(String::len).sum::<usize>()
        + tc.detail.as_deref().map_or(0, str::len)
        + tc.output.as_deref().map_or(0, str::len)
        + tc.after_message.as_deref().map_or(0, str::len)
        + 96
}

fn thinking_segment_bytes(seg: &AgentThinkingSegment) -> usize {
    seg.id.len() + seg.text.len() + seg.after_message.as_deref().map_or(0, str::len) + 64
}

pub fn bound_activity(activity: &mut AgentActivityResponse) {
    if activity.tool_calls.len() > MAX_AGENT_TOOL_CALLS {
        let drop_n = activity.tool_calls.len() - MAX_AGENT_TOOL_CALLS;
        activity.tool_calls.drain(..drop_n);
    }
    if activity.thinking.len() > MAX_AGENT_THINKING_SEGMENTS {
        let drop_n = activity.thinking.len() - MAX_AGENT_THINKING_SEGMENTS;
        activity.thinking.drain(..drop_n);
    }
    for tc in &mut activity.tool_calls {
        if tc.targets.len() > 8 {
            tc.targets.truncate(8);
        }
        if let Some(detail) = &mut tc.detail {
            truncate_chars_in_place(detail, 240);
        }
        if let Some(output) = &mut tc.output {
            truncate_chars_in_place(output, MAX_TOOL_OUTPUT_CHARS);
        }
    }
    for seg in &mut activity.thinking {
        truncate_chars_in_place(&mut seg.text, MAX_THINKING_CHARS);
    }
    let mut total: usize = activity
        .tool_calls
        .iter()
        .map(tool_call_bytes)
        .sum::<usize>()
        + activity
            .thinking
            .iter()
            .map(thinking_segment_bytes)
            .sum::<usize>();
    while total > MAX_ACTIVITY_TOTAL_BYTES {
        let drop_tool = match (activity.tool_calls.first(), activity.thinking.first()) {
            (Some(t), Some(th)) if activity.tool_calls.len() > 1 && activity.thinking.len() > 1 => {
                t.started_at <= th.started_at
            }
            (Some(_), _) if activity.tool_calls.len() > 1 => true,
            (_, Some(_)) if activity.thinking.len() > 1 => false,
            _ => break,
        };
        if drop_tool {
            let removed = activity.tool_calls.remove(0);
            total = total.saturating_sub(tool_call_bytes(&removed));
        } else {
            let removed = activity.thinking.remove(0);
            total = total.saturating_sub(thinking_segment_bytes(&removed));
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryPage<T> {
    pub messages: Vec<T>,
    pub has_more: bool,
    pub total: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDiffResponse {
    pub kind: String,
    pub files: Vec<FileDiff>,
    #[serde(default)]
    pub truncated: bool,
}

pub fn page_slice<T, F>(
    all: &[T],
    before_id: Option<&str>,
    limit: usize,
    id_of: impl Fn(&T) -> &str,
    size_of: F,
) -> HistoryPage<T>
where
    T: Clone,
    F: Fn(&T) -> usize,
{
    let total = all.len().min(u32::MAX as usize) as u32;
    let limit = limit.clamp(1, HISTORY_MAX_LIMIT);
    let end = match before_id {
        Some(before) => match all.iter().position(|item| id_of(item) == before) {
            Some(pos) => pos,
            None => {
                return HistoryPage {
                    messages: Vec::new(),
                    has_more: false,
                    total,
                };
            }
        },
        None => all.len(),
    };
    if end == 0 {
        return HistoryPage {
            messages: Vec::new(),
            has_more: false,
            total,
        };
    }
    let min_start = end.saturating_sub(limit);
    let mut start = end;
    let mut bytes = 0usize;
    while start > min_start {
        let candidate = start - 1;
        let item_bytes = size_of(&all[candidate]);
        if start < end && bytes.saturating_add(item_bytes) > HISTORY_PAGE_MAX_BYTES {
            break;
        }
        bytes = bytes.saturating_add(item_bytes);
        start = candidate;
    }
    HistoryPage {
        messages: all[start..end].to_vec(),
        has_more: start > 0,
        total,
    }
}

pub fn bound_messages<T>(
    messages: &mut Vec<T>,
    max_count: usize,
    max_bytes: usize,
    size_of: impl Fn(&T) -> usize,
    total_messages: &mut u32,
    has_more_messages: &mut bool,
) {
    let original_total = (*total_messages as usize).max(messages.len());
    let keep = tail_count(messages, max_count, max_bytes, size_of);
    if keep < messages.len() {
        let drop_n = messages.len() - keep;
        messages.drain(..drop_n);
    }
    if original_total > messages.len() {
        *has_more_messages = true;
        *total_messages = original_total.min(u32::MAX as usize) as u32;
    } else {
        *has_more_messages = false;
        *total_messages = 0;
    }
}

fn tail_count<T>(
    items: &[T],
    max_count: usize,
    max_bytes: usize,
    size_of: impl Fn(&T) -> usize,
) -> usize {
    if items.is_empty() || max_count == 0 {
        return 0;
    }
    let min_idx = items.len().saturating_sub(max_count);
    let mut kept = 0usize;
    let mut bytes = 0usize;
    for item in items[min_idx..].iter().rev() {
        let item_bytes = size_of(item);
        if kept > 0 && bytes.saturating_add(item_bytes) > max_bytes {
            break;
        }
        bytes = bytes.saturating_add(item_bytes);
        kept += 1;
    }
    kept
}

fn diff_line_bytes(line: &DiffLine) -> usize {
    line.text.len() + 32
}

fn file_diff_bytes(file: &FileDiff) -> usize {
    file.path.len() + 48 + file.lines.iter().map(diff_line_bytes).sum::<usize>()
}

pub(crate) fn bound_files(
    files: &mut Vec<FileDiff>,
    max_files: Option<usize>,
    max_lines: usize,
    max_bytes: usize,
) -> bool {
    let mut omitted = false;
    if let Some(limit) = max_files
        && files.len() > limit
    {
        files.truncate(limit);
        omitted = true;
    }
    let mut total_lines = 0usize;
    let mut total_bytes = 0usize;
    for file in files.iter_mut() {
        if file.lines.is_empty() {
            continue;
        }
        if total_lines >= max_lines || total_bytes >= max_bytes {
            file.lines.clear();
            omitted = true;
            continue;
        }
        let mut keep = 0usize;
        for line in &file.lines {
            let line_bytes = diff_line_bytes(line);
            if total_lines >= max_lines || total_bytes.saturating_add(line_bytes) > max_bytes {
                omitted = true;
                break;
            }
            total_lines += 1;
            total_bytes += line_bytes;
            keep += 1;
        }
        if keep < file.lines.len() {
            file.lines.truncate(keep);
            omitted = true;
        }
    }
    omitted
}

pub(crate) fn compact_pr_for_storage(pr: &mut PullRequest) {
    if bound_files(&mut pr.files, None, STORED_PR_DIFF_LINES, STORED_DIFF_BYTES) {
        pr.diff_omitted = true;
    }
}

pub(crate) fn compact_gate_for_storage(gate: &mut Gate) {
    if bound_files(
        &mut gate.files,
        None,
        STORED_PR_DIFF_LINES,
        STORED_DIFF_BYTES,
    ) {
        gate.diff_omitted = true;
    }
}

fn bound_pr_for_wire(pr: &mut PullRequest) {
    if bound_files(
        &mut pr.files,
        Some(SNAPSHOT_DIFF_FILES),
        SNAPSHOT_PR_DIFF_LINES,
        SNAPSHOT_DIFF_BYTES,
    ) {
        pr.diff_omitted = true;
    }
}

fn bound_gate_for_wire(gate: &mut Gate) {
    if bound_files(
        &mut gate.files,
        Some(SNAPSHOT_DIFF_FILES),
        SNAPSHOT_GATE_DIFF_LINES,
        SNAPSHOT_DIFF_BYTES,
    ) {
        gate.diff_omitted = true;
    }
}

fn strip_pr_lines(pr: &mut PullRequest) {
    for file in &mut pr.files {
        if !file.lines.is_empty() {
            file.lines.clear();
            pr.diff_omitted = true;
        }
    }
}

pub fn chat_message_bytes(m: &crate::chat::Message) -> usize {
    m.text.len()
        + m.error.as_deref().map_or(0, str::len)
        + m.audio
            .as_ref()
            .and_then(|a| a.transcript.as_deref())
            .map_or(0, str::len)
        + m.attachments.len() * 128
        + 128
}

pub fn agent_message_bytes(m: &crate::agents::AgentMessage) -> usize {
    m.text.len()
        + m.error.as_deref().map_or(0, str::len)
        + m.reply_to.as_deref().map_or(0, str::len)
        + m.attachments.len() * 128
        + 128
}

pub fn group_message_bytes(m: &crate::agents::GroupMessage) -> usize {
    m.text.len()
        + m.error.as_deref().map_or(0, str::len)
        + m.reply_to.as_deref().map_or(0, str::len)
        + m.attachments.len() * 128
        + 160
}

pub fn bound_agent_for_wire(agent: &mut Agent) {
    let limit = if agent.archived && !agent.recovered {
        SNAPSHOT_ARCHIVED_AGENT_MESSAGES
    } else {
        SNAPSHOT_AGENT_MESSAGES
    };
    bound_messages(
        &mut agent.messages,
        limit,
        SNAPSHOT_AGENT_BYTES,
        agent_message_bytes,
        &mut agent.total_messages,
        &mut agent.has_more_messages,
    );
    if let Some(inspector) = &mut agent.inspector {
        match inspector {
            Inspector::Pr(pr) => bound_pr_for_wire(pr),
            Inspector::Visual(visual) => {
                if let Some(pr) = &mut visual.pr {
                    bound_pr_for_wire(pr);
                }
            }
            Inspector::Gate(gate) => bound_gate_for_wire(gate),
            Inspector::Task { .. } => {}
        }
    }
}

pub fn bound_group_for_wire(group: &mut Group) {
    bound_messages(
        &mut group.messages,
        SNAPSHOT_GROUP_MESSAGES,
        SNAPSHOT_GROUP_BYTES,
        group_message_bytes,
        &mut group.total_messages,
        &mut group.has_more_messages,
    );
}

pub fn bound_event_for_wire(event: Event) -> Event {
    match event {
        Event::Agents(crate::agents::Event::AgentUpserted(mut agent)) => {
            bound_agent_for_wire(&mut agent);
            Event::Agents(crate::agents::Event::AgentUpserted(agent))
        }
        Event::Agents(crate::agents::Event::GroupUpserted(mut group)) => {
            bound_group_for_wire(&mut group);
            Event::Agents(crate::agents::Event::GroupUpserted(group))
        }
        other => other,
    }
}

fn estimate_payload_bytes(state: &WorkspaceState) -> usize {
    let chat_bytes: usize = state.chat.messages.iter().map(chat_message_bytes).sum();
    let agent_bytes: usize = state
        .agents
        .agents
        .iter()
        .map(|a| {
            let msgs: usize = a.messages.iter().map(agent_message_bytes).sum();
            let diff: usize = match &a.inspector {
                Some(Inspector::Pr(pr)) => pr.files.iter().map(file_diff_bytes).sum(),
                Some(Inspector::Visual(v)) => {
                    v.pr.as_ref()
                        .map_or(0, |pr| pr.files.iter().map(file_diff_bytes).sum())
                }
                Some(Inspector::Gate(g)) => g.files.iter().map(file_diff_bytes).sum(),
                _ => 0,
            };
            msgs + diff + a.task.len() + a.answer.len() + a.output.len() + 256
        })
        .sum();
    let group_bytes: usize = state
        .agents
        .groups
        .iter()
        .map(|g| g.messages.iter().map(group_message_bytes).sum::<usize>() + g.rules.len() + 256)
        .sum();
    chat_bytes + agent_bytes + group_bytes
}

pub fn bound_state_for_wire(state: &mut WorkspaceState) {
    bound_messages(
        &mut state.chat.messages,
        SNAPSHOT_CHAT_MESSAGES,
        SNAPSHOT_CHAT_BYTES,
        chat_message_bytes,
        &mut state.chat.total_messages,
        &mut state.chat.has_more_messages,
    );
    for agent in &mut state.agents.agents {
        bound_agent_for_wire(agent);
    }
    for group in &mut state.agents.groups {
        bound_group_for_wire(group);
    }

    if estimate_payload_bytes(state) <= SNAPSHOT_MAX_TOTAL_BYTES {
        return;
    }

    // Pass 1: strip inline PR diff lines (clients load full diffs on demand).
    for agent in &mut state.agents.agents {
        if let Some(inspector) = &mut agent.inspector {
            match inspector {
                Inspector::Pr(pr) => strip_pr_lines(pr),
                Inspector::Visual(visual) => {
                    if let Some(pr) = &mut visual.pr {
                        strip_pr_lines(pr);
                    }
                }
                Inspector::Gate(gate) => {
                    for file in &mut gate.files {
                        if !file.lines.is_empty() {
                            file.lines.clear();
                            gate.diff_omitted = true;
                        }
                    }
                }
                Inspector::Task { .. } => {}
            }
        }
    }
    if estimate_payload_bytes(state) <= SNAPSHOT_MAX_TOTAL_BYTES {
        return;
    }

    // Pass 2: shrink archived agents to their newest message.
    for agent in &mut state.agents.agents {
        if agent.archived && !agent.recovered {
            bound_messages(
                &mut agent.messages,
                1,
                32 * 1024,
                agent_message_bytes,
                &mut agent.total_messages,
                &mut agent.has_more_messages,
            );
        }
    }
    if estimate_payload_bytes(state) <= SNAPSHOT_MAX_TOTAL_BYTES {
        return;
    }

    // Pass 3: progressively tighten active windows while keeping at least the newest message.
    for (chat_cap, agent_cap, group_cap, byte_cap) in [
        (40, 20, 20, 64 * 1024),
        (20, 8, 8, 24 * 1024),
        (10, 3, 3, 8 * 1024),
        (5, 1, 1, 4 * 1024),
    ] {
        bound_messages(
            &mut state.chat.messages,
            chat_cap,
            byte_cap * 2,
            chat_message_bytes,
            &mut state.chat.total_messages,
            &mut state.chat.has_more_messages,
        );
        for agent in &mut state.agents.agents {
            bound_messages(
                &mut agent.messages,
                agent_cap,
                byte_cap,
                agent_message_bytes,
                &mut agent.total_messages,
                &mut agent.has_more_messages,
            );
        }
        for group in &mut state.agents.groups {
            bound_messages(
                &mut group.messages,
                group_cap,
                byte_cap,
                group_message_bytes,
                &mut group.total_messages,
                &mut group.has_more_messages,
            );
        }
        if estimate_payload_bytes(state) <= SNAPSHOT_MAX_TOTAL_BYTES {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::{
        AgentAvatar, AgentMessage, AgentMessageSender, Group, GroupMessage, GroupSender, LineKind,
        Status,
    };
    use crate::chat::{Message, Role};

    fn chat_msg(i: usize, len: usize) -> Message {
        Message {
            id: format!("c-{i}"),
            role: Role::Chief,
            text: "x".repeat(len),
            at: i as i64,
            routed: Vec::new(),
            reply_to: None,
            audio: None,
            error: None,
            attachments: Vec::new(),
        }
    }

    fn agent_msg(i: usize, len: usize) -> AgentMessage {
        AgentMessage {
            id: format!("a-{i}"),
            sender: AgentMessageSender::Agent,
            text: "y".repeat(len),
            at: i as i64,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            agent_completion: None,
            reply_to: None,
        }
    }

    fn group_msg(i: usize, len: usize) -> GroupMessage {
        GroupMessage {
            id: format!("g-{i}"),
            sender: GroupSender::Chief,
            text: "z".repeat(len),
            at: i as i64,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            reply_to: None,
        }
    }

    fn sample_agent(id: &str, archived: bool, messages: Vec<AgentMessage>) -> Agent {
        Agent {
            id: id.into(),
            name: id.into(),
            folder: "proj".into(),
            provider: "claude".into(),
            model: None,
            effort: None,
            task: "work".into(),
            status: Status::Done,
            started_at: 1,
            finished_at: Some(2),
            progress: Some(100),
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: AgentAvatar {
                shape: "tito".into(),
                color: "mint".into(),
                expression: None,
            },
            inspector: None,
            profile_id: None,
            group: None,
            activity: None,
            plan: Vec::new(),
            archived,
            recovered: false,
            messages,
            total_messages: 0,
            has_more_messages: false,
            tool_count: 0,
            thinking_count: 0,
            activity_rev: 0,
            bot: None,
        }
    }

    #[test]
    fn page_slice_paginates_backwards_without_gaps() {
        let all: Vec<Message> = (0..120).map(|i| chat_msg(i, 20)).collect();
        let p1 = page_slice(&all, None, 50, |m| &m.id, chat_message_bytes);
        assert_eq!(p1.messages.len(), 50);
        assert_eq!(p1.messages.first().unwrap().id, "c-70");
        assert_eq!(p1.messages.last().unwrap().id, "c-119");
        assert!(p1.has_more);
        assert_eq!(p1.total, 120);

        let p2 = page_slice(
            &all,
            Some(&p1.messages[0].id),
            50,
            |m| &m.id,
            chat_message_bytes,
        );
        assert_eq!(p2.messages.len(), 50);
        assert_eq!(p2.messages.first().unwrap().id, "c-20");
        assert_eq!(p2.messages.last().unwrap().id, "c-69");
        assert!(p2.has_more);

        let p3 = page_slice(
            &all,
            Some(&p2.messages[0].id),
            50,
            |m| &m.id,
            chat_message_bytes,
        );
        assert_eq!(p3.messages.len(), 20);
        assert_eq!(p3.messages.first().unwrap().id, "c-0");
        assert_eq!(p3.messages.last().unwrap().id, "c-19");
        assert!(!p3.has_more);
    }

    #[test]
    fn bounded_wire_snapshot_caps_huge_chats_and_massive_pr_diffs() {
        let mut state = WorkspaceState::default();
        state.chat.messages = (0..500).map(|i| chat_msg(i, 500)).collect();

        let big_files: Vec<FileDiff> = (0..600)
            .map(|f| FileDiff {
                path: format!("src/file_{f}.rs"),
                additions: 100,
                deletions: 10,
                lines: (0..200)
                    .map(|l| DiffLine {
                        kind: LineKind::Add,
                        old_no: None,
                        new_no: Some(l),
                        text: format!("let value_{l} = \"{}\";", "a".repeat(80)),
                    })
                    .collect(),
            })
            .collect();
        let mut heavy = sample_agent(
            "heavy",
            false,
            (0..300).map(|i| agent_msg(i, 400)).collect(),
        );
        heavy.inspector = Some(Inspector::Pr(PullRequest {
            number: 159,
            title: "Huge PR".into(),
            url: "https://example.com/pr/159".into(),
            branch: "feat/huge".into(),
            base: "main".into(),
            additions: 60_000,
            deletions: 6_000,
            checks_passed: 1,
            checks_total: 1,
            mergeable: Some(true),
            updated_at: 10,
            files: big_files,
            diff_omitted: false,
        }));
        state.agents.agents.push(heavy);
        state.agents.agents.push(sample_agent(
            "archived-1",
            true,
            (0..100).map(|i| agent_msg(i, 200)).collect(),
        ));
        state.agents.groups.push(Group {
            id: "g1".into(),
            name: "Ops".into(),
            members: Vec::new(),
            chief: None,
            rules: String::new(),
            project: None,
            is_bot_group: true,
            notifications: true,
            pinned: false,
            created_at: 1,
            updated_at: 2,
            messages: (0..250).map(|i| group_msg(i, 400)).collect(),
            total_messages: 0,
            has_more_messages: false,
        });

        let bounded = state.bounded_for_wire();
        assert_eq!(bounded.chat.messages.len(), SNAPSHOT_CHAT_MESSAGES);
        assert!(bounded.chat.has_more_messages);
        assert_eq!(bounded.chat.total_messages, 500);
        assert_eq!(bounded.chat.messages.last().unwrap().id, "c-499");

        let heavy_out = &bounded.agents.agents[0];
        assert_eq!(heavy_out.messages.len(), SNAPSHOT_AGENT_MESSAGES);
        assert!(heavy_out.has_more_messages);
        assert_eq!(heavy_out.total_messages, 300);
        let Some(Inspector::Pr(pr)) = &heavy_out.inspector else {
            panic!("expected PR inspector");
        };
        assert!(pr.diff_omitted);
        assert!(pr.files.len() <= SNAPSHOT_DIFF_FILES);
        let stored_lines: usize = pr.files.iter().map(|f| f.lines.len()).sum();
        assert!(stored_lines <= SNAPSHOT_PR_DIFF_LINES);

        let archived_out = &bounded.agents.agents[1];
        assert_eq!(
            archived_out.messages.len(),
            SNAPSHOT_ARCHIVED_AGENT_MESSAGES
        );
        assert!(archived_out.has_more_messages);
        assert_eq!(archived_out.total_messages, 100);

        let group_out = &bounded.agents.groups[0];
        assert_eq!(group_out.messages.len(), SNAPSHOT_GROUP_MESSAGES);
        assert!(group_out.has_more_messages);
        assert_eq!(group_out.total_messages, 250);

        let encoded = serde_json::to_vec(&bounded).unwrap();
        assert!(
            encoded.len() < SNAPSHOT_MAX_TOTAL_BYTES,
            "bounded snapshot was {} bytes",
            encoded.len()
        );
    }

    #[test]
    fn global_budget_bounds_hundreds_of_heavy_agents() {
        let mut state = WorkspaceState::default();
        for idx in 0..120 {
            let msgs = (0..60).map(|i| agent_msg(i, 2_000)).collect();
            state
                .agents
                .agents
                .push(sample_agent(&format!("bot-{idx}"), idx % 2 == 0, msgs));
        }
        let bounded = state.bounded_for_wire();
        let encoded = serde_json::to_vec(&bounded).unwrap();
        assert!(
            encoded.len() < SNAPSHOT_MAX_TOTAL_BYTES + (512 * 1024),
            "global cap failed: {} bytes",
            encoded.len()
        );
        assert!(
            bounded
                .agents
                .agents
                .iter()
                .all(|a| !a.messages.is_empty() && a.has_more_messages)
        );
    }

    #[test]
    fn bound_activity_caps_counts_text_lengths_and_total_bytes() {
        let mut resp = AgentActivityResponse {
            agent_id: "milo".into(),
            tool_calls: (0..180)
                .map(|i| AgentToolCall {
                    id: format!("tc-{i}"),
                    kind: ActivityKind::Running,
                    title: "run_command".into(),
                    target: Some("cargo test".into()),
                    targets: (0..12).map(|k| format!("file_{k}.rs")).collect(),
                    detail: Some("d".repeat(400)),
                    output: Some("o".repeat(5_000)),
                    status: ToolCallStatus::Done,
                    started_at: i as i64 * 100,
                    finished_at: Some(i as i64 * 100 + 50),
                    after_message: Some("m1".into()),
                })
                .collect(),
            thinking: (0..60)
                .map(|i| AgentThinkingSegment {
                    id: format!("th-{i}"),
                    text: "t".repeat(20_000),
                    started_at: i as i64 * 100,
                    finished_at: Some(i as i64 * 100 + 80),
                    active: false,
                    after_message: Some("m1".into()),
                })
                .collect(),
            subagents_count: 2,
            revision: 7,
        };
        bound_activity(&mut resp);
        assert!(resp.tool_calls.len() <= MAX_AGENT_TOOL_CALLS);
        assert!(resp.thinking.len() <= MAX_AGENT_THINKING_SEGMENTS);
        assert_eq!(resp.tool_calls.last().unwrap().id, "tc-179");
        assert_eq!(resp.thinking.last().unwrap().id, "th-59");
        for tc in &resp.tool_calls {
            assert!(tc.targets.len() <= 8);
            assert!(tc.output.as_ref().unwrap().chars().count() <= MAX_TOOL_OUTPUT_CHARS + 1);
        }
        for seg in &resp.thinking {
            assert!(seg.text.chars().count() <= MAX_THINKING_CHARS + 1);
        }
        let encoded = serde_json::to_vec(&resp).unwrap();
        assert!(
            encoded.len() <= MAX_ACTIVITY_TOTAL_BYTES + 64 * 1024,
            "activity payload too large: {} bytes",
            encoded.len()
        );
    }
}
