use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::extract::{Path as UrlPath, State as Shared};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use mh_core::{Sender, under_home};
use mh_i18n::Lang;
use mh_protocol::agents::{
    Agent, AgentAvatar, AgentCompletionNotice, AgentMessage, AgentMessageSender, BotConfig,
    BotListItem, BotMemory, Command, Event, Gate, Group, GroupMessage, GroupSender, Inspector,
    MemorySource, PullRequest, RunStatus, ScheduledRunNotice, ScheduledTask, Shot, ShotFile,
    Status, TaskRun, TaskTarget, VisualEvidence,
};
use mh_protocol::chat::{ActivityKind, Attachment, ChiefActivity};
use mh_protocol::history::{
    AgentActivityResponse, AgentThinkingSegment, AgentToolCall, MAX_THINKING_CHARS, ToolCallStatus,
    bound_activity,
};
use mh_protocol::{AgentId, MessageId};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, watch};

use crate::acp::Response as AcpResponse;
use crate::attachments;
use crate::chief::Voice;
use crate::context::{
    self, Speaker, agent_system_with_group, bot_system, collapse, first_words, truncate,
};
use crate::conversation::{Conversation, Input, Need, Reattached, RestEvent, Turn};
use crate::error::{ProviderError, Refusal, failed};
use crate::opencode;
use crate::scheduler::{compute_next_run_at, is_no_reply, parse_bot_mentions};
use crate::session::{End, Step, SubagentState, ToolCallDraft, sanitize_preserving_whitespace};
use crate::texts;
use crate::thread::{TurnProgress, write_atomic};
use crate::{CHIEF, Runtime, git, lock, names, now_ms, random, routing, unique};

const OUTPUT_CHARS: usize = 28;
const NOTE_CHARS: usize = 600;
const COMPLETION_SUMMARY_CHARS: usize = 360;
const ANSWER_CHARS: usize = 20_000;
const TITLE_CHARS: usize = 80;

fn reply_snippet(text: &str, error: Option<&str>, attachments: &[Attachment]) -> String {
    if !text.trim().is_empty() {
        return text.to_owned();
    }
    if let Some(err) = error.map(str::trim).filter(|s| !s.is_empty()) {
        return err.to_owned();
    }
    if !attachments.is_empty() {
        return attachments
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
    }
    String::new()
}
const THINKING_EMIT_THROTTLE_MS: i64 = 300;

#[derive(Default)]
pub(crate) struct Agents {
    live: Mutex<HashMap<AgentId, Handle>>,
    naming: Mutex<()>,
    schedule_wake: Arc<Notify>,
    group_turns: Mutex<HashMap<String, GroupTurnBatch>>,
    task_runs: Mutex<HashMap<String, TaskRunAggregate>>,
}

#[derive(Clone, Debug)]
struct TaskRunAggregate {
    pending: HashSet<AgentId>,
    any_failed: bool,
    excerpts: Vec<String>,
    first_message_id: Option<String>,
}

#[derive(Clone, Debug)]
struct GroupTurnBatch {
    group_id: String,
    supervisor_id: AgentId,
    original_prompt: String,
    pending: HashSet<AgentId>,
    replies: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TaskRunContext {
    task_id: String,
    run_id: String,
    notice_id: String,
    group_id: Option<String>,
}

#[derive(Clone)]
struct Handle {
    wake: Arc<Notify>,
    stop: Arc<watch::Sender<u64>>,
    steer: Arc<watch::Sender<u64>>,
    desk: Arc<Mutex<Desk>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Note {
    id: String,
    #[serde(default)]
    speaker: Speaker,
    text: String,
    #[serde(default)]
    attachments: Vec<Attachment>,
    #[serde(default)]
    gate: Option<String>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    group_batch: Option<String>,
    #[serde(default)]
    task_run: Option<TaskRunContext>,
    #[serde(default)]
    steer: bool,
    #[serde(skip)]
    taken: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Asked {
    gate: String,
    title: String,
}

impl Asked {
    fn notice(&self) -> String {
        let title = collapse(&self.title);
        format!(
            "The gate \"{title}\" was closed before you acted on a decision. No earlier message approves it, and this one does not either."
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    Waiting,
    Settled,
}

impl Note {
    fn new(sender: &Sender, text: String) -> Self {
        Self {
            id: unique("n"),
            speaker: sender.into(),
            text,
            attachments: Vec::new(),
            gate: None,
            group: None,
            group_batch: None,
            task_run: None,
            steer: false,
            taken: false,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Papers {
    pending: Vec<Note>,
    settled: Vec<String>,
    repo: PathBuf,
    model: String,
    effort: String,
    instructions: String,
    worktree: Option<PathBuf>,
    base: String,
    upstream: Option<String>,
    gate: Option<Gate>,
    asked: Option<Asked>,
    visual: Option<VisualEvidence>,
    pr: Option<PullRequest>,
    checks_pending: bool,
    said: String,
    note: String,
    children: HashMap<String, AgentId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent_notified_turn: Option<String>,
}

impl Papers {
    fn add(&mut self, note: Note) {
        let same = |old: &Note| old.id == note.id;
        let later = |old: &Note| !old.taken && old.gate.is_none();
        if let Some(waiting) = self.pending.iter_mut().find(|old| same(old)) {
            *waiting = note;
            return;
        }
        let ahead = self.pending.iter().position(later);
        let end = self.pending.len();
        let at = ahead.filter(|_| note.gate.is_some()).unwrap_or(end);
        self.pending.insert(at, note);
    }

    fn deliverable(&mut self) -> &mut [Note] {
        match self.gate {
            Some(_) => &mut [],
            None => &mut self.pending,
        }
    }

    fn settle(&mut self, over: impl Fn(&Note) -> bool) {
        let over = self.pending.extract_if(.., |note| over(note));
        self.settled.extend(over.map(|note| note.id));
    }

    fn forget(&mut self, gate: &str) {
        self.asked.take_if(|asked| asked.gate == gate);
    }

    fn decision(&self) -> Option<String> {
        let taken = self.pending.iter().find(|note| note.taken)?;
        taken.gate.clone()
    }

    fn undecided(&self) -> Option<&Asked> {
        let asked = self.asked.as_ref()?;
        let decided = |note: &Note| note.gate.as_ref() == Some(&asked.gate);
        (!self.pending.iter().any(decided)).then_some(asked)
    }
}

struct ActivityLog {
    file: PathBuf,
    data: AgentActivityResponse,
    last_emitted_ms: mh_protocol::UnixMs,
}

impl ActivityLog {
    fn open(data_dir: &Path, agent_id: &str, is_bot: bool) -> Self {
        let file = activity_file(data_dir, agent_id);
        let mut data = if is_bot {
            AgentActivityResponse {
                agent_id: agent_id.to_owned(),
                ..AgentActivityResponse::default()
            }
        } else {
            std::fs::read(&file)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<AgentActivityResponse>(&bytes).ok())
                .unwrap_or_else(|| AgentActivityResponse {
                    agent_id: agent_id.to_owned(),
                    ..AgentActivityResponse::default()
                })
        };
        data.agent_id = agent_id.to_owned();
        bound_activity(&mut data);
        Self {
            file,
            data,
            last_emitted_ms: 0,
        }
    }

    fn flush(&self) {
        if let Ok(bytes) = serde_json::to_vec(&self.data)
            && let Err(error) = write_atomic(&self.file, &bytes)
        {
            tracing::warn!(
                ?error,
                agent = self.data.agent_id,
                "cannot store agent activity"
            );
        }
    }
}

struct Desk {
    agent: Agent,
    papers: Papers,
    file: PathBuf,
    activity: ActivityLog,
    dismissed: bool,
}

struct ParentCompletion {
    parent_id: AgentId,
    notice: AgentCompletionNotice,
    prompt: String,
}

fn turn_key(papers: &Papers, started_at: i64) -> String {
    papers
        .settled
        .last()
        .cloned()
        .unwrap_or_else(|| format!("start:{started_at}"))
}

fn format_duration_ms(ms: u64) -> String {
    let secs = ms / 1000;
    if secs == 0 {
        return "<1s".to_owned();
    }
    let hours = secs / 3600;
    let mins = (secs % 3600) / 60;
    let rem_secs = secs % 60;
    if hours > 0 {
        format!("{hours}h {mins:02}m")
    } else if mins > 0 {
        format!("{mins}m {rem_secs:02}s")
    } else {
        format!("{rem_secs}s")
    }
}

fn extract_pr(desk: &Desk) -> Option<&PullRequest> {
    desk.papers.pr.as_ref().or(match &desk.agent.inspector {
        Some(Inspector::Pr(pr)) => Some(pr),
        Some(Inspector::Visual(visual)) => visual.pr.as_ref(),
        _ => None,
    })
}

fn build_parent_completion(
    desk: &Desk,
    parent_id: AgentId,
    posted_text: &str,
    run_error: Option<&str>,
) -> ParentCompletion {
    let agent = &desk.agent;
    let is_done = agent.status == Status::Done;
    let now = agent.finished_at.unwrap_or_else(now_ms);
    let duration_ms =
        (agent.started_at > 0 && now >= agent.started_at).then(|| (now - agent.started_at) as u64);
    let pr = extract_pr(desk);
    let pr_number = pr.map(|p| p.number);
    let pr_url = pr.map(|p| p.url.clone()).filter(|u| !u.is_empty());
    let raw_summary = if is_done {
        if !posted_text.trim().is_empty() {
            posted_text
        } else if !agent.answer.trim().is_empty() {
            &agent.answer
        } else {
            &desk.papers.note
        }
    } else if let Some(err) = run_error.filter(|e| !e.trim().is_empty()) {
        err
    } else if !desk.papers.said.trim().is_empty() {
        &desk.papers.said
    } else {
        &desk.papers.note
    };
    let summary = truncate(&collapse(raw_summary), COMPLETION_SUMMARY_CHARS);
    let status = if is_done {
        RunStatus::Done
    } else {
        RunStatus::Failed
    };
    let status_str = if is_done { "done" } else { "failed" };
    let task_title = title(&agent.task);
    let mut lines = vec![
        "[Deployed agent finished]".to_owned(),
        format!("Agent: {} ({})", agent.name, agent.id),
        format!("Folder: #{}", agent.folder),
        format!("Task: {task_title}"),
        format!("Status: {status_str}"),
    ];
    if let Some(ms) = duration_ms {
        lines.push(format!("Duration: {}", format_duration_ms(ms)));
    }
    if let Some(num) = pr_number {
        if let Some(url) = &pr_url {
            lines.push(format!("PR: #{num} ({url})"));
        } else {
            lines.push(format!("PR: #{num}"));
        }
    }
    if !summary.is_empty() {
        let label = if is_done { "Summary" } else { "Error" };
        lines.push(format!("{label}: {summary}"));
    }
    lines.push(String::new());
    lines.push(
        "Review the result, verify any follow-up actions, and report concisely to the owner if needed."
            .to_owned(),
    );
    ParentCompletion {
        parent_id,
        notice: AgentCompletionNotice {
            agent_id: agent.id.clone(),
            agent_name: agent.name.clone(),
            folder: agent.folder.clone(),
            task: task_title,
            status,
            duration_ms,
            pr_number,
            pr_url,
            summary,
            at: now,
        },
        prompt: lines.join("\n"),
    }
}

fn working(agent: &Agent) -> bool {
    matches!(agent.status, Status::Planning | Status::Running)
}

fn is_auto_archivable_status(status: Status) -> bool {
    matches!(status, Status::Done | Status::Failed)
}

fn is_active_child_status(status: Status) -> bool {
    matches!(status, Status::Planning | Status::Running | Status::Gate)
}

fn has_active_child_in(known: &[Agent], parent_id: &str) -> bool {
    known.iter().any(|child| {
        child.parent.as_deref() == Some(parent_id)
            && !child.is_bot()
            && is_active_child_status(child.status)
    })
}

fn papers_file(data_dir: &Path, id: &str) -> PathBuf {
    data_dir.join("sessions").join(id).join("agent.json")
}

fn activity_file(data_dir: &Path, id: &str) -> PathBuf {
    data_dir.join("sessions").join(id).join("activity.json")
}

fn output(agent: &Agent, papers: &Papers) -> String {
    if let Some(gate) = &papers.gate {
        return truncate(&gate.title, OUTPUT_CHARS);
    }
    match (&papers.pr, &papers.visual) {
        (Some(pr), Some(_)) => format!("PR #{} · img", pr.number),
        (Some(pr), None) => format!("PR #{}", pr.number),
        (None, Some(_)) => "img ready".to_owned(),
        (None, None) => match (agent.status, agent.progress) {
            (Status::Running, Some(progress)) => format!("{progress}%"),
            (Status::Done, _) if papers.said.is_empty() => {
                truncate(&first_words(&papers.note), OUTPUT_CHARS)
            }
            _ => truncate(&papers.said, OUTPUT_CHARS),
        },
    }
}

fn inspector(papers: &Papers) -> Option<Inspector> {
    if let Some(gate) = &papers.gate {
        return Some(Inspector::Gate(gate.clone()));
    }
    if let Some(visual) = &papers.visual {
        let pr = papers.pr.clone();
        return Some(Inspector::Visual(Box::new(VisualEvidence {
            files_changed: pr.as_ref().map_or(0, |pr| pr.files.len() as u32),
            checks_passed: pr.as_ref().map_or(0, |pr| pr.checks_passed),
            checks_total: pr.as_ref().map_or(0, |pr| pr.checks_total),
            pr,
            ..visual.clone()
        })));
    }
    if let Some(pr) = &papers.pr {
        return Some(Inspector::Pr(pr.clone()));
    }
    let note = match papers.note.as_str() {
        "" => &papers.said,
        note => note,
    };
    (!note.is_empty()).then(|| Inspector::Task {
        note: note.to_owned(),
    })
}

fn under_review(papers: &Papers) -> Option<String> {
    let gate = papers.gate.as_ref().map(|gate| gate.title.clone());
    let pr = papers.pr.as_ref().map(|pr| format!("PR #{}", pr.number));
    let visual = papers.visual.as_ref().map(|visual| visual.title.clone());
    gate.or(pr).or(visual)
}

fn same_gate(papers: &Papers, seen: Option<&str>) -> Result<(), Refusal> {
    match papers.gate.as_ref().map(|gate| gate.id.as_str()) {
        open if open == seen => Ok(()),
        Some(_) => Err(Refusal::OlderGate),
        None => Err(Refusal::ClosedGate),
    }
}

fn whole(answer: &str, lang: Lang) -> String {
    match answer.char_indices().nth(ANSWER_CHARS) {
        Some((end, _)) => format!("{}...\n\n{}", &answer[..end], texts::CUT_ANSWER.get(lang)),
        None => answer.to_owned(),
    }
}

fn title(task: &str) -> String {
    let first = task.lines().map(str::trim).find(|line| !line.is_empty());
    truncate(first.unwrap_or(""), TITLE_CHARS)
}

fn starts_work(kind: &str) -> bool {
    matches!(kind, "edit" | "delete" | "move" | "execute")
}

impl Runtime {
    fn emit_agent(&self, event: Event) {
        self.host.ctx.hub.emit(mh_protocol::Event::Agents(event));
    }

    fn known_agents(&self) -> Vec<Agent> {
        self.host.ctx.hub.snapshot().agents.agents
    }

    fn new_face(&self) -> (String, AgentAvatar) {
        let known = self.known_agents();
        let shapes = known.iter().map(|a| a.avatar.shape.clone()).collect();
        let live = known.into_iter().map(|a| a.name).collect();
        let name = names::pick(&live, &shapes, random());
        let avatar = names::avatar(&name, &shapes, random());
        (name, avatar)
    }

    fn task_face(
        &self,
        task: &str,
        name_override: Option<&str>,
        avatar_override: Option<&AgentAvatar>,
    ) -> (String, AgentAvatar) {
        let known = self.known_agents();
        let canonical = |shape: &str| {
            AgentAvatar::canonical_fold_shape(shape)
                .map(str::to_owned)
                .unwrap_or_else(|| shape.to_ascii_lowercase())
        };
        let panel_shapes: HashSet<String> = known
            .iter()
            .filter(|a| !a.is_bot() && a.is_active_in_panel())
            .map(|a| canonical(&a.avatar.shape))
            .collect();
        let active_shapes: HashSet<String> = known
            .iter()
            .filter(|a| {
                !a.is_bot()
                    && a.is_active_in_panel()
                    && matches!(a.status, Status::Planning | Status::Running | Status::Gate)
            })
            .map(|a| canonical(&a.avatar.shape))
            .collect();
        let live_names: HashSet<String> = known.into_iter().map(|a| a.name).collect();
        let base_name = name_override
            .and_then(names::sanitize_explicit_name)
            .unwrap_or_else(|| names::task_name(task));
        let name = names::unique_name(&base_name, &live_names);
        let base_avatar = names::task_avatar_for_dispatch(task, &panel_shapes, &active_shapes);
        let avatar = match avatar_override {
            Some(ov) => names::merge_avatar_override(base_avatar, ov),
            None => base_avatar,
        };
        (name, avatar)
    }

    pub(crate) fn replace_unknown_avatars(&self) {
        let known = self.known_agents();
        let mut shapes: HashSet<_> = known
            .iter()
            .flat_map(|a| [a.avatar.shape.clone(), a.name.to_lowercase()])
            .collect();
        for mut agent in known {
            if agent.is_bot() {
                continue;
            }
            if !AgentAvatar::is_known_shape(&agent.avatar.shape) {
                agent.avatar = names::avatar(&agent.name, &shapes, random());
                shapes.insert(agent.avatar.shape.clone());
                self.emit_agent(Event::AgentUpserted(Box::new(agent)));
            }
        }
    }

    fn find_agent(&self, wanted: &str) -> Result<Agent, Refusal> {
        let agents = self.known_agents();
        agents
            .iter()
            .find(|agent| agent.id == wanted)
            .or_else(|| {
                agents
                    .iter()
                    .find(|agent| agent.name.to_lowercase() == wanted.to_lowercase())
            })
            .cloned()
            .ok_or(Refusal::NoAgent)
    }

    fn find_group(&self, wanted: &str) -> Result<Group, Refusal> {
        let groups = self.host.ctx.hub.snapshot().agents.groups;
        groups
            .iter()
            .find(|group| group.id == wanted)
            .or_else(|| {
                groups
                    .iter()
                    .find(|group| group.name.to_lowercase() == wanted.to_lowercase())
            })
            .cloned()
            .ok_or(Refusal::NoGroup)
    }

    fn inherited_group(&self, agent: &Agent) -> Option<mh_protocol::GroupId> {
        let state = self.host.ctx.hub.snapshot().agents;
        state.agent_group(agent).map(|group| group.id.clone())
    }

    fn update(&self, desk: &Mutex<Desk>, change: impl FnOnce(&mut Desk)) {
        let mut desk = lock(desk);
        change(&mut desk);
        self.show(&mut desk);
    }

    fn show(&self, desk: &mut Desk) {
        if desk.dismissed {
            return;
        }
        if let Err(error) = self.store(desk) {
            tracing::error!(?error, agent = desk.agent.id, "cannot store an agent");
        }
        self.publish(desk);
    }

    fn store(&self, desk: &mut Desk) -> Result<(), Refusal> {
        desk.agent.output = output(&desk.agent, &desk.papers);
        desk.agent.inspector = inspector(&desk.papers);
        let papers = serde_json::to_vec_pretty(&desk.papers).map_err(failed)?;
        write_atomic(&desk.file, &papers).map_err(failed)
    }

    fn publish(&self, desk: &Desk) {
        self.emit_agent(Event::AgentUpserted(Box::new(desk.agent.clone())));
    }

    fn advance(&self, desk: &Mutex<Desk>, status: Status, progress: Option<u8>) {
        let mut desk = lock(desk);
        if desk.dismissed || desk.papers.gate.is_some() || !working(&desk.agent) {
            return;
        }
        let progress = progress.or(desk.agent.progress);
        if (desk.agent.status, desk.agent.progress) == (status, progress) {
            return;
        }
        desk.agent.status = status;
        desk.agent.progress = progress;
        desk.agent.output = output(&desk.agent, &desk.papers);
        self.emit_agent(Event::AgentProgress {
            id: desk.agent.id.clone(),
            status,
            progress,
            output: desk.agent.output.clone(),
        });
    }

    fn advance_plan(
        &self,
        desk: &Mutex<Desk>,
        status: Status,
        progress: Option<u8>,
        steps: Vec<mh_protocol::agents::PlanStep>,
    ) {
        let mut desk = lock(desk);
        if desk.dismissed || desk.papers.gate.is_some() || !working(&desk.agent) {
            return;
        }
        let plan_changed = !steps.is_empty() && desk.agent.plan != steps;
        let progress = if plan_changed {
            progress
        } else {
            progress.or(desk.agent.progress)
        };
        let state_changed = (desk.agent.status, desk.agent.progress) != (status, progress);
        if !plan_changed && !state_changed {
            return;
        }
        desk.agent.status = status;
        desk.agent.progress = progress;
        desk.agent.output = output(&desk.agent, &desk.papers);
        if plan_changed {
            desk.agent.plan = steps;
            self.emit_agent(Event::AgentUpserted(Box::new(desk.agent.clone())));
        } else {
            self.emit_agent(Event::AgentProgress {
                id: desk.agent.id.clone(),
                status,
                progress,
                output: desk.agent.output.clone(),
            });
        }
    }

    pub(crate) async fn agents(
        self: Arc<Self>,
        sender: Sender,
        command: Command,
    ) -> Result<(), Refusal> {
        match command {
            Command::Dispatch {
                project,
                task,
                provider,
                model,
                effort,
                agent_profile: _,
                name,
                avatar,
                parent,
            } => {
                let effective_parent = parent.or_else(|| match &sender {
                    Sender::Agent(id) if id == CHIEF || self.find_bot(id).is_ok() => {
                        Some(id.clone())
                    }
                    _ => None,
                });
                let task = Note::new(&sender, task);
                self.dispatch(
                    &project,
                    task,
                    provider,
                    model,
                    effort,
                    name,
                    avatar.map(|a| *a),
                    effective_parent,
                )
                .await
            }
            Command::SetEffort { agent, effort } => {
                let handle = self.handle(&agent)?;
                let (provider, model) = {
                    let desk = lock(&handle.desk);
                    let model = if !desk.papers.model.trim().is_empty() {
                        desk.papers.model.clone()
                    } else {
                        desk.agent.model.clone().unwrap_or_default()
                    };
                    (desk.agent.provider.clone(), model)
                };
                let snapshot = self.host.ctx.hub.snapshot();
                let canonical = mh_protocol::providers::canonical_id(&provider);
                let provider_info = snapshot
                    .providers
                    .providers
                    .iter()
                    .find(|p| mh_protocol::providers::canonical_id(&p.id) == canonical);
                let effective_model = if !model.trim().is_empty() {
                    model
                } else {
                    snapshot
                        .settings
                        .providers
                        .iter()
                        .find(|p| mh_protocol::providers::canonical_id(&p.id) == canonical)
                        .map(|p| p.default_model.trim().to_owned())
                        .unwrap_or_default()
                };
                let trimmed = effort.trim();
                let reconciled = if trimmed.is_empty() {
                    None
                } else {
                    mh_protocol::providers::reconcile_effort_for(
                        provider_info,
                        &effective_model,
                        trimmed,
                    )
                };
                let effort = reconciled.clone().unwrap_or_default();
                self.update(&handle.desk, |desk| {
                    desk.papers.effort = effort.clone();
                    desk.agent.effort = reconciled.clone();
                });
                Ok(())
            }
            Command::SendMessage {
                agent,
                text,
                attachments,
                reply_to,
            } => {
                if text.trim().is_empty() && attachments.is_empty() {
                    return Err(Refusal::EmptyNote);
                }
                let resolved = attachments
                    .iter()
                    .map(|item| attachments::resolve(&self.host.ctx.data_dir, &item.id))
                    .collect::<Result<Vec<_>, _>>()?;
                let handle = self.handle(&agent)?;
                self.deliver_live_note(&handle, &sender, text, resolved, None, reply_to)
            }
            Command::ApproveGate { agent, gate } => {
                let handle = self.handle(&agent)?;
                self.decide(&handle, &sender, gate.as_deref(), true, |subject| {
                    let subject = subject.ok_or(Refusal::NothingToReview)?;
                    Ok(format!("Approved: {subject}. You can continue."))
                })
            }
            Command::RequestChanges { agent, gate, note } => {
                if note.trim().is_empty() {
                    return Err(Refusal::EmptyNote);
                }
                let handle = self.handle(&agent)?;
                if gate.is_none() && lock(&handle.desk).papers.gate.is_none() {
                    return self.deliver_live_note(&handle, &sender, note, Vec::new(), None, None);
                }
                self.decide(&handle, &sender, gate.as_deref(), false, |_| Ok(note))
            }
            Command::RequestChangesAudio {
                agent,
                gate,
                mime,
                data_b64,
                reply_to,
            } => {
                let voice = Voice::new(mime, data_b64)?;
                let handle = self.handle(&agent)?;
                let epoch = *handle.stop.borrow();
                let live_note = {
                    let desk = lock(&handle.desk);
                    if desk.dismissed {
                        return Err(Refusal::NoAgent);
                    }
                    let live = gate.is_none() && desk.papers.gate.is_none();
                    if !live {
                        self.reviewed(&desk, &sender, gate.as_deref())?;
                    } else if desk.agent.is_bot_paused() {
                        return Err(Refusal::BotPaused);
                    }
                    live
                };
                let note = self.listen(voice).await?;
                if live_note {
                    if *handle.stop.borrow() != epoch {
                        return Err(Refusal::AgentStopped);
                    }
                    return self.deliver_live_note(
                        &handle,
                        &sender,
                        note,
                        Vec::new(),
                        None,
                        reply_to,
                    );
                }
                self.decide(&handle, &sender, gate.as_deref(), false, |_| {
                    let stopped = *handle.stop.borrow() != epoch;
                    (!stopped).then_some(note).ok_or(Refusal::AgentStopped)
                })
            }
            Command::Stop { agent } => {
                let handle = self.handle(&agent)?;
                let parent_id = {
                    let mut desk = lock(&handle.desk);
                    handle.stop.send_modify(|epoch| *epoch += 1);
                    if matches!(desk.agent.status, Status::Done | Status::Failed) {
                        return Err(Refusal::Ended);
                    }
                    desk.papers.settle(|_| true);
                    desk.papers.parent_notified_turn =
                        Some(turn_key(&desk.papers, desk.agent.started_at));
                    let note = texts::STOPPED.get(self.host.ctx.hub.lang());
                    self.settle(&mut desk, Status::Failed, note);
                    desk.agent.parent.clone()
                };
                if let Some(parent_id) = parent_id {
                    self.try_auto_archive_parent(&parent_id);
                }
                Ok(())
            }
            Command::Resume { agent, text } => {
                let handle = self.handle(&agent)?;
                let text = text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
                if let Some(text) = text {
                    return self.deliver_live_note(&handle, &sender, text, Vec::new(), None, None);
                }
                self.update(&handle.desk, |desk| {
                    desk.agent.archived = false;
                    desk.agent.recovered = true;
                });
                Ok(())
            }
            Command::Dismiss { agent } => {
                let agent = self.find_agent(&agent)?;
                self.dismiss(&mut lock(&self.agents.live), &agent);
                Ok(())
            }
            Command::Report {
                agent,
                progress,
                output,
            } => {
                let handle = self.handle(&agent)?;
                self.update(&handle.desk, |desk| {
                    if let Some(progress) = progress {
                        desk.agent.progress = Some(progress.min(100));
                    }
                    if let Some(said) = output {
                        desk.papers.said = collapse(&said);
                    }
                });
                Ok(())
            }
            Command::OpenGate(request) => {
                let handle = self.handle(&request.agent)?;
                let (files, diff_omitted) =
                    match self.changed_files(&handle.desk, &request.paths).await? {
                        Some(diff) if diff.files.is_empty() && !request.paths.is_empty() => {
                            return Err(Refusal::NoChanges);
                        }
                        Some(diff) => (diff.files, diff.truncated),
                        None => (Vec::new(), false),
                    };
                let mut desk = lock(&handle.desk);
                if desk.agent.status == Status::Failed {
                    return Err(Refusal::AgentStopped);
                }
                let id = unique("g");
                desk.agent.status = Status::Gate;
                desk.agent.archived = false;
                desk.agent.recovered = false;
                desk.agent.finished_at = None;
                desk.papers.asked = Some(Asked {
                    gate: id.clone(),
                    title: request.title.clone(),
                });
                desk.papers.gate = Some(Gate {
                    id,
                    title: request.title,
                    summary: request.summary,
                    facts: request.facts,
                    files,
                    requested_at: now_ms(),
                    diff_omitted,
                });
                self.show(&mut desk);
                Ok(())
            }
            Command::AttachPr { agent } => {
                let handle = self.handle(&agent)?;
                if self.refresh_pr(&handle.desk).await.map_err(failed)? {
                    Ok(())
                } else {
                    Err(Refusal::NoPullRequest)
                }
            }
            Command::AttachEvidence(request) => {
                let handle = self.handle(&request.agent)?;
                let id = lock(&handle.desk).agent.id.clone();
                let visual = VisualEvidence {
                    title: request.title,
                    summary: request.summary,
                    before: request
                        .before
                        .map(|shot| self.store_shot(&id, "before", shot))
                        .transpose()?,
                    after: self.store_shot(&id, "after", request.after)?,
                    notes: request.notes,
                    pr: None,
                    files_changed: 0,
                    checks_passed: 0,
                    checks_total: 0,
                };
                self.update(&handle.desk, |desk| {
                    desk.papers.visual = Some(visual);
                    desk.agent.approved = false;
                });
                Ok(())
            }
            Command::UpsertGroup {
                id,
                name,
                members,
                chief,
                rules,
                project,
                is_bot_group,
                notifications,
            } => {
                let name = name.trim().to_owned();
                if name.is_empty() {
                    return Err(Refusal::EmptyGroupName);
                }
                let now = now_ms();
                let existing = id.as_deref().and_then(|gid| self.find_group(gid).ok());
                let is_bot_group =
                    is_bot_group || existing.as_ref().is_some_and(|g| g.is_bot_group);
                if !is_bot_group {
                    return Err(Refusal::NotBotGroup);
                }
                let chief = match chief {
                    Some(chief) if !chief.trim().is_empty() => {
                        let member = members
                            .iter()
                            .any(|m| m.eq_ignore_ascii_case(chief.as_str()));
                        if !member {
                            return Err(Refusal::ChiefNotMember);
                        }
                        Some(chief)
                    }
                    Some(_) => None,
                    None => existing
                        .as_ref()
                        .and_then(|group| group.chief.clone())
                        .filter(|chief| {
                            members
                                .iter()
                                .any(|m| m.eq_ignore_ascii_case(chief.as_str()))
                        }),
                };
                let rules_text = rules.map(|r| r.trim().to_owned());
                let resolved_project = match project {
                    Some(p) => {
                        let trimmed = p.trim();
                        if trimmed.is_empty() {
                            Some(None)
                        } else {
                            let settings = self.host.settings();
                            let found = routing::resolve(&settings.projects, trimmed)?;
                            Some(Some(found.id.clone()))
                        }
                    }
                    None => None,
                };
                let previous_members = existing.as_ref().map(|g| g.members.clone());
                let group = match existing {
                    Some(mut g) => {
                        g.name = name;
                        g.members = members;
                        g.chief = chief;
                        if is_bot_group {
                            g.is_bot_group = true;
                        }
                        if let Some(n) = notifications {
                            g.notifications = n;
                        }
                        if let Some(rules_text) = rules_text {
                            g.rules = rules_text;
                        }
                        if let Some(project_id) = resolved_project {
                            g.project = project_id;
                        }
                        g.updated_at = now;
                        g
                    }
                    None => {
                        let gid = id
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or_else(|| unique(&names::slug(&name, 24)));
                        Group {
                            id: gid,
                            name,
                            members,
                            chief,
                            rules: rules_text.unwrap_or_default(),
                            project: resolved_project.flatten(),
                            is_bot_group,
                            notifications: notifications.unwrap_or(true),
                            pinned: false,
                            created_at: now,
                            updated_at: now,
                            messages: Vec::new(),
                            total_messages: 0,
                            has_more_messages: false,
                        }
                    }
                };
                if group.is_bot_group
                    && let Some(prev_members) = previous_members
                {
                    let snapshot = self.host.ctx.hub.snapshot().agents;
                    let canonical_id = |member_ref: &str| -> String {
                        snapshot
                            .bots()
                            .find(|b| b.id == member_ref || b.name.eq_ignore_ascii_case(member_ref))
                            .map(|b| b.id.clone())
                            .unwrap_or_else(|| member_ref.to_owned())
                    };
                    let current_ids: HashSet<String> =
                        group.members.iter().map(|m| canonical_id(m)).collect();
                    let mut removed_refs: Vec<String> = Vec::new();
                    for prev in prev_members {
                        let cid = canonical_id(&prev);
                        if !current_ids.contains(&cid) {
                            removed_refs.push(prev);
                            if !removed_refs.iter().any(|r| r.eq_ignore_ascii_case(&cid)) {
                                removed_refs.push(cid.clone());
                            }
                            if let Some(bot) = snapshot.bots().find(|b| b.id == cid)
                                && !removed_refs
                                    .iter()
                                    .any(|r| r.eq_ignore_ascii_case(&bot.name))
                            {
                                removed_refs.push(bot.name.clone());
                            }
                        }
                    }
                    if !removed_refs.is_empty() {
                        self.reconcile_group_tasks_after_member_removal(&group, &removed_refs, now);
                    }
                }
                self.emit_agent(Event::GroupUpserted(Box::new(group)));
                self.agents.schedule_wake.notify_one();
                Ok(())
            }
            Command::RemoveGroup { id } => {
                let group = self.find_group(&id)?;
                let tasks = self.host.ctx.hub.snapshot().agents.scheduled_tasks;
                for task in tasks {
                    if matches!(&task.target, TaskTarget::Group { group_id, .. } if group_id == &group.id)
                    {
                        self.emit_agent(Event::ScheduledTaskRemoved { id: task.id });
                    }
                }
                self.emit_agent(Event::GroupRemoved { id: group.id });
                self.agents.schedule_wake.notify_one();
                Ok(())
            }
            Command::SendGroupMessage {
                group,
                text,
                attachments,
                reply_to,
            } => {
                if text.trim().is_empty() && attachments.is_empty() {
                    return Err(Refusal::EmptyMessage);
                }
                let resolved = attachments
                    .iter()
                    .map(|item| attachments::resolve(&self.host.ctx.data_dir, &item.id))
                    .collect::<Result<Vec<_>, _>>()?;
                let group = self.find_group(&group)?;
                if !group.is_bot_group {
                    return Err(Refusal::NotBotGroup);
                }
                self.deliver_group_message(&sender, group, text, resolved, reply_to)
                    .await
            }
            Command::SendGroupAudio {
                group,
                mime,
                data_b64,
                reply_to,
            } => {
                let voice = Voice::new(mime, data_b64)?;
                let existing = self.find_group(&group)?;
                if !existing.is_bot_group {
                    return Err(Refusal::NotBotGroup);
                }
                let text = self.listen(voice).await?;
                let group = self.find_group(&existing.id)?;
                if !group.is_bot_group {
                    return Err(Refusal::NotBotGroup);
                }
                self.deliver_group_message(&sender, group, text, Vec::new(), reply_to)
                    .await
            }
            Command::UpsertBot(input) => self.upsert_bot(*input).await,
            Command::RemoveBot { id } => {
                let bot = self.find_bot(&id)?;
                let now = now_ms();
                let snapshot = self.host.ctx.hub.snapshot().agents;
                for task in &snapshot.scheduled_tasks {
                    if matches!(&task.target, TaskTarget::Bot { bot_id } if bot_id == &bot.id) {
                        self.emit_agent(Event::ScheduledTaskRemoved {
                            id: task.id.clone(),
                        });
                    }
                }
                let removed_refs = [bot.id.clone(), bot.name.clone()];
                for mut group in snapshot.groups {
                    let had_member = group
                        .members
                        .iter()
                        .any(|m| m == &bot.id || m.eq_ignore_ascii_case(&bot.name));
                    let had_chief = group.matches_chief(&bot);
                    if had_member || had_chief {
                        group
                            .members
                            .retain(|m| m != &bot.id && !m.eq_ignore_ascii_case(&bot.name));
                        if had_chief {
                            group.chief = None;
                        }
                        group.updated_at = now;
                        if group.is_bot_group {
                            self.reconcile_group_tasks_after_member_removal(
                                &group,
                                &removed_refs,
                                now,
                            );
                        }
                        self.emit_agent(Event::GroupUpserted(Box::new(group)));
                    }
                }
                self.dismiss(&mut lock(&self.agents.live), &bot);
                self.agents.schedule_wake.notify_one();
                Ok(())
            }
            Command::SetBotPaused { id, paused } => {
                let mut bot = self.find_bot(&id)?;
                if let Some(cfg) = bot.bot.as_mut() {
                    cfg.paused = paused;
                }
                if let Some(handle) = lock(&self.agents.live).get(&bot.id).cloned() {
                    self.update(&handle.desk, |desk| {
                        if let Some(cfg) = desk.agent.bot.as_mut() {
                            cfg.paused = paused;
                        }
                    });
                } else {
                    self.emit_agent(Event::AgentUpserted(Box::new(bot)));
                }
                self.agents.schedule_wake.notify_one();
                Ok(())
            }
            Command::SetBotNotifications { id, notifications } => {
                let mut bot = self.find_bot(&id)?;
                if let Some(cfg) = bot.bot.as_mut() {
                    cfg.notifications = notifications;
                }
                if let Some(handle) = lock(&self.agents.live).get(&bot.id).cloned() {
                    self.update(&handle.desk, |desk| {
                        if let Some(cfg) = desk.agent.bot.as_mut() {
                            cfg.notifications = notifications;
                        }
                    });
                } else {
                    self.emit_agent(Event::AgentUpserted(Box::new(bot)));
                }
                Ok(())
            }
            Command::SetBotPinned { id, pinned } => {
                let mut bot = self.find_bot(&id)?;
                let was_pinned = bot.is_bot_pinned();
                if let Some(cfg) = bot.bot.as_mut() {
                    cfg.pinned = pinned;
                }
                if let Some(handle) = lock(&self.agents.live).get(&bot.id).cloned() {
                    self.update(&handle.desk, |desk| {
                        if let Some(cfg) = desk.agent.bot.as_mut() {
                            cfg.pinned = pinned;
                        }
                    });
                } else {
                    self.emit_agent(Event::AgentUpserted(Box::new(bot.clone())));
                }
                if was_pinned != pinned {
                    self.prune_item_from_section_order(
                        was_pinned,
                        &BotListItem::Bot { id: bot.id },
                    );
                }
                Ok(())
            }
            Command::SetGroupPinned { id, pinned } => {
                let mut group = self.find_group(&id)?;
                if !group.is_bot_group {
                    return Err(Refusal::NotBotGroup);
                }
                let was_pinned = group.pinned;
                group.pinned = pinned;
                group.updated_at = now_ms();
                let gid = group.id.clone();
                self.emit_agent(Event::GroupUpserted(Box::new(group)));
                if was_pinned != pinned {
                    self.prune_item_from_section_order(was_pinned, &BotListItem::Group { id: gid });
                }
                Ok(())
            }
            Command::ReorderBots { pinned, items } => {
                let snapshot = self.host.ctx.hub.snapshot().agents;
                let mut canonical: Vec<BotListItem> = Vec::with_capacity(items.len());
                for item in items {
                    match item {
                        BotListItem::Bot { id } => {
                            let bot = snapshot
                                .bots()
                                .find(|b| b.id == id || b.name.eq_ignore_ascii_case(&id))
                                .ok_or(Refusal::NoBot)?;
                            if bot.is_bot_pinned() != pinned {
                                return Err(Refusal::CrossSectionReorder);
                            }
                            if snapshot.bot_belongs_to_any_group(bot) {
                                continue;
                            }
                            let entry = BotListItem::Bot { id: bot.id.clone() };
                            if !canonical.contains(&entry) {
                                canonical.push(entry);
                            }
                        }
                        BotListItem::Group { id } => {
                            let group = snapshot
                                .groups
                                .iter()
                                .find(|g| g.id == id || g.name.eq_ignore_ascii_case(&id))
                                .ok_or(Refusal::NoGroup)?;
                            if !group.is_bot_group {
                                return Err(Refusal::NotBotGroup);
                            }
                            if group.pinned != pinned {
                                return Err(Refusal::CrossSectionReorder);
                            }
                            let entry = BotListItem::Group {
                                id: group.id.clone(),
                            };
                            if !canonical.contains(&entry) {
                                canonical.push(entry);
                            }
                        }
                    }
                }
                for existing in snapshot.ordered_bot_items(pinned) {
                    if !canonical.contains(&existing) {
                        canonical.push(existing);
                    }
                }
                self.emit_agent(Event::BotsOrderUpdated {
                    pinned,
                    items: canonical,
                });
                Ok(())
            }
            Command::AssignBotToGroup {
                bot,
                group,
                position,
            } => {
                let bot = self.find_bot(&bot)?;
                let mut group = self.find_group(&group)?;
                if !group.is_bot_group {
                    return Err(Refusal::NotBotGroup);
                }
                group
                    .members
                    .retain(|m| m != &bot.id && !m.eq_ignore_ascii_case(&bot.name));
                let idx = position
                    .map(|p| p.min(group.members.len()))
                    .unwrap_or(group.members.len());
                group.members.insert(idx, bot.id.clone());
                group.updated_at = now_ms();
                self.emit_agent(Event::GroupUpserted(Box::new(group)));
                self.prune_item_from_section_order(
                    bot.is_bot_pinned(),
                    &BotListItem::Bot { id: bot.id },
                );
                self.agents.schedule_wake.notify_one();
                Ok(())
            }
            Command::RemoveBotFromGroup { bot, group } => {
                let bot = self.find_bot(&bot)?;
                let mut group = self.find_group(&group)?;
                if !group.is_bot_group {
                    return Err(Refusal::NotBotGroup);
                }
                let now = now_ms();
                group
                    .members
                    .retain(|m| m != &bot.id && !m.eq_ignore_ascii_case(&bot.name));
                if group.matches_chief(&bot) {
                    group.chief = None;
                }
                group.updated_at = now;
                self.reconcile_group_tasks_after_member_removal(
                    &group,
                    &[bot.id.clone(), bot.name.clone()],
                    now,
                );
                self.emit_agent(Event::GroupUpserted(Box::new(group)));
                self.agents.schedule_wake.notify_one();
                Ok(())
            }
            Command::ReorderGroupMembers { group, members } => {
                let mut group = self.find_group(&group)?;
                if !group.is_bot_group {
                    return Err(Refusal::NotBotGroup);
                }
                let snapshot = self.host.ctx.hub.snapshot().agents;
                let mut reordered: Vec<AgentId> = Vec::with_capacity(group.members.len());
                for wanted in members {
                    let resolved = snapshot
                        .bots()
                        .find(|b| b.id == wanted || b.name.eq_ignore_ascii_case(&wanted));
                    if let Some(member) = group.members.iter().find(|m| {
                        **m == wanted
                            || m.eq_ignore_ascii_case(&wanted)
                            || resolved
                                .is_some_and(|b| **m == b.id || m.eq_ignore_ascii_case(&b.name))
                    }) && !reordered.iter().any(|seen| seen == member)
                    {
                        reordered.push(member.clone());
                    }
                }
                for existing in &group.members {
                    if !reordered.iter().any(|seen| seen == existing) {
                        reordered.push(existing.clone());
                    }
                }
                group.members = reordered;
                group.updated_at = now_ms();
                self.emit_agent(Event::GroupUpserted(Box::new(group)));
                Ok(())
            }
            Command::SetBotProvider {
                id,
                provider,
                model,
                effort,
            } => {
                let mut bot = self.find_bot(&id)?;
                let provider = mh_protocol::providers::canonical_id(&provider).to_owned();
                let model = model.map(|m| m.trim().to_owned()).filter(|m| !m.is_empty());
                let provider_changed =
                    provider != mh_protocol::providers::canonical_id(&bot.provider);
                let snapshot = self.host.ctx.hub.snapshot();
                let provider_config = snapshot
                    .settings
                    .providers
                    .iter()
                    .find(|p| mh_protocol::providers::canonical_id(&p.id) == provider);
                let provider_info = snapshot
                    .providers
                    .providers
                    .iter()
                    .find(|p| mh_protocol::providers::canonical_id(&p.id) == provider);
                let effective_model = model
                    .as_deref()
                    .unwrap_or_else(|| provider_config.map_or("", |p| p.default_model.trim()));
                let effort = effort
                    .map(|e| e.trim().to_owned())
                    .filter(|e| !e.is_empty())
                    .or_else(|| {
                        if provider_changed {
                            provider_config
                                .map(|p| p.default_effort.trim().to_owned())
                                .filter(|e| !e.is_empty())
                        } else {
                            None
                        }
                    })
                    .and_then(|e| {
                        mh_protocol::providers::reconcile_effort_for(
                            provider_info,
                            effective_model,
                            &e,
                        )
                    });
                bot.provider = provider.clone();
                bot.model = model.clone();
                bot.effort = effort.clone();
                if let Some(handle) = lock(&self.agents.live).get(&bot.id).cloned() {
                    self.update(&handle.desk, |desk| {
                        desk.agent.provider = provider.clone();
                        desk.agent.model = model.clone();
                        desk.agent.effort = effort.clone();
                        desk.papers.model = model.clone().unwrap_or_default();
                        desk.papers.effort = effort.clone().unwrap_or_default();
                    });
                } else {
                    if let Ok(mut papers) = self.papers(&bot) {
                        papers.model = model.unwrap_or_default();
                        papers.effort = effort.unwrap_or_default();
                        let file = papers_file(&self.host.ctx.data_dir, &bot.id);
                        if let Ok(bytes) = serde_json::to_vec_pretty(&papers) {
                            let _ = write_atomic(&file, &bytes);
                        }
                    }
                    self.emit_agent(Event::AgentUpserted(Box::new(bot)));
                }
                Ok(())
            }
            Command::UpsertBotMemory {
                bot,
                id,
                text,
                source,
                category,
                from_agent,
            } => {
                let text = text.trim().to_owned();
                if text.is_empty() {
                    return Err(Refusal::EmptyMemory);
                }
                let mut agent = self.find_bot(&bot)?;
                let now = now_ms();
                let resolved_source = match &sender {
                    Sender::Agent(_) => MemorySource::Bot,
                    Sender::Owner => source.unwrap_or(MemorySource::Owner),
                };
                let resolved_category = category.unwrap_or_default();
                let resolved_from = from_agent
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty());
                let apply_mem = |cfg: &mut BotConfig| {
                    if let Some(existing_id) = id.as_deref()
                        && let Some(item) = cfg.memories.iter_mut().find(|m| m.id == existing_id)
                    {
                        item.text = text.clone();
                        if category.is_some() {
                            item.category = resolved_category;
                        }
                        if resolved_from.is_some() {
                            item.from_agent = resolved_from.clone();
                        }
                        item.updated_at = now;
                        return;
                    }
                    cfg.memories.insert(
                        0,
                        BotMemory {
                            id: id
                                .clone()
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or_else(|| unique("bm")),
                            text: text.clone(),
                            source: resolved_source,
                            category: resolved_category,
                            from_agent: resolved_from.clone(),
                            created_at: now,
                            updated_at: now,
                        },
                    );
                };
                if let Some(handle) = lock(&self.agents.live).get(&agent.id).cloned() {
                    self.update(&handle.desk, |desk| {
                        if let Some(cfg) = desk.agent.bot.as_mut() {
                            apply_mem(cfg);
                        }
                    });
                } else {
                    if let Some(cfg) = agent.bot.as_mut() {
                        apply_mem(cfg);
                    }
                    self.emit_agent(Event::AgentUpserted(Box::new(agent)));
                }
                Ok(())
            }
            Command::RemoveBotMemory { bot, id } => {
                let mut agent = self.find_bot(&bot)?;
                if let Some(handle) = lock(&self.agents.live).get(&agent.id).cloned() {
                    self.update(&handle.desk, |desk| {
                        if let Some(cfg) = desk.agent.bot.as_mut() {
                            cfg.memories.retain(|m| m.id != id);
                        }
                    });
                } else {
                    if let Some(cfg) = agent.bot.as_mut() {
                        cfg.memories.retain(|m| m.id != id);
                    }
                    self.emit_agent(Event::AgentUpserted(Box::new(agent)));
                }
                Ok(())
            }
            Command::UpsertBotWiki {
                bot,
                id,
                title,
                content,
                updated_by,
            } => {
                let title = title.trim().to_owned();
                let content = content.trim().to_owned();
                if title.is_empty() || content.is_empty() {
                    return Err(Refusal::EmptyMemory);
                }
                let mut agent = self.find_bot(&bot)?;
                let now = now_ms();
                let author = updated_by
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty());
                let apply_wiki = |cfg: &mut BotConfig| {
                    if let Some(existing_id) = id.as_deref()
                        && let Some(item) = cfg.wiki.iter_mut().find(|w| w.id == existing_id)
                    {
                        item.title = title.clone();
                        item.content = content.clone();
                        if author.is_some() {
                            item.updated_by = author.clone();
                        }
                        item.updated_at = now;
                        return;
                    }
                    cfg.wiki.insert(
                        0,
                        mh_protocol::agents::BotWikiEntry {
                            id: id
                                .clone()
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or_else(|| unique("bw")),
                            title: title.clone(),
                            content: content.clone(),
                            updated_by: author.clone(),
                            created_at: now,
                            updated_at: now,
                        },
                    );
                };
                if let Some(handle) = lock(&self.agents.live).get(&agent.id).cloned() {
                    self.update(&handle.desk, |desk| {
                        if let Some(cfg) = desk.agent.bot.as_mut() {
                            apply_wiki(cfg);
                        }
                    });
                } else {
                    if let Some(cfg) = agent.bot.as_mut() {
                        apply_wiki(cfg);
                    }
                    self.emit_agent(Event::AgentUpserted(Box::new(agent)));
                }
                Ok(())
            }
            Command::RemoveBotWiki { bot, id } => {
                let mut agent = self.find_bot(&bot)?;
                if let Some(handle) = lock(&self.agents.live).get(&agent.id).cloned() {
                    self.update(&handle.desk, |desk| {
                        if let Some(cfg) = desk.agent.bot.as_mut() {
                            cfg.wiki.retain(|w| w.id != id);
                        }
                    });
                } else {
                    if let Some(cfg) = agent.bot.as_mut() {
                        cfg.wiki.retain(|w| w.id != id);
                    }
                    self.emit_agent(Event::AgentUpserted(Box::new(agent)));
                }
                Ok(())
            }
            Command::SetBotRules {
                id,
                rules,
                override_local_setup,
            } => {
                let mut agent = self.find_bot(&id)?;
                let rules = rules.trim().to_owned();
                let apply_rules = |cfg: &mut BotConfig| {
                    cfg.rules = rules.clone();
                    if let Some(override_local) = override_local_setup {
                        cfg.override_local_setup = override_local;
                    }
                };
                if let Some(handle) = lock(&self.agents.live).get(&agent.id).cloned() {
                    self.update(&handle.desk, |desk| {
                        if let Some(cfg) = desk.agent.bot.as_mut() {
                            apply_rules(cfg);
                        }
                    });
                } else {
                    if let Some(cfg) = agent.bot.as_mut() {
                        apply_rules(cfg);
                    }
                    self.emit_agent(Event::AgentUpserted(Box::new(agent)));
                }
                Ok(())
            }
            Command::SetBotSelfLearning { id, enabled } => {
                let mut agent = self.find_bot(&id)?;
                if let Some(handle) = lock(&self.agents.live).get(&agent.id).cloned() {
                    self.update(&handle.desk, |desk| {
                        if let Some(cfg) = desk.agent.bot.as_mut() {
                            cfg.self_learning = enabled;
                        }
                    });
                } else {
                    if let Some(cfg) = agent.bot.as_mut() {
                        cfg.self_learning = enabled;
                    }
                    self.emit_agent(Event::AgentUpserted(Box::new(agent)));
                }
                Ok(())
            }
            Command::SendBotHandoff {
                from_bot,
                to_bot,
                text,
            } => {
                let text = text.trim().to_owned();
                if text.is_empty() {
                    return Err(Refusal::EmptyTask);
                }
                let source = self.find_bot(&from_bot)?;
                let target = self.find_bot(&to_bot)?;
                if target.is_bot_paused() {
                    return Err(Refusal::BotPaused);
                }
                let note = format!("[Handoff from @{}] {text}", source.name);
                let handle = self.handle(&target.id)?;
                self.deliver_live_note(
                    &handle,
                    &Sender::Agent(source.id),
                    note,
                    Vec::new(),
                    None,
                    None,
                )
            }
            Command::UpsertScheduledTask(input) => self.upsert_scheduled_task(*input),
            Command::RemoveScheduledTask { id } => {
                let task = self.find_task(&id)?;
                self.emit_agent(Event::ScheduledTaskRemoved { id: task.id });
                self.agents.schedule_wake.notify_one();
                Ok(())
            }
            Command::SetScheduledTaskEnabled { id, enabled } => {
                let mut task = self.find_task(&id)?;
                let now = now_ms();
                task.enabled = enabled;
                task.next_run_at = enabled
                    .then(|| compute_next_run_at(&task.schedule, now))
                    .flatten();
                task.updated_at = now;
                self.emit_agent(Event::ScheduledTaskUpserted(Box::new(task)));
                self.agents.schedule_wake.notify_one();
                Ok(())
            }
            Command::RunScheduledTaskNow { id } => {
                self.execute_scheduled_task(&id, true)?;
                Ok(())
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn dispatch(
        self: &Arc<Self>,
        folder: &str,
        task: Note,
        provider: Option<String>,
        model: Option<String>,
        effort: Option<String>,
        name_override: Option<String>,
        avatar_override: Option<AgentAvatar>,
        parent: Option<AgentId>,
    ) -> Result<(), Refusal> {
        let settings = self.host.settings();
        let project = routing::resolve(&settings.projects, folder)?;
        if task.text.trim().is_empty() {
            return Err(Refusal::EmptyTask);
        }
        let provider = provider
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| self.host.default_provider());
        self.host.command(&provider).await?;
        let by_chief = parent.as_deref() == Some(CHIEF);
        let parent_agent = match parent.filter(|_| !by_chief) {
            Some(parent) => Some(self.find_agent(&parent)?),
            None => None,
        };
        let parent = parent_agent.as_ref().map(|agent| agent.id.clone());
        let model = model
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| self.host.default_model(&provider));
        let effort = effort
            .filter(|e| !e.trim().is_empty())
            .unwrap_or_else(|| self.host.default_effort(&provider));
        let group = task.group.clone().or_else(|| {
            parent_agent
                .as_ref()
                .and_then(|agent| self.inherited_group(agent))
        });
        let initial_sender = if by_chief || parent_agent.is_some() {
            AgentMessageSender::Chief
        } else {
            AgentMessageSender::Owner
        };
        let initial_msg = AgentMessage {
            id: task.id.clone(),
            sender: initial_sender,
            text: task.text.clone(),
            at: now_ms(),
            attachments: task.attachments.clone(),
            error: None,
            scheduled_run: None,
            agent_completion: None,
            reply_to: None,
        };
        let mut task = task;
        task.group = group.clone();
        let task_text = task.text.clone();
        let id = self.deploy(
            Papers {
                repo: under_home(&project.path),
                model: model.clone(),
                effort: effort.clone(),
                pending: vec![task.clone()],
                ..Papers::default()
            },
            move |runtime| {
                runtime.task_face(
                    &task_text,
                    name_override.as_deref(),
                    avatar_override.as_ref(),
                )
            },
            |name, avatar| {
                let slug_prefix = names::slug(&name, 24);
                let id_prefix = if slug_prefix.is_empty() {
                    "agent"
                } else {
                    slug_prefix.as_str()
                };
                Agent {
                    id: unique(id_prefix),
                    name,
                    folder: project.id.clone(),
                    provider,
                    model: (!model.is_empty()).then_some(model),
                    effort: (!effort.is_empty()).then_some(effort),
                    task: title(&task.text),
                    status: Status::Planning,
                    started_at: now_ms(),
                    finished_at: None,
                    progress: None,
                    output: String::new(),
                    answer: String::new(),
                    approved: false,
                    parent,
                    avatar,
                    inspector: None,
                    profile_id: None,
                    group,
                    activity: None,
                    plan: Vec::new(),
                    archived: false,
                    recovered: false,
                    messages: vec![initial_msg],
                    total_messages: 0,
                    has_more_messages: false,
                    tool_count: 0,
                    thinking_count: 0,
                    activity_rev: 0,
                    bot: None,
                }
            },
        )?;
        if by_chief {
            self.routed(&id);
        }
        Ok(())
    }

    fn deploy(
        self: &Arc<Self>,
        papers: Papers,
        pick_face: impl FnOnce(&Self) -> (String, AgentAvatar),
        make: impl FnOnce(String, AgentAvatar) -> Agent,
    ) -> Result<AgentId, Refusal> {
        let mut live = lock(&self.agents.live);
        let naming = lock(&self.agents.naming);
        let (name, avatar) = pick_face(self);
        let mut desk = self.desk(make(name, avatar), papers);
        let id = desk.agent.id.clone();
        let conversation = Conversation::open(self.host.clone(), &id).map_err(failed)?;
        self.store(&mut desk)?;
        self.publish(&desk);
        drop(naming);
        self.hire(&mut live, desk, conversation, false);
        Ok(id)
    }

    fn desk(&self, mut agent: Agent, papers: Papers) -> Desk {
        let activity = ActivityLog::open(&self.host.ctx.data_dir, &agent.id, agent.is_bot());
        if !agent.is_bot() {
            agent.tool_count = activity.data.tool_calls.len().min(u32::MAX as usize) as u32;
            agent.thinking_count = activity.data.thinking.len().min(u32::MAX as usize) as u32;
            agent.activity_rev = activity.data.revision.min(u32::MAX as u64) as u32;
        }
        Desk {
            file: papers_file(&self.host.ctx.data_dir, &agent.id),
            agent,
            papers,
            activity,
            dismissed: false,
        }
    }

    fn hire(
        self: &Arc<Self>,
        live: &mut HashMap<AgentId, Handle>,
        desk: Desk,
        conversation: Conversation,
        resumed: bool,
    ) -> Handle {
        self.hire_with(
            live,
            desk,
            conversation,
            resumed,
            Reattached::None,
            HashMap::new(),
        )
    }

    fn hire_with(
        self: &Arc<Self>,
        live: &mut HashMap<AgentId, Handle>,
        mut desk: Desk,
        conversation: Conversation,
        resumed: bool,
        reattached: Reattached,
        children: HashMap<String, Agent>,
    ) -> Handle {
        let id = desk.agent.id.clone();
        let in_flight_ids: HashSet<String> = match &reattached {
            Reattached::InFlight { progress, .. } => progress.heard_ids.iter().cloned().collect(),
            _ => HashSet::new(),
        };
        let asked = desk.papers.asked.as_ref().map(|asked| &asked.gate);
        for note in &mut desk.papers.pending {
            if in_flight_ids.contains(&note.id) {
                note.taken = true;
                continue;
            }
            let unheard = asked.is_some() && note.gate.as_ref() == asked;
            let known = conversation.thread.lines.iter().any(|l| l.id == note.id);
            note.taken = known && !unheard;
        }
        desk.papers
            .settle(|note| note.taken && !in_flight_ids.contains(&note.id));
        let handle = Handle {
            wake: Arc::default(),
            stop: Arc::new(watch::Sender::new(0)),
            steer: Arc::new(watch::Sender::new(0)),
            desk: Arc::new(Mutex::new(desk)),
        };
        live.insert(id, handle.clone());
        let worker = Worker {
            runtime: self.clone(),
            conversation,
            wake: handle.wake.clone(),
            desk: handle.desk.clone(),
            stop: handle.stop.subscribe(),
            steer: handle.steer.subscribe(),
            children,
        };
        self.host.spawn_detachable(worker.work(resumed, reattached));
        handle
    }

    fn papers(&self, agent: &Agent) -> Result<Papers, Refusal> {
        let file = papers_file(&self.host.ctx.data_dir, &agent.id);
        let papers = std::fs::read(&file).map_err(|_| Refusal::Nested)?;
        serde_json::from_slice(&papers).map_err(failed)
    }

    pub(crate) fn notify_bot_watcher(
        self: &Arc<Self>,
        bot: &str,
        text: String,
    ) -> Result<(), Refusal> {
        let handle = self.handle(bot)?;
        self.deliver_live_note(&handle, &Sender::Owner, text, Vec::new(), None, None)
    }

    fn handle(self: &Arc<Self>, wanted: &str) -> Result<Handle, Refusal> {
        self.employ(&mut lock(&self.agents.live), wanted)
    }

    fn employ(
        self: &Arc<Self>,
        live: &mut HashMap<AgentId, Handle>,
        wanted: &str,
    ) -> Result<Handle, Refusal> {
        let agent = self.find_agent(wanted)?;
        if let Some(handle) = live.get(&agent.id) {
            return Ok(handle.clone());
        }
        let papers = match self.papers(&agent) {
            Ok(p) => p,
            Err(_) if agent.is_bot() => {
                let settings = self.host.settings();
                let repo = mh_protocol::agents::find_project(&settings.projects, &agent.folder)
                    .map(|p| under_home(&p.path))
                    .unwrap_or_else(|| PathBuf::from(&agent.folder));
                Papers {
                    repo: repo.clone(),
                    worktree: Some(repo),
                    model: agent.model.clone().unwrap_or_default(),
                    effort: agent.effort.clone().unwrap_or_default(),
                    instructions: agent
                        .bot
                        .as_ref()
                        .map(|b| b.instructions.clone())
                        .unwrap_or_default(),
                    ..Papers::default()
                }
            }
            Err(err) => return Err(err),
        };
        let resumed = working(&agent);
        let conversation = Conversation::open(self.host.clone(), &agent.id).map_err(failed)?;
        Ok(self.hire(live, self.desk(agent, papers), conversation, resumed))
    }

    fn reviewed(
        &self,
        desk: &Desk,
        _sender: &Sender,
        seen: Option<&str>,
    ) -> Result<Option<String>, Refusal> {
        if desk.dismissed {
            return Err(Refusal::NoAgent);
        }
        same_gate(&desk.papers, seen)?;
        let subject = under_review(&desk.papers);
        if desk.papers.gate.is_none() && working(&desk.agent) {
            return Err(Refusal::NothingToReview);
        }
        Ok(subject)
    }

    fn chief_label(&self) -> String {
        let name = self.host.settings().chief.name;
        let trimmed = name.trim();
        if trimmed.is_empty() {
            "Chief".to_owned()
        } else {
            trimmed.to_owned()
        }
    }

    fn deliver_live_note(
        &self,
        handle: &Handle,
        sender: &Sender,
        text: String,
        attachments: Vec<Attachment>,
        group: Option<String>,
        reply_to: Option<MessageId>,
    ) -> Result<(), Refusal> {
        self.deliver_note_with_meta(
            handle,
            sender,
            text,
            attachments,
            group,
            None,
            None,
            true,
            reply_to,
        )
    }

    pub(crate) fn deliver_watcher_note(
        self: &Arc<Self>,
        watcher_id: &str,
        agent_id: &str,
        text: String,
    ) -> Result<String, Refusal> {
        if text.trim().is_empty() {
            return Err(Refusal::EmptyNote);
        }
        let handle = {
            let live = lock(&self.agents.live);
            live.get(agent_id).cloned()
        };
        let handle = match handle {
            Some(handle) => handle,
            None => {
                let exact = self
                    .known_agents()
                    .into_iter()
                    .find(|agent| agent.id == agent_id)
                    .ok_or(Refusal::NoAgent)?;
                if exact.is_bot() || exact.parent.is_some() || exact.archived || !working(&exact) {
                    return Err(Refusal::NoAgent);
                }
                self.handle(&exact.id)?
            }
        };
        let sender = Sender::Agent(format!("watcher:{watcher_id}"));
        let mut desk = lock(&handle.desk);
        if desk.dismissed
            || desk.agent.id != agent_id
            || desk.agent.is_bot()
            || desk.agent.parent.is_some()
            || desk.agent.archived
        {
            return Err(Refusal::NoAgent);
        }
        if desk.papers.gate.is_some() {
            return Err(Refusal::OpenGate);
        }
        if !working(&desk.agent) {
            return Err(Refusal::Ended);
        }
        let note = Note {
            steer: true,
            ..Note::new(&sender, text.clone())
        };
        let msg = AgentMessage {
            id: note.id.clone(),
            sender: AgentMessageSender::Chief,
            text,
            at: now_ms(),
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            agent_completion: None,
            reply_to: None,
        };
        let target_id = desk.agent.id.clone();
        let target_name = desk.agent.name.clone();
        desk.agent.messages.push(msg.clone());
        let res = self.hand_over(&handle, &mut desk, note, false);
        if res.is_ok() {
            handle.steer.send_modify(|epoch| *epoch += 1);
            self.emit_agent(Event::AgentMessageUpserted {
                agent: target_id,
                message: Box::new(msg),
            });
        } else {
            desk.agent.messages.pop();
        }
        res.map(|()| target_name)
    }

    #[allow(clippy::too_many_arguments)]
    fn deliver_note_with_meta(
        &self,
        handle: &Handle,
        sender: &Sender,
        text: String,
        attachments: Vec<Attachment>,
        group: Option<String>,
        group_batch: Option<String>,
        task_run: Option<TaskRunContext>,
        record_user_msg: bool,
        reply_to: Option<MessageId>,
    ) -> Result<(), Refusal> {
        let normalized_reply_to = reply_to
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
        let chief_name = normalized_reply_to.as_ref().map(|_| self.chief_label());
        let mut desk = lock(&handle.desk);
        if desk.dismissed {
            return Err(Refusal::NoAgent);
        }
        if desk.agent.is_bot_paused() && task_run.is_none() {
            return Err(Refusal::BotPaused);
        }
        let quoted_msg = normalized_reply_to
            .as_deref()
            .and_then(|id| desk.agent.messages.iter().find(|m| m.id == id));
        let stored_reply_to = quoted_msg.map(|m| m.id.clone());
        let model_text = match quoted_msg {
            Some(quoted) => {
                let author = match quoted.sender {
                    AgentMessageSender::Owner => "Owner",
                    AgentMessageSender::Chief => chief_name.as_deref().unwrap_or("Chief"),
                    AgentMessageSender::Agent => desk.agent.name.as_str(),
                };
                let snippet =
                    reply_snippet(&quoted.text, quoted.error.as_deref(), &quoted.attachments);
                let quote = context::reply_quote(author, &snippet);
                if text.trim().is_empty() {
                    quote
                } else {
                    format!("{quote}\n\n{text}")
                }
            }
            None => text.clone(),
        };
        let should_steer = working(&desk.agent) && desk.papers.gate.is_none();
        let note = Note {
            attachments: attachments.clone(),
            group,
            group_batch,
            task_run,
            steer: true,
            ..Note::new(sender, model_text)
        };
        let msg = record_user_msg.then(|| AgentMessage {
            id: note.id.clone(),
            sender: match sender {
                Sender::Owner => AgentMessageSender::Owner,
                Sender::Agent(_) => AgentMessageSender::Chief,
            },
            text,
            at: now_ms(),
            attachments,
            error: None,
            scheduled_run: None,
            agent_completion: None,
            reply_to: stored_reply_to,
        });
        let agent_id = desk.agent.id.clone();
        if let Some(m) = &msg {
            desk.agent.messages.push(m.clone());
        }
        let res = self.hand_over(handle, &mut desk, note, false);
        if res.is_ok() {
            if should_steer {
                handle.steer.send_modify(|epoch| *epoch += 1);
            }
            if let Some(m) = msg {
                self.emit_agent(Event::AgentMessageUpserted {
                    agent: agent_id,
                    message: Box::new(m),
                });
            }
        }
        res
    }

    fn decide(
        &self,
        handle: &Handle,
        sender: &Sender,
        seen: Option<&str>,
        approves: bool,
        note: impl FnOnce(Option<String>) -> Result<String, Refusal>,
    ) -> Result<(), Refusal> {
        let mut desk = lock(&handle.desk);
        let note = note(self.reviewed(&desk, sender, seen)?)?;
        let built = Note::new(sender, note.clone());
        let msg = AgentMessage {
            id: built.id.clone(),
            sender: match sender {
                Sender::Owner => AgentMessageSender::Owner,
                Sender::Agent(_) => AgentMessageSender::Chief,
            },
            text: note,
            at: now_ms(),
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            agent_completion: None,
            reply_to: None,
        };
        let agent_id = desk.agent.id.clone();
        desk.agent.messages.push(msg.clone());
        let res = self.hand_over(handle, &mut desk, built, approves);
        if res.is_ok() {
            self.emit_agent(Event::AgentMessageUpserted {
                agent: agent_id,
                message: Box::new(msg),
            });
        }
        res
    }

    pub fn tell(self: &Arc<Self>, agent: &str, id: &str, text: &str) -> Result<Told, Refusal> {
        if text.trim().is_empty() {
            return Err(Refusal::EmptyNote);
        }
        let handle = self.handle(agent)?;
        let mut desk = lock(&handle.desk);
        if desk.dismissed {
            return Err(Refusal::NoAgent);
        }
        let taken = |note: &Note| note.taken && note.id == id;
        if desk.papers.settled.iter().any(|old| old == id) || desk.papers.pending.iter().any(taken)
        {
            return Ok(Told::Settled);
        }
        if desk.papers.gate.is_some() {
            return Err(Refusal::OpenGate);
        }
        let note = Note {
            id: id.to_owned(),
            ..Note::new(&Sender::Owner, text.to_owned())
        };
        self.hand_over(&handle, &mut desk, note, false)?;
        Ok(Told::Waiting)
    }

    fn hand_over(
        &self,
        handle: &Handle,
        desk: &mut Desk,
        note: Note,
        approves: bool,
    ) -> Result<(), Refusal> {
        let before = (desk.agent.clone(), desk.papers.clone());
        let gate = desk.papers.gate.take().map(|gate| gate.id);
        if gate.is_none() || !approves {
            desk.agent.approved = approves;
        }
        desk.papers.add(Note { gate, ..note });
        if desk.agent.status == Status::Failed {
            desk.papers.note.clear();
        }
        desk.papers.said.clear();
        desk.agent.status = Status::Running;
        desk.agent.archived = false;
        desk.agent.recovered = false;
        desk.agent.finished_at = None;
        desk.agent.progress = None;
        if let Err(error) = self.store(desk) {
            (desk.agent, desk.papers) = before;
            return Err(error);
        }
        self.publish(desk);
        handle.wake.notify_one();
        Ok(())
    }

    fn sync_activity_counts(desk: &mut Desk) -> (AgentId, u32, u32, u32) {
        bound_activity(&mut desk.activity.data);
        desk.activity.data.revision = desk.activity.data.revision.saturating_add(1);
        let tool_count = desk.activity.data.tool_calls.len().min(u32::MAX as usize) as u32;
        let thinking_count = desk.activity.data.thinking.len().min(u32::MAX as usize) as u32;
        let activity_rev = desk.activity.data.revision.min(u32::MAX as u64) as u32;
        desk.agent.tool_count = tool_count;
        desk.agent.thinking_count = thinking_count;
        desk.agent.activity_rev = activity_rev;
        (
            desk.agent.id.clone(),
            tool_count,
            thinking_count,
            activity_rev,
        )
    }

    fn record_thinking_chunk(&self, desk: &Mutex<Desk>, raw_chunk: &str) {
        fn contains_acp_ascii(s: &str) -> bool {
            s.as_bytes()
                .windows(3)
                .any(|w| w.eq_ignore_ascii_case(b"acp"))
        }
        let mut desk = lock(desk);
        if desk.dismissed || desk.agent.is_bot() {
            return;
        }
        let now = now_ms();
        let started_new = if let Some(last) = desk
            .activity
            .data
            .thinking
            .last_mut()
            .filter(|seg| seg.active)
        {
            if !raw_chunk.is_empty() && last.text.len() < MAX_THINKING_CHARS * 4 {
                let prev_len = last.text.len();
                last.text.push_str(raw_chunk);
                let mut check_start = prev_len.saturating_sub(2);
                while check_start > 0 && !last.text.is_char_boundary(check_start) {
                    check_start -= 1;
                }
                if contains_acp_ascii(&last.text[check_start..])
                    || (last.text.len() > MAX_THINKING_CHARS
                        && last.text.chars().count() > MAX_THINKING_CHARS)
                {
                    last.text = sanitize_preserving_whitespace(&last.text, MAX_THINKING_CHARS);
                }
            }
            false
        } else {
            let after_message = desk.agent.messages.last().map(|m| m.id.clone());
            let initial = if contains_acp_ascii(raw_chunk) || raw_chunk.len() > MAX_THINKING_CHARS {
                sanitize_preserving_whitespace(raw_chunk, MAX_THINKING_CHARS)
            } else {
                raw_chunk.to_owned()
            };
            desk.activity.data.thinking.push(AgentThinkingSegment {
                id: unique("th"),
                text: initial,
                started_at: now,
                finished_at: None,
                active: true,
                after_message,
            });
            true
        };
        if !started_new
            && now.saturating_sub(desk.activity.last_emitted_ms) < THINKING_EMIT_THROTTLE_MS
        {
            return;
        }
        desk.activity.last_emitted_ms = now;
        let (id, tool_count, thinking_count, activity_rev) = Self::sync_activity_counts(&mut desk);
        desk.activity.flush();
        drop(desk);
        self.emit_agent(Event::AgentActivityUpdated {
            id,
            tool_count,
            thinking_count,
            activity_rev,
        });
    }

    fn finish_active_thinking(&self, desk: &Mutex<Desk>) {
        let mut desk = lock(desk);
        if desk.dismissed || desk.agent.is_bot() {
            return;
        }
        let now = now_ms();
        let mut changed = false;
        for seg in &mut desk.activity.data.thinking {
            if seg.active {
                seg.active = false;
                seg.finished_at.get_or_insert(now);
                changed = true;
            }
        }
        if !changed {
            return;
        }
        desk.activity.last_emitted_ms = now;
        let (id, tool_count, thinking_count, activity_rev) = Self::sync_activity_counts(&mut desk);
        desk.activity.flush();
        drop(desk);
        self.emit_agent(Event::AgentActivityUpdated {
            id,
            tool_count,
            thinking_count,
            activity_rev,
        });
    }

    fn record_tool_call(&self, desk: &Mutex<Desk>, draft: ToolCallDraft) {
        let mut desk = lock(desk);
        if desk.dismissed || desk.agent.is_bot() {
            return;
        }
        let now = now_ms();
        for seg in &mut desk.activity.data.thinking {
            if seg.active {
                seg.active = false;
                seg.finished_at.get_or_insert(now);
            }
        }
        let changed = if let Some(existing) = desk
            .activity
            .data
            .tool_calls
            .iter_mut()
            .find(|tc| tc.id == draft.id)
        {
            let before = existing.clone();
            if !draft.title.is_empty() {
                existing.title = draft.title;
            }
            if draft.target.is_some() {
                existing.target = draft.target;
            }
            if !draft.targets.is_empty() {
                for item in draft.targets {
                    if existing.targets.len() < 8 && !existing.targets.iter().any(|s| s == &item) {
                        existing.targets.push(item);
                    }
                }
            }
            if draft.detail.is_some() {
                existing.detail = draft.detail;
            }
            if draft.output.is_some() {
                existing.output = draft.output;
            }
            existing.status = draft.status;
            if draft.status != ToolCallStatus::Running {
                existing.finished_at.get_or_insert(now);
            }
            *existing != before
        } else {
            let after_message = desk.agent.messages.last().map(|m| m.id.clone());
            desk.activity.data.tool_calls.push(AgentToolCall {
                id: draft.id,
                kind: draft.kind,
                title: draft.title,
                target: draft.target,
                targets: draft.targets,
                detail: draft.detail,
                output: draft.output,
                status: draft.status,
                started_at: now,
                finished_at: (draft.status != ToolCallStatus::Running).then_some(now),
                after_message,
            });
            true
        };
        if !changed {
            return;
        }
        desk.activity.last_emitted_ms = now;
        let (id, tool_count, thinking_count, activity_rev) = Self::sync_activity_counts(&mut desk);
        desk.activity.flush();
        drop(desk);
        self.emit_agent(Event::AgentActivityUpdated {
            id,
            tool_count,
            thinking_count,
            activity_rev,
        });
    }

    fn has_active_child(&self, parent_id: &str) -> bool {
        let known = self.known_agents();
        has_active_child_in(&known, parent_id)
    }

    fn should_auto_archive_desk(&self, desk: &Desk, status: Status) -> bool {
        !desk.dismissed
            && !desk.agent.is_bot()
            && desk.agent.id != CHIEF
            && desk.papers.gate.is_none()
            && desk.papers.pending.is_empty()
            && is_auto_archivable_status(status)
            && !self.has_active_child(&desk.agent.id)
    }

    fn try_auto_archive_parent(&self, start_parent_id: &str) {
        let mut next = Some(start_parent_id.to_owned());
        let mut visited = HashSet::new();
        while let Some(parent_id) = next {
            if parent_id == CHIEF || !visited.insert(parent_id.clone()) {
                break;
            }
            let live_handle = lock(&self.agents.live).get(&parent_id).cloned();
            if let Some(handle) = live_handle {
                let mut parent_desk = lock(&handle.desk);
                if !parent_desk.agent.archived
                    && !parent_desk.agent.recovered
                    && self.should_auto_archive_desk(&parent_desk, parent_desk.agent.status)
                {
                    parent_desk.agent.archived = true;
                    parent_desk.agent.recovered = false;
                    self.show(&mut parent_desk);
                    next = parent_desk.agent.parent.clone();
                } else {
                    break;
                }
            } else {
                let known = self.known_agents();
                let Some(parent) = known.iter().find(|a| a.id == parent_id) else {
                    break;
                };
                if parent.is_bot()
                    || parent.id == CHIEF
                    || parent.archived
                    || parent.recovered
                    || !is_auto_archivable_status(parent.status)
                    || has_active_child_in(&known, &parent.id)
                {
                    break;
                }
                if let Ok(papers) = self.papers(parent)
                    && (papers.gate.is_some() || !papers.pending.is_empty())
                {
                    break;
                }
                let grand_parent = parent.parent.clone();
                self.emit_agent(Event::AgentUpserted(Box::new(Agent {
                    archived: true,
                    recovered: false,
                    ..parent.clone()
                })));
                next = grand_parent;
            }
        }
    }

    fn settle(&self, desk: &mut Desk, status: Status, note: &str) {
        if status == Status::Failed {
            desk.papers.gate = None;
            desk.papers.said = note.to_owned();
            desk.papers.note = truncate(note.trim(), NOTE_CHARS);
        } else if !note.is_empty() {
            self.hear_answer(desk, note);
        }
        if desk.papers.gate.is_some() {
            desk.agent.status = Status::Gate;
            desk.agent.archived = false;
            if !desk.agent.is_bot() {
                let now = now_ms();
                let mut activity_changed = false;
                for seg in &mut desk.activity.data.thinking {
                    if seg.active {
                        seg.active = false;
                        seg.finished_at.get_or_insert(now);
                        activity_changed = true;
                    }
                }
                for tc in &mut desk.activity.data.tool_calls {
                    if tc.status == ToolCallStatus::Running {
                        tc.status = ToolCallStatus::Done;
                        tc.finished_at.get_or_insert(now);
                        activity_changed = true;
                    }
                }
                if activity_changed {
                    Self::sync_activity_counts(desk);
                    desk.activity.flush();
                }
            }
        } else if desk.papers.pending.is_empty() {
            let now = now_ms();
            let auto_archive = self.should_auto_archive_desk(desk, status);
            desk.agent.status = status;
            desk.agent.finished_at = Some(now);
            desk.agent.archived = auto_archive;
            if auto_archive {
                desk.agent.recovered = false;
            }
            if !desk.agent.is_bot() {
                let final_tool = if status == Status::Failed {
                    ToolCallStatus::Failed
                } else {
                    ToolCallStatus::Done
                };
                let mut activity_changed = false;
                for seg in &mut desk.activity.data.thinking {
                    if seg.active {
                        seg.active = false;
                        seg.finished_at.get_or_insert(now);
                        activity_changed = true;
                    }
                }
                for tc in &mut desk.activity.data.tool_calls {
                    if tc.status == ToolCallStatus::Running {
                        tc.status = final_tool;
                        tc.finished_at.get_or_insert(now);
                        activity_changed = true;
                    }
                }
                if activity_changed {
                    Self::sync_activity_counts(desk);
                    desk.activity.flush();
                }
            }
        } else {
            desk.agent.status = Status::Running;
            desk.agent.archived = false;
        }
        self.show(desk);
    }

    fn hear_answer(&self, desk: &mut Desk, text: &str) {
        desk.papers.note = truncate(text.trim(), NOTE_CHARS);
        desk.agent.answer = whole(text.trim(), self.host.ctx.hub.lang());
    }

    fn prepare_parent_completion(
        &self,
        desk: &mut Desk,
        posted_text: &str,
        run_error: Option<&str>,
    ) -> Option<ParentCompletion> {
        let key = turn_key(&desk.papers, desk.agent.started_at);
        self.prepare_parent_completion_with_key(desk, posted_text, run_error, key)
    }

    fn prepare_parent_completion_with_key(
        &self,
        desk: &mut Desk,
        posted_text: &str,
        run_error: Option<&str>,
        key: String,
    ) -> Option<ParentCompletion> {
        if desk.dismissed || desk.agent.is_bot() {
            return None;
        }
        if !matches!(desk.agent.status, Status::Done | Status::Failed) {
            return None;
        }
        let parent_id = desk.agent.parent.clone()?;
        if parent_id == desk.agent.id {
            return None;
        }
        if desk.papers.parent_notified_turn.as_deref() == Some(key.as_str()) {
            return None;
        }
        let parent_bot = self.find_bot(&parent_id).ok()?;
        if parent_bot.is_bot_paused() {
            desk.papers.parent_notified_turn = Some(key);
            let _ = self.store(desk);
            return None;
        }
        desk.papers.parent_notified_turn = Some(key);
        let _ = self.store(desk);
        Some(build_parent_completion(
            desk,
            parent_bot.id,
            posted_text,
            run_error,
        ))
    }

    fn notify_parent_bot(self: &Arc<Self>, completion: ParentCompletion) {
        let Ok(parent_bot) = self.find_bot(&completion.parent_id) else {
            return;
        };
        if parent_bot.is_bot_paused() || parent_bot.id == completion.notice.agent_id {
            return;
        }
        let Ok(handle) = self.handle(&parent_bot.id) else {
            return;
        };
        let mut desk = lock(&handle.desk);
        if desk.dismissed || !desk.agent.is_bot() || desk.agent.is_bot_paused() {
            return;
        }
        // Queue without steering so an in-flight scheduled task or group turn on the parent bot
        // finishes intact, while an idle parent bot wakes immediately via `hand_over`.
        let sender = Sender::Agent(completion.notice.agent_id.clone());
        let note = Note {
            steer: false,
            ..Note::new(&sender, completion.prompt)
        };
        let notice_msg = AgentMessage {
            id: unique("ac"),
            sender: AgentMessageSender::Chief,
            text: String::new(),
            at: completion.notice.at,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            agent_completion: Some(completion.notice.clone()),
            reply_to: None,
        };
        let bot_id = desk.agent.id.clone();
        desk.agent.messages.push(notice_msg.clone());
        match self.hand_over(&handle, &mut desk, note, false) {
            Ok(()) => {
                self.emit_agent(Event::AgentMessageUpserted {
                    agent: bot_id,
                    message: Box::new(notice_msg),
                });
            }
            Err(err) => {
                desk.agent.messages.pop();
                tracing::warn!(
                    ?err,
                    bot = %bot_id,
                    agent = %completion.notice.agent_id,
                    "could not wake parent bot on deployed agent finish"
                );
            }
        }
    }

    fn dismiss(self: &Arc<Self>, live: &mut HashMap<AgentId, Handle>, agent: &Agent) {
        for child in self.known_agents() {
            if child.parent.as_ref() == Some(&agent.id) {
                self.dismiss(live, &child);
            }
        }
        let _ = crate::sidecar::kill_sidecar_by_key(&self.host.ctx.data_dir, &agent.id);
        let _ = std::fs::remove_file(activity_file(&self.host.ctx.data_dir, &agent.id));
        let removed = Event::AgentRemoved {
            id: agent.id.clone(),
        };
        let handle = match self.employ(live, &agent.id) {
            Ok(handle) => handle,
            Err(error) => {
                tracing::debug!(
                    ?error,
                    agent = agent.id,
                    "a dismissed agent has no worktree"
                );
                self.emit_agent(removed);
                return;
            }
        };
        live.remove(&agent.id);
        let mut desk = lock(&handle.desk);
        desk.dismissed = true;
        desk.papers.pending.clear();
        handle.stop.send_modify(|epoch| *epoch += 1);
        handle.wake.notify_one();
        self.emit_agent(removed);
    }

    async fn changed_files(
        &self,
        desk: &Mutex<Desk>,
        paths: &[String],
    ) -> Result<Option<git::ParsedDiff>, Refusal> {
        let papers = lock(desk).papers.clone();
        let worktree = papers.worktree.ok_or(Refusal::NoWorktree)?;
        let env = self.host.env().await;
        if papers.base.is_empty() || !git::is_repository(&worktree, env).await {
            return Ok(None);
        }
        let base = git::fork_point(&worktree, papers.upstream.as_deref(), &papers.base, env).await;
        git::diff(&worktree, &base, paths, env)
            .await
            .map(Some)
            .map_err(|error| {
                tracing::warn!(%error, worktree = %worktree.display(), "cannot compare the files of a gate");
                Refusal::NoDiff
            })
    }

    async fn refresh_pr(&self, desk: &Mutex<Desk>) -> Result<bool, String> {
        let papers = lock(desk).papers.clone();
        let Some(worktree) = papers.worktree else {
            return Ok(false);
        };
        let env = self.host.env().await;
        if papers.base.is_empty() || !git::is_repository(&worktree, env).await {
            return Ok(false);
        }
        let Some((pr, pending)) = git::pull_request(&worktree, env).await? else {
            return Ok(false);
        };
        let target = format!("origin/{}", pr.base);
        let base = git::fork_point(&worktree, Some(&target), &papers.base, env).await;
        let parsed = git::committed(&worktree, &base, env).await?;
        let pr = PullRequest {
            files: parsed.files,
            diff_omitted: parsed.truncated,
            ..pr
        };
        if (papers.pr.as_ref(), papers.checks_pending) != (Some(&pr), pending) {
            let same = |old: &PullRequest| (old.number, &old.files) == (pr.number, &pr.files);
            let same = papers.pr.as_ref().is_some_and(same);
            self.update(desk, |desk| {
                desk.agent.approved &= same;
                desk.papers.pr = Some(pr);
                desk.papers.checks_pending = pending;
            });
        }
        Ok(true)
    }

    fn store_shot(&self, agent: &str, side: &str, shot: ShotFile) -> Result<Shot, Refusal> {
        let refused = |refusal, error: &dyn std::fmt::Display| {
            tracing::warn!(%error, file = shot.file, "a capture was refused");
            refusal
        };
        let unread = |error| refused(Refusal::NoCapture, &error);
        let not_image = |error| refused(Refusal::BadCapture, &error);
        let bytes = std::fs::read(&shot.file).map_err(unread)?;
        let kind = imagesize::image_type(&bytes).map_err(not_image)?;
        let extension = match kind {
            imagesize::ImageType::Png => "png",
            imagesize::ImageType::Jpeg => "jpg",
            imagesize::ImageType::Webp => "webp",
            _ => return Err(refused(Refusal::BadCapture, &"another kind of image")),
        };
        let size = imagesize::blob_size(&bytes).map_err(not_image)?;
        let dir = self.host.ctx.data_dir.join("evidence").join(agent);
        let name = format!("{}.{extension}", unique(side));
        std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(dir.join(&name), &bytes))
            .map_err(failed)?;
        Ok(Shot {
            label: shot.label,
            caption: shot.caption,
            path: format!("/v1/agents/{agent}/evidence/{name}"),
            width: size.width as u32,
            height: size.height as u32,
        })
    }

    pub(crate) async fn resume_agents(self: Arc<Self>) {
        let known = self.known_agents();
        let (top_level, child_agents): (Vec<_>, Vec<_>) = known.iter().cloned().partition(|a| {
            a.parent.is_none() || papers_file(&self.host.ctx.data_dir, &a.id).is_file()
        });
        let mut reattached_parents = HashSet::new();
        let mut active_bg_parents = HashSet::new();
        let opencode_db = opencode::resolve_db_path(&self.host.options);

        for agent in top_level {
            let waits = |papers: &Papers| papers.checks_pending || !papers.pending.is_empty();
            let papers = match self.papers(&agent) {
                Ok(papers) => papers,
                Err(error) => {
                    if working(&agent) {
                        tracing::info!(?error, agent = agent.id, "an agent does not resume");
                        self.emit_agent(Event::AgentUpserted(Box::new(Agent {
                            status: Status::Failed,
                            finished_at: Some(now_ms()),
                            output: texts::INTERRUPTED.get(self.host.ctx.hub.lang()).to_owned(),
                            ..agent
                        })));
                    }
                    continue;
                }
            };
            let Ok(mut conversation) = Conversation::open(self.host.clone(), &agent.id) else {
                if working(&agent) || waits(&papers) {
                    tracing::info!(agent = agent.id, "an agent does not resume");
                    self.emit_agent(Event::AgentUpserted(Box::new(Agent {
                        status: Status::Failed,
                        finished_at: Some(now_ms()),
                        output: texts::INTERRUPTED.get(self.host.ctx.hub.lang()).to_owned(),
                        ..agent
                    })));
                }
                continue;
            };
            let opencode_bg = opencode::is_opencode_provider(&agent.provider)
                && conversation
                    .thread
                    .record
                    .session
                    .as_deref()
                    .zip(opencode_db.as_deref())
                    .is_some_and(|(session_id, db)| {
                        opencode::has_pending_background_work(
                            db,
                            session_id,
                            conversation.thread.record.opencode_last_seq,
                        )
                    });
            if opencode_bg {
                active_bg_parents.insert(agent.id.clone());
            }
            if !working(&agent) && !waits(&papers) && !opencode_bg {
                continue;
            }
            let reattached = conversation.try_reattach().await;
            let mut restored_children = HashMap::new();
            if !matches!(reattached, Reattached::None) || opencode_bg {
                reattached_parents.insert(agent.id.clone());
                for (session_key, child_id) in &papers.children {
                    if let Some(child) = known.iter().find(|a| a.id == *child_id) {
                        restored_children.insert(session_key.clone(), child.clone());
                    }
                }
            }
            let resumed = working(&agent);
            let desk = self.desk(agent, papers);
            let mut live = lock(&self.agents.live);
            self.hire_with(
                &mut live,
                desk,
                conversation,
                resumed,
                reattached,
                restored_children,
            );
        }

        for agent in child_agents {
            if agent
                .parent
                .as_deref()
                .is_some_and(|parent| reattached_parents.contains(parent))
            {
                continue;
            }
            if !working(&agent) {
                continue;
            }
            tracing::info!(agent = agent.id, "a nested agent does not resume");
            self.emit_agent(Event::AgentUpserted(Box::new(Agent {
                status: Status::Failed,
                finished_at: Some(now_ms()),
                archived: true,
                recovered: false,
                output: texts::INTERRUPTED.get(self.host.ctx.hub.lang()).to_owned(),
                ..agent
            })));
        }

        self.sweep_finished_agents(&active_bg_parents);
    }

    /// Reconcile pre-existing piled-up finished deployed agents on daemon boot
    /// using the exact same safety rules as live completion (never touches bots,
    /// Chief, open gates, pending notes, explicitly recovered agents, agents with
    /// active background work or running/gated children, or any worktrees on disk).
    fn sweep_finished_agents(&self, skip_ids: &HashSet<AgentId>) {
        let known = self.known_agents();
        let active_parents: HashSet<&str> = known
            .iter()
            .filter(|a| !a.is_bot() && is_active_child_status(a.status))
            .filter_map(|a| a.parent.as_deref())
            .collect();
        for agent in &known {
            if agent.is_bot()
                || agent.id == CHIEF
                || agent.archived
                || agent.recovered
                || !is_auto_archivable_status(agent.status)
                || skip_ids.contains(&agent.id)
                || active_parents.contains(agent.id.as_str())
            {
                continue;
            }
            if let Ok(papers) = self.papers(agent)
                && (papers.gate.is_some() || !papers.pending.is_empty())
            {
                continue;
            }
            let live_handle = lock(&self.agents.live).get(&agent.id).cloned();
            if let Some(handle) = live_handle {
                let mut desk = lock(&handle.desk);
                if !desk.dismissed
                    && !desk.agent.is_bot()
                    && desk.agent.id != CHIEF
                    && !desk.agent.archived
                    && !desk.agent.recovered
                    && desk.papers.gate.is_none()
                    && desk.papers.pending.is_empty()
                    && is_auto_archivable_status(desk.agent.status)
                {
                    desk.agent.archived = true;
                    desk.agent.recovered = false;
                    self.show(&mut desk);
                }
            } else {
                self.emit_agent(Event::AgentUpserted(Box::new(Agent {
                    archived: true,
                    recovered: false,
                    ..agent.clone()
                })));
            }
        }
    }

    pub(crate) fn sweep_orphaned_sidecars(&self) {
        let mut keep: HashSet<String> = self.known_agents().into_iter().map(|a| a.id).collect();
        keep.insert(CHIEF.to_owned());
        crate::sidecar::sweep_orphaned_sidecars(&self.host.ctx.data_dir, &keep);
    }
}

struct TurnPlan {
    asked: Option<Input>,
    heard: Vec<String>,
    reply_group: Option<String>,
    group_batch: Option<String>,
    task_run: Option<TaskRunContext>,
}

struct RunOutcome {
    turn: Turn,
    streamed_msg_id: Option<String>,
}

enum Next {
    Turn(Box<TurnPlan>),
    Rest { checks: bool },
}

struct Worker {
    runtime: Arc<Runtime>,
    conversation: Conversation,
    wake: Arc<Notify>,
    desk: Arc<Mutex<Desk>>,
    stop: watch::Receiver<u64>,
    steer: watch::Receiver<u64>,
    children: HashMap<String, Agent>,
}

impl Worker {
    async fn work(mut self, resumed: bool, reattached: Reattached) {
        let checks_every = self.runtime.host.options.checks_every;
        let detach = self.runtime.host.detach_signal();
        let gated = lock(&self.desk).papers.gate.is_some();
        let mut cut = false;
        let mut opencode_live = false;
        match reattached {
            Reattached::InFlight { prompt, progress } => {
                self.resume_turn(prompt, *progress).await;
                if detach.is_cancelled() {
                    return;
                }
            }
            Reattached::Background => {
                self.turn(None, Vec::new(), None, None, None).await;
                if detach.is_cancelled() {
                    return;
                }
            }
            Reattached::Idle => {
                if resumed {
                    self.look_for_pr().await;
                    let (completion, parent_id) = {
                        let mut desk = lock(&self.desk);
                        if working(&desk.agent) {
                            self.runtime.settle(&mut desk, Status::Done, "");
                            let completion =
                                self.runtime.prepare_parent_completion(&mut desk, "", None);
                            (completion, desk.agent.parent.clone())
                        } else {
                            (None, None)
                        }
                    };
                    if let Some(completion) = completion {
                        self.runtime.notify_parent_bot(completion);
                    }
                    if let Some(parent_id) = parent_id {
                        self.runtime.try_auto_archive_parent(&parent_id);
                    }
                }
            }
            Reattached::None => {
                cut = resumed && !gated && self.conversation.interrupted();
                if resumed && !cut {
                    self.look_for_pr().await;
                    let (completion, parent_id) = {
                        let mut desk = lock(&self.desk);
                        if working(&desk.agent) {
                            self.runtime.settle(&mut desk, Status::Done, "");
                            let completion =
                                self.runtime.prepare_parent_completion(&mut desk, "", None);
                            (completion, desk.agent.parent.clone())
                        } else {
                            (None, None)
                        }
                    };
                    if let Some(completion) = completion {
                        self.runtime.notify_parent_bot(completion);
                    }
                    if let Some(parent_id) = parent_id {
                        self.runtime.try_auto_archive_parent(&parent_id);
                    }
                }
            }
        }
        while let Some(next) = self.next(&mut cut) {
            if detach.is_cancelled() {
                self.conversation.detach().await;
                return;
            }
            match next {
                Next::Turn(plan) => {
                    opencode_live = false;
                    let TurnPlan {
                        asked,
                        heard,
                        reply_group,
                        group_batch,
                        task_run,
                    } = *plan;
                    self.turn(asked, heard, reply_group, group_batch, task_run)
                        .await;
                    if detach.is_cancelled() {
                        return;
                    }
                }
                Next::Rest { checks } => tokio::select! {
                    biased;
                    () = detach.cancelled() => {
                        self.conversation.detach().await;
                        return;
                    }
                    () = self.wake.notified() => {}
                    event = self.conversation.rest() => {
                        self.handle_rest_event(event, &mut opencode_live);
                    }
                    () = tokio::time::sleep(checks_every), if checks => self.look_for_pr().await,
                },
            }
        }
        let papers = lock(&self.desk).papers.clone();
        let runtime = self.runtime.clone();
        drop(self);
        if let Some(worktree) = papers.worktree.filter(|path| *path != papers.repo) {
            let env = runtime.host.env().await;
            if let Err(error) = git::remove_worktree(&papers.repo, &worktree, env).await {
                tracing::warn!(%error, worktree = %worktree.display(), "a dismissed worktree stays on disk");
            }
        }
    }

    fn next(&mut self, cut: &mut bool) -> Option<Next> {
        let mut desk = lock(&self.desk);
        if desk.dismissed {
            return None;
        }
        let stopped = self.stop.has_changed().unwrap_or(false);
        self.stop.borrow_and_update();
        let ended = desk.agent.status == Status::Failed;
        if stopped && (ended || self.conversation.at_work()) {
            self.conversation.halt();
            self.runtime
                .release(&mut self.children, &mut desk, Status::Failed);
        }
        let decided = desk
            .papers
            .pending
            .first()
            .is_some_and(|n| n.gate.is_some());
        if std::mem::take(cut) && working(&desk.agent) && !decided {
            if !desk.papers.pending.is_empty() {
                self.wake.notify_one();
            }
            self.steer.borrow_and_update();
            return Some(Next::Turn(Box::new(TurnPlan {
                asked: Some(Input::Continue),
                heard: Vec::new(),
                reply_group: None,
                group_batch: None,
                task_run: None,
            })));
        }
        let waiting = desk.papers.deliverable();
        if !waiting.is_empty() {
            let first_steer = waiting[0].steer && waiting[0].gate.is_none();
            let speaker = waiting[0].speaker;
            let reply_group = waiting[0].group.clone();
            let group_batch = waiting[0].group_batch.clone();
            let task_run = waiting[0].task_run.clone();
            let take_count = if first_steer && task_run.is_none() && group_batch.is_none() {
                waiting
                    .iter()
                    .take_while(|n| {
                        n.steer
                            && n.gate.is_none()
                            && n.speaker == speaker
                            && n.group == reply_group
                            && n.group_batch.is_none()
                            && n.task_run.is_none()
                    })
                    .count()
                    .max(1)
            } else {
                1
            };
            let more_steer = waiting[take_count..]
                .iter()
                .any(|n| n.steer && n.gate.is_none());
            if !more_steer {
                self.steer.borrow_and_update();
            }
            if waiting.len() > take_count {
                self.wake.notify_one();
            }
            let batch = &mut waiting[..take_count];
            let mut ids = Vec::with_capacity(batch.len());
            let mut texts = Vec::with_capacity(batch.len());
            let mut attachments = Vec::new();
            for note in batch.iter_mut() {
                note.taken = true;
                ids.push(note.id.clone());
                texts.push(note.text.clone());
                attachments.extend(note.attachments.clone());
            }
            let id = ids.last().cloned().unwrap_or_default();
            let mut prompt_text = texts.join("\n\n");
            if !attachments.is_empty() {
                let files = attachments::list(&self.runtime.host.ctx.data_dir, &attachments);
                let trimmed = prompt_text.trim_end();
                prompt_text = if trimmed.is_empty() {
                    files
                } else {
                    format!("{trimmed}\n\n{files}")
                };
            }
            return Some(Next::Turn(Box::new(TurnPlan {
                asked: Some(Input::Say {
                    id,
                    speaker,
                    text: prompt_text,
                    attachments,
                }),
                heard: ids,
                reply_group,
                group_batch,
                task_run,
            })));
        }
        if self.conversation.at_work() {
            if desk.agent.status != Status::Running {
                desk.agent.status = Status::Running;
                desk.agent.finished_at = None;
                desk.agent.archived = false;
                desk.agent.recovered = false;
                self.runtime.show(&mut desk);
            }
            self.steer.borrow_and_update();
            return Some(Next::Turn(Box::new(TurnPlan {
                asked: None,
                heard: Vec::new(),
                reply_group: None,
                group_batch: None,
                task_run: None,
            })));
        }
        Some(Next::Rest {
            checks: desk.papers.checks_pending,
        })
    }

    async fn make_worktree(&self) -> Result<(), ProviderError> {
        let (agent, repo) = {
            let desk = lock(&self.desk);
            (desk.agent.clone(), desk.papers.repo.clone())
        };
        if agent.is_bot() {
            let cwd = if repo.is_dir() {
                repo
            } else {
                self.runtime.host.ctx.data_dir.clone()
            };
            self.runtime.update(&self.desk, |desk| {
                desk.papers.worktree = Some(cwd);
                desk.papers.base.clear();
                desk.papers.upstream = None;
            });
            return Ok(());
        }
        let host = &self.runtime.host;
        let path = host
            .ctx
            .data_dir
            .join("worktrees")
            .join(names::slug(&agent.folder, 60))
            .join(&agent.id);
        let branch = names::worktree_branch(&agent.task, &agent.id);
        let env = host.env().await;
        let made = if !repo.is_dir() {
            Err(format!("project folder does not exist: {}", repo.display()))
        } else if !git::is_repository(&repo, env).await {
            tracing::info!(
                repo = %repo.display(),
                "project folder is not a Git repository; running in place"
            );
            Ok(git::Worktree {
                path: repo.clone(),
                base: String::new(),
                upstream: None,
            })
        } else if git::has_no_commits(&repo, env).await {
            git::in_place(&repo, env).await
        } else {
            git::add_worktree(&repo, &path, &branch, env).await
        };
        let made = made.map_err(|error| {
            tracing::error!(%error, agent = agent.id, "cannot make a worktree");
            ProviderError::NoWorktree
        })?;
        self.runtime.update(&self.desk, |desk| {
            desk.papers.worktree = Some(made.path);
            desk.papers.base = made.base;
            desk.papers.upstream = made.upstream;
        });
        Ok(())
    }

    async fn prepare(&self) -> Result<Need, ProviderError> {
        let missing = lock(&self.desk).papers.worktree.is_none();
        if missing {
            self.make_worktree().await?;
        }
        self.need()
    }

    fn need(&self) -> Result<Need, ProviderError> {
        let snapshot = self.runtime.host.ctx.hub.snapshot();
        let settings = &snapshot.settings;
        let desk = lock(&self.desk);
        let agent = &desk.agent;
        let project = mh_protocol::agents::find_project(&settings.projects, &agent.folder);
        let group = snapshot.agents.agent_group(agent);
        let system = if let Some(bot_cfg) = &agent.bot {
            bot_system(
                agent,
                bot_cfg,
                project,
                &snapshot.learning,
                group.map(|g| g.name.as_str()),
                group.map(|g| g.rules.as_str()),
            )
        } else {
            agent_system_with_group(
                &settings.rules,
                project,
                &snapshot.learning,
                &desk.papers.instructions,
                group.map(|g| g.name.as_str()),
                group.map(|g| g.rules.as_str()),
            )
        };
        let cwd = desk
            .papers
            .worktree
            .clone()
            .ok_or(ProviderError::NoWorktree)?;
        Ok(Need {
            provider: agent.provider.clone(),
            model: desk.papers.model.clone(),
            effort: desk.papers.effort.clone(),
            cwd,
            system,
        })
    }

    async fn turn(
        &mut self,
        asked: Option<Input>,
        heard: Vec<String>,
        reply_group: Option<String>,
        group_batch: Option<String>,
        task_run: Option<TaskRunContext>,
    ) {
        let result = match asked {
            None => self.run(None, &heard, reply_group.as_deref()).await,
            Some(input) => match self.prepare().await {
                Ok(need) => {
                    self.run(Some((need, input)), &heard, reply_group.as_deref())
                        .await
                }
                Err(error) => self.conversation.keep(input).and(Err(error)),
            },
        };
        self.finish_worker_turn(result, heard, reply_group, group_batch, task_run)
            .await;
    }

    async fn resume_turn(&mut self, prompt: Option<(u64, AcpResponse)>, progress: TurnProgress) {
        let heard = progress.heard_ids.clone();
        let reply_group = progress.reply_group.clone();
        let result = self
            .resume_run(prompt, progress, &heard, reply_group.as_deref())
            .await;
        self.finish_worker_turn(result, heard, reply_group, None, None)
            .await;
    }

    async fn finish_worker_turn(
        &mut self,
        result: Result<RunOutcome, ProviderError>,
        heard: Vec<String>,
        reply_group: Option<String>,
        group_batch: Option<String>,
        task_run: Option<TaskRunContext>,
    ) {
        if matches!(&result, Ok(out) if matches!(out.turn.end, End::Detached { .. })) {
            return;
        }
        let ended = |end| matches!(&result, Ok(out) if out.turn.end == end);
        let (done, open, steered) = (ended(End::Done), ended(End::Open), ended(End::Steered));
        let pre_stop = self.stop.has_changed().unwrap_or(true);
        let interrupted_for_steer = steered || (!pre_stop && ended(End::Cancelled));
        if !open && !interrupted_for_steer {
            if done {
                let keep = self.conversation.active_subagent_ids();
                self.runtime.release_except(
                    &mut self.children,
                    &mut lock(&self.desk),
                    Status::Done,
                    &keep,
                );
            } else {
                self.runtime
                    .release(&mut self.children, &mut lock(&self.desk), Status::Failed);
            }
        }
        if done {
            self.look_for_pr().await;
        }
        let (
            agent_id,
            agent_name,
            parent_id,
            posted_text,
            posted_msg_id,
            run_error,
            parent_completion,
        ) = {
            let mut desk = lock(&self.desk);
            desk.papers.settle(|note| heard.contains(&note.id));
            let agent_id = desk.agent.id.clone();
            let agent_name = desk.agent.name.clone();
            let parent_id = desk.agent.parent.clone();
            desk.agent.activity = None;
            self.runtime.emit_agent(Event::AgentActivity {
                id: agent_id.clone(),
                activity: None,
            });
            if self.stop.has_changed().unwrap_or(true) {
                drop(desk);
                if let Some(batch_id) = group_batch.as_deref() {
                    self.runtime
                        .complete_group_batch_turn(batch_id, &agent_id, &agent_name, "");
                }
                if let Some(ctx) = task_run.as_ref() {
                    self.runtime
                        .complete_task_run(ctx, &agent_id, false, "Stopped", None);
                }
                if let Some(parent_id) = parent_id.as_deref() {
                    self.runtime.try_auto_archive_parent(parent_id);
                }
                return;
            }
            let allow_parent_wake = group_batch.is_none() && task_run.is_none();
            match result {
                Ok(_) if open || interrupted_for_steer => {
                    if !desk.papers.pending.is_empty() {
                        desk.agent.status = Status::Running;
                        desk.agent.archived = false;
                    }
                    self.runtime.show(&mut desk);
                    drop(desk);
                    if let Some(batch_id) = group_batch.as_deref() {
                        self.runtime.complete_group_batch_turn(
                            batch_id,
                            &agent_id,
                            &agent_name,
                            "",
                        );
                    }
                    if let Some(ctx) = task_run.as_ref() {
                        self.runtime
                            .complete_task_run(ctx, &agent_id, false, "Interrupted", None);
                    }
                    return;
                }
                Ok(RunOutcome {
                    turn,
                    streamed_msg_id,
                }) => {
                    let trimmed = turn.text.trim().to_owned();
                    let suppressed = reply_group.is_some() && is_no_reply(&trimmed);
                    let mut posted_msg_id = None;
                    if !trimmed.is_empty() && !suppressed {
                        // Reuse the exact AgentMessage streamed during this turn (if any) so
                        // multi-segment turns (pre-tool text + tool + final answer) or turns
                        // interleaved with queued notices never clone `turn.text` as a second
                        // assistant message.
                        let existing_id = streamed_msg_id.as_deref().and_then(|mid| {
                            desk.agent
                                .messages
                                .iter()
                                .rev()
                                .find(|m| m.id == mid && m.sender == AgentMessageSender::Agent)
                                .map(|m| m.id.clone())
                        });
                        if let Some(id) = existing_id {
                            posted_msg_id = Some(id);
                        } else {
                            let msg = AgentMessage {
                                id: unique("am"),
                                sender: AgentMessageSender::Agent,
                                text: trimmed.clone(),
                                at: now_ms(),
                                attachments: Vec::new(),
                                error: None,
                                scheduled_run: None,
                                agent_completion: None,
                                reply_to: None,
                            };
                            posted_msg_id = Some(msg.id.clone());
                            desk.agent.messages.push(msg.clone());
                            self.runtime.emit_agent(Event::AgentMessageUpserted {
                                agent: agent_id.clone(),
                                message: Box::new(msg),
                            });
                        }
                        if let Some(group_id) = reply_group.as_ref() {
                            let gmsg = GroupMessage {
                                id: unique("gm"),
                                sender: GroupSender::Agent {
                                    id: desk.agent.id.clone(),
                                    name: desk.agent.name.clone(),
                                    folder: desk.agent.folder.clone(),
                                    avatar: desk.agent.avatar.clone(),
                                },
                                text: trimmed.clone(),
                                at: now_ms(),
                                attachments: Vec::new(),
                                error: None,
                                scheduled_run: None,
                                reply_to: None,
                            };
                            posted_msg_id = Some(gmsg.id.clone());
                            self.runtime.emit_agent(Event::GroupMessageUpserted {
                                group: group_id.clone(),
                                message: Box::new(gmsg),
                            });
                        }
                    }
                    self.runtime.settle(&mut desk, Status::Done, &turn.text);
                    let posted = if suppressed { String::new() } else { trimmed };
                    let parent_completion = allow_parent_wake
                        .then(|| {
                            self.runtime
                                .prepare_parent_completion(&mut desk, &posted, None)
                        })
                        .flatten();
                    (
                        agent_id,
                        agent_name,
                        parent_id,
                        posted,
                        posted_msg_id,
                        None,
                        parent_completion,
                    )
                }
                Err(error) => {
                    let note = error.say(self.runtime.host.ctx.hub.lang());
                    let msg = AgentMessage {
                        id: unique("am"),
                        sender: AgentMessageSender::Agent,
                        text: String::new(),
                        at: now_ms(),
                        attachments: Vec::new(),
                        error: Some(note.clone()),
                        scheduled_run: None,
                        agent_completion: None,
                        reply_to: None,
                    };
                    let mid = msg.id.clone();
                    desk.agent.messages.push(msg.clone());
                    self.runtime.emit_agent(Event::AgentMessageUpserted {
                        agent: agent_id.clone(),
                        message: Box::new(msg),
                    });
                    self.runtime.settle(&mut desk, Status::Failed, &note);
                    let parent_completion = allow_parent_wake
                        .then(|| {
                            self.runtime
                                .prepare_parent_completion(&mut desk, "", Some(&note))
                        })
                        .flatten();
                    (
                        agent_id,
                        agent_name,
                        parent_id,
                        String::new(),
                        Some(mid),
                        Some(note),
                        parent_completion,
                    )
                }
            }
        };
        if let Some(ctx) = task_run {
            self.runtime.complete_task_run(
                &ctx,
                &agent_id,
                run_error.is_none(),
                run_error.as_deref().unwrap_or(&posted_text),
                posted_msg_id,
            );
        }
        if let Some(batch_id) = group_batch {
            self.runtime
                .complete_group_batch_turn(&batch_id, &agent_id, &agent_name, &posted_text);
        }
        if let Some(completion) = parent_completion {
            self.runtime.notify_parent_bot(completion);
        }
        if let Some(parent_id) = parent_id.as_deref() {
            self.runtime.try_auto_archive_parent(parent_id);
        }
    }

    async fn run(
        &mut self,
        asked: Option<(Need, Input)>,
        heard: &[String],
        reply_group: Option<&str>,
    ) -> Result<RunOutcome, ProviderError> {
        self.run_inner(asked, None, heard, reply_group).await
    }

    async fn resume_run(
        &mut self,
        prompt: Option<(u64, AcpResponse)>,
        progress: TurnProgress,
        heard: &[String],
        reply_group: Option<&str>,
    ) -> Result<RunOutcome, ProviderError> {
        self.run_inner(None, Some((prompt, progress)), heard, reply_group)
            .await
    }

    async fn run_inner(
        &mut self,
        asked: Option<(Need, Input)>,
        resuming: Option<(Option<(u64, AcpResponse)>, TurnProgress)>,
        heard: &[String],
        reply_group: Option<&str>,
    ) -> Result<RunOutcome, ProviderError> {
        let runtime = self.runtime.clone();
        let desk = self.desk.clone();
        let children = &mut self.children;
        let provider = asked
            .as_ref()
            .map_or(self.conversation.provider(), |(need, _)| &need.provider);
        let provider = provider.to_owned();
        let stop = self.stop.clone();
        let (undecided, decision, agent_id) = {
            let locked = lock(&self.desk);
            (
                locked.papers.undecided().cloned(),
                locked.papers.decision(),
                locked.agent.id.clone(),
            )
        };
        let undecided = undecided.filter(|_| asked.is_some());
        let notice = undecided.as_ref().map(Asked::notice);
        let stream_to_agent_chat = reply_group.is_none();
        let mut last_activity: Option<ChiefActivity> = None;
        let mut active_msg_id: Option<String> = resuming
            .as_ref()
            .and_then(|(_, progress)| progress.streaming_msg_id.clone());
        let mut last_streamed_msg_id: Option<String> = resuming
            .as_ref()
            .and_then(|(_, progress)| progress.last_streamed_msg_id.clone())
            .or_else(|| active_msg_id.clone());
        let mut set_activity = |activity: ChiefActivity| {
            if last_activity.as_ref() != Some(&activity) {
                last_activity = Some(activity.clone());
                lock(&desk).agent.activity = Some(activity.clone());
                runtime.emit_agent(Event::AgentActivity {
                    id: agent_id.clone(),
                    activity: Some(activity),
                });
            }
        };
        let turn = {
            let mut on = |step: Step<'_>| match step {
                Step::Acted => {
                    if let Some(gate) = &decision {
                        runtime.update(&desk, |desk| desk.papers.forget(gate));
                    }
                }
                _ if stop.has_changed().unwrap_or(true) => {}
                Step::Thinking { text } => {
                    set_activity(ChiefActivity {
                        kind: ActivityKind::Thinking,
                        target: None,
                    });
                    runtime.record_thinking_chunk(&desk, text);
                }
                Step::Text { text, .. } if !text.is_empty() => {
                    runtime.finish_active_thinking(&desk);
                    set_activity(ChiefActivity {
                        kind: ActivityKind::Replying,
                        target: None,
                    });
                    if !stream_to_agent_chat {
                        return;
                    }
                    if let Some(mid) = &active_msg_id {
                        let mut locked = lock(&desk);
                        if let Some(m) = locked
                            .agent
                            .messages
                            .iter_mut()
                            .rev()
                            .find(|m| &m.id == mid)
                        {
                            m.text.push_str(text);
                        }
                        runtime.emit_agent(Event::AgentTextAppended {
                            agent: agent_id.clone(),
                            id: mid.clone(),
                            text: text.to_owned(),
                        });
                        last_streamed_msg_id = Some(mid.clone());
                    } else {
                        let mid = unique("am");
                        let msg = AgentMessage {
                            id: mid.clone(),
                            sender: AgentMessageSender::Agent,
                            text: text.to_owned(),
                            at: now_ms(),
                            attachments: Vec::new(),
                            error: None,
                            scheduled_run: None,
                            agent_completion: None,
                            reply_to: None,
                        };
                        lock(&desk).agent.messages.push(msg.clone());
                        runtime.emit_agent(Event::AgentMessageUpserted {
                            agent: agent_id.clone(),
                            message: Box::new(msg),
                        });
                        active_msg_id = Some(mid.clone());
                        last_streamed_msg_id = Some(mid);
                    }
                }
                Step::Tool {
                    kind,
                    activity,
                    call,
                } => {
                    if starts_work(kind) {
                        runtime.advance(&desk, Status::Running, None);
                    }
                    if let Some(activity) = activity {
                        set_activity(activity);
                    }
                    if let Some(call) = call {
                        runtime.record_tool_call(&desk, call);
                    } else {
                        runtime.finish_active_thinking(&desk);
                    }
                }
                Step::ToolFailed {
                    call: Some(call), ..
                } => {
                    runtime.record_tool_call(&desk, call);
                }
                Step::Plan {
                    steps,
                    done,
                    active,
                    total,
                } if total > 0 => {
                    let status = if active || done > 0 {
                        Status::Running
                    } else {
                        lock(&desk).agent.status
                    };
                    let percent = (done * 100 / total) as u8;
                    runtime.advance_plan(&desk, status, (done > 0).then_some(percent), steps);
                }
                Step::Subagent { id, title, state } => {
                    runtime.follow(&desk, children, id, title, state);
                }
                Step::SubagentActivity { id, activity } => {
                    runtime.follow_activity(&desk, children, id, activity);
                }
                Step::Background(true) => runtime.advance(&desk, Status::Running, None),
                Step::Said(text) if !text.is_empty() => {
                    // Close the active streaming bubble on segment completion so subsequent
                    // background-work turns start a distinct AgentMessage, while preserving
                    // `last_streamed_msg_id` so turn settlement does not clone it.
                    active_msg_id = None;
                    runtime.update(&desk, |desk| runtime.hear_answer(desk, text));
                }
                Step::Quota(status) => runtime.observe_quota(&provider, status),
                _ => {}
            };
            let mut stop = self.stop.clone();
            let mut steer = self.steer.clone();
            match resuming {
                Some((prompt, progress)) => {
                    self.conversation
                        .resume_turn(
                            prompt,
                            progress,
                            &mut stop,
                            Some(&mut steer),
                            &self.wake,
                            &mut on,
                        )
                        .await?
                }
                None => {
                    self.conversation
                        .turn(
                            asked,
                            notice.as_deref(),
                            &mut stop,
                            Some(&mut steer),
                            &self.wake,
                            &mut on,
                        )
                        .await?
                }
            }
        };
        if matches!(turn.end, End::Detached { .. }) {
            self.conversation.record_detach_meta(
                heard.to_vec(),
                reply_group.map(str::to_owned),
                active_msg_id,
                last_streamed_msg_id.clone(),
                None,
            );
            return Ok(RunOutcome {
                turn,
                streamed_msg_id: last_streamed_msg_id,
            });
        }
        if let Some(told) = undecided.filter(|_| turn.end != End::Cancelled) {
            lock(&self.desk).papers.forget(&told.gate);
        }
        if let Some(model) = self.conversation.model() {
            lock(&self.desk).agent.model = Some(model);
        }
        if let Some(effort) = self.conversation.effort() {
            lock(&self.desk).agent.effort = Some(effort);
        } else if self.conversation.effort_known()
            && let Some(efforts) = self.conversation.efforts()
        {
            let mut desk = lock(&self.desk);
            if efforts.is_empty()
                || desk
                    .agent
                    .effort
                    .as_deref()
                    .is_some_and(|cur| !efforts.iter().any(|level| level.eq_ignore_ascii_case(cur)))
            {
                desk.agent.effort = None;
            }
        }
        if self.conversation.effort_known()
            && let Some(model_key) = self.conversation.model_key()
            && let Some(efforts) = self.conversation.efforts()
        {
            let provider = self.conversation.provider().to_owned();
            self.runtime
                .observe_model_efforts(&provider, &model_key, efforts);
        }
        Ok(RunOutcome {
            turn,
            streamed_msg_id: last_streamed_msg_id,
        })
    }

    fn handle_rest_event(&mut self, event: RestEvent, opencode_live: &mut bool) {
        match event {
            RestEvent::Woke => {}
            RestEvent::Subagent { id, title, state } => {
                self.runtime
                    .follow(&self.desk, &mut self.children, &id, title.as_deref(), state);
            }
            RestEvent::SubagentActivity { id, activity } => {
                self.runtime
                    .follow_activity(&self.desk, &mut self.children, &id, activity);
            }
            RestEvent::Opencode(sync) => {
                for child in sync.children {
                    let known = self.children.contains_key(&child.id);
                    if known
                        || child.state == SubagentState::Running
                        || child.time_created >= child.observed_since_ms
                    {
                        self.runtime.follow(
                            &self.desk,
                            &mut self.children,
                            &child.id,
                            child.title.as_deref(),
                            child.state,
                        );
                        if let Some(activity) = child.activity {
                            self.runtime.follow_activity(
                                &self.desk,
                                &mut self.children,
                                &child.id,
                                activity,
                            );
                        }
                    }
                }
                for turn in sync.completed_turns {
                    let trimmed = turn.text.trim().to_owned();
                    let mut desk = lock(&self.desk);
                    if desk.dismissed || self.stop.has_changed().unwrap_or(false) {
                        return;
                    }
                    let agent_id = desk.agent.id.clone();
                    desk.agent.activity = None;
                    self.runtime.emit_agent(Event::AgentActivity {
                        id: agent_id.clone(),
                        activity: None,
                    });
                    let parent_id = desk.agent.parent.clone();
                    let parent_completion = if turn.failed {
                        let note = texts::INTERRUPTED
                            .get(self.runtime.host.ctx.hub.lang())
                            .to_owned();
                        let mid = unique("am");
                        let msg = AgentMessage {
                            id: mid.clone(),
                            sender: AgentMessageSender::Agent,
                            text: String::new(),
                            at: now_ms(),
                            attachments: Vec::new(),
                            error: Some(note.clone()),
                            scheduled_run: None,
                            agent_completion: None,
                            reply_to: None,
                        };
                        desk.agent.messages.push(msg.clone());
                        self.runtime.emit_agent(Event::AgentMessageUpserted {
                            agent: agent_id,
                            message: Box::new(msg),
                        });
                        self.runtime.settle(&mut desk, Status::Failed, &note);
                        self.runtime.prepare_parent_completion_with_key(
                            &mut desk,
                            "",
                            Some(&note),
                            format!("rest:{mid}"),
                        )
                    } else if !trimmed.is_empty() {
                        let mid = unique("am");
                        let msg = AgentMessage {
                            id: mid.clone(),
                            sender: AgentMessageSender::Agent,
                            text: trimmed.clone(),
                            at: now_ms(),
                            attachments: Vec::new(),
                            error: None,
                            scheduled_run: None,
                            agent_completion: None,
                            reply_to: None,
                        };
                        desk.agent.messages.push(msg.clone());
                        self.runtime.emit_agent(Event::AgentMessageUpserted {
                            agent: agent_id,
                            message: Box::new(msg),
                        });
                        self.runtime.settle(&mut desk, Status::Done, &trimmed);
                        self.runtime.prepare_parent_completion_with_key(
                            &mut desk,
                            &trimmed,
                            None,
                            format!("rest:{mid}"),
                        )
                    } else {
                        None
                    };
                    drop(desk);
                    if let Some(completion) = parent_completion {
                        self.runtime.notify_parent_bot(completion);
                    }
                    if let Some(parent_id) = parent_id.as_deref() {
                        self.runtime.try_auto_archive_parent(parent_id);
                    }
                    *opencode_live = false;
                }
                if sync.live_turn_active {
                    let mut desk = lock(&self.desk);
                    if !desk.dismissed {
                        let agent_id = desk.agent.id.clone();
                        if desk.agent.status != Status::Running {
                            desk.agent.status = Status::Running;
                            desk.agent.finished_at = None;
                            desk.agent.archived = false;
                            desk.agent.recovered = false;
                            self.runtime.show(&mut desk);
                        }
                        if desk.agent.activity != sync.live_activity {
                            desk.agent.activity = sync.live_activity.clone();
                            self.runtime.emit_agent(Event::AgentActivity {
                                id: agent_id,
                                activity: sync.live_activity,
                            });
                        }
                        *opencode_live = true;
                    }
                } else if std::mem::take(opencode_live) {
                    let (parent_completion, parent_id) = {
                        let mut desk = lock(&self.desk);
                        if !desk.dismissed && !self.stop.has_changed().unwrap_or(false) {
                            let agent_id = desk.agent.id.clone();
                            desk.agent.activity = None;
                            self.runtime.emit_agent(Event::AgentActivity {
                                id: agent_id,
                                activity: None,
                            });
                            if desk.agent.status == Status::Running
                                && desk.papers.pending.is_empty()
                            {
                                let finished_at = now_ms();
                                let auto_archive =
                                    self.runtime.should_auto_archive_desk(&desk, Status::Done);
                                desk.agent.status = Status::Done;
                                desk.agent.finished_at = Some(finished_at);
                                desk.agent.archived = auto_archive;
                                if auto_archive {
                                    desk.agent.recovered = false;
                                }
                                self.runtime.show(&mut desk);
                                let completion = self.runtime.prepare_parent_completion_with_key(
                                    &mut desk,
                                    "",
                                    None,
                                    format!("rest-idle:{finished_at}"),
                                );
                                (completion, desk.agent.parent.clone())
                            } else {
                                (None, None)
                            }
                        } else {
                            (None, None)
                        }
                    };
                    if let Some(completion) = parent_completion {
                        self.runtime.notify_parent_bot(completion);
                    }
                    if let Some(parent_id) = parent_id.as_deref() {
                        self.runtime.try_auto_archive_parent(parent_id);
                    }
                }
            }
        }
    }

    async fn look_for_pr(&self) {
        let detach = self.runtime.host.detach_signal();
        tokio::select! {
            biased;
            () = detach.cancelled() => {}
            res = self.runtime.refresh_pr(&self.desk) => {
                if let Err(error) = res {
                    tracing::warn!(%error, "cannot read the pull request of an agent");
                }
            }
        }
    }
}

impl Runtime {
    fn still_shown(&self, desk: &Desk, child: &Agent) -> bool {
        !desk.dismissed && self.known_agents().iter().any(|a| a.id == child.id)
    }

    fn release(&self, children: &mut HashMap<String, Agent>, desk: &mut Desk, status: Status) {
        self.release_except(children, desk, status, &HashSet::new());
    }

    fn release_except(
        &self,
        children: &mut HashMap<String, Agent>,
        desk: &mut Desk,
        status: Status,
        keep: &HashSet<String>,
    ) {
        let drop_keys: Vec<String> = children
            .iter()
            .filter(|(key, child)| {
                !keep.contains(*key)
                    && (child.status == Status::Running || status == Status::Failed)
            })
            .map(|(key, _)| key.clone())
            .collect();
        let mut papers_changed = false;
        for key in &drop_keys {
            if desk.papers.children.remove(key).is_some() {
                papers_changed = true;
            }
        }
        if status == Status::Failed && !desk.papers.children.is_empty() {
            desk.papers.children.clear();
            papers_changed = true;
        }
        if papers_changed {
            let _ = self.store(desk);
        }
        let archived = is_auto_archivable_status(status);
        let mut released_any = false;
        for key in drop_keys {
            if let Some(child) = children.remove(&key)
                && child.status == Status::Running
                && self.still_shown(desk, &child)
            {
                released_any = true;
                self.emit_agent(Event::AgentUpserted(Box::new(Agent {
                    status,
                    finished_at: Some(now_ms()),
                    activity: None,
                    archived,
                    recovered: false,
                    ..child
                })));
            }
        }
        if released_any
            && !desk.agent.archived
            && !desk.agent.recovered
            && self.should_auto_archive_desk(desk, desk.agent.status)
        {
            desk.agent.archived = true;
            desk.agent.recovered = false;
            self.show(desk);
        }
    }

    fn follow_activity(
        &self,
        desk: &Mutex<Desk>,
        children: &mut HashMap<String, Agent>,
        session: &str,
        activity: ChiefActivity,
    ) {
        let desk = lock(desk);
        if desk.dismissed {
            return;
        }
        let Some(child) = children.get_mut(session) else {
            return;
        };
        if child.status != Status::Running || child.activity.as_ref() == Some(&activity) {
            return;
        }
        child.activity = Some(activity.clone());
        let child_id = child.id.clone();
        if self.still_shown(&desk, child) {
            self.emit_agent(Event::AgentActivity {
                id: child_id,
                activity: Some(activity),
            });
        }
    }

    fn follow(
        &self,
        desk: &Mutex<Desk>,
        children: &mut HashMap<String, Agent>,
        session: &str,
        title: Option<&str>,
        state: SubagentState,
    ) {
        let mut desk = lock(desk);
        if desk.dismissed {
            return;
        }
        let initial_status = match state {
            SubagentState::Unchanged | SubagentState::Running => Status::Running,
            SubagentState::Done => Status::Done,
            SubagentState::Failed => Status::Failed,
        };
        let mut inserted = false;
        let child = children.entry(session.to_owned()).or_insert_with(|| {
            inserted = true;
            let _naming = lock(&self.agents.naming);
            let (name, avatar) = match title.map(str::trim).filter(|t| !t.is_empty()) {
                Some(task) => self.task_face(task, None, None),
                None => self.new_face(),
            };
            let group = self.inherited_group(&desk.agent);
            let slug_prefix = names::slug(&name, 24);
            let id_prefix = if slug_prefix.is_empty() {
                "subagent"
            } else {
                slug_prefix.as_str()
            };
            let child = Agent {
                id: unique(id_prefix),
                name,
                task: title.unwrap_or("Subagent").to_owned(),
                status: initial_status,
                started_at: now_ms(),
                finished_at: (initial_status != Status::Running).then(now_ms),
                progress: None,
                output: String::new(),
                answer: String::new(),
                approved: false,
                parent: Some(desk.agent.id.clone()),
                avatar,
                inspector: None,
                profile_id: None,
                group,
                activity: None,
                plan: Vec::new(),
                archived: is_auto_archivable_status(initial_status),
                recovered: false,
                messages: Vec::new(),
                total_messages: 0,
                has_more_messages: false,
                tool_count: 0,
                thinking_count: 0,
                activity_rev: 0,
                bot: None,
                ..desk.agent.clone()
            };
            self.emit_agent(Event::AgentUpserted(Box::new(child.clone())));
            child
        });
        if inserted {
            desk.papers
                .children
                .insert(session.to_owned(), child.id.clone());
            let _ = self.store(&mut desk);
            return;
        }
        let status = match state {
            SubagentState::Unchanged => child.status,
            SubagentState::Running => Status::Running,
            SubagentState::Done => Status::Done,
            SubagentState::Failed => Status::Failed,
        };
        let task = title.map_or_else(|| child.task.clone(), str::to_owned);
        if (child.status, &child.task) == (status, &task) {
            return;
        }
        child.status = status;
        child.task = task;
        child.archived = is_auto_archivable_status(status);
        if child.archived {
            child.recovered = false;
        }
        if status != Status::Running {
            child.activity = None;
        }
        child.finished_at = match status {
            Status::Running => None,
            _ => child.finished_at.or_else(|| Some(now_ms())),
        };
        if self.still_shown(&desk, child) {
            self.emit_agent(Event::AgentUpserted(Box::new(child.clone())));
        }
        let archive_parent = if is_auto_archivable_status(status)
            && !desk.agent.archived
            && !desk.agent.recovered
            && self.should_auto_archive_desk(&desk, desk.agent.status)
        {
            desk.agent.archived = true;
            desk.agent.recovered = false;
            self.show(&mut desk);
            desk.agent.parent.clone()
        } else {
            None
        };
        drop(desk);
        if let Some(parent_id) = archive_parent.as_deref() {
            self.try_auto_archive_parent(parent_id);
        }
    }

    fn find_bot(&self, wanted: &str) -> Result<Agent, Refusal> {
        let agents = self.known_agents();
        agents
            .iter()
            .find(|a| a.is_bot() && a.id == wanted)
            .or_else(|| {
                agents
                    .iter()
                    .find(|a| a.is_bot() && a.name.eq_ignore_ascii_case(wanted))
            })
            .cloned()
            .ok_or(Refusal::NoBot)
    }

    fn find_task(&self, wanted: &str) -> Result<ScheduledTask, Refusal> {
        let tasks = self.host.ctx.hub.snapshot().agents.scheduled_tasks;
        tasks
            .iter()
            .find(|t| t.id == wanted)
            .or_else(|| tasks.iter().find(|t| t.name.eq_ignore_ascii_case(wanted)))
            .cloned()
            .ok_or(Refusal::NoTask)
    }

    async fn upsert_bot(
        self: &Arc<Self>,
        input: mh_protocol::agents::BotInput,
    ) -> Result<(), Refusal> {
        let name = input.name.trim().to_owned();
        if name.is_empty() {
            return Err(Refusal::EmptyBotName);
        }
        let settings = self.host.settings();
        let folder_id = if input.folder.trim().is_empty() {
            settings
                .projects
                .first()
                .map(|p| p.id.clone())
                .unwrap_or_default()
        } else if let Ok(proj) = routing::resolve(&settings.projects, &input.folder) {
            proj.id.clone()
        } else {
            input.folder.trim().trim_start_matches('#').to_owned()
        };
        let repo = mh_protocol::agents::find_project(&settings.projects, &folder_id)
            .map(|p| under_home(&p.path))
            .unwrap_or_else(|| self.host.ctx.data_dir.clone());
        let provider = if input.provider.trim().is_empty() {
            self.host.default_provider()
        } else {
            mh_protocol::providers::canonical_id(&input.provider).to_owned()
        };
        let model = input
            .model
            .map(|m| m.trim().to_owned())
            .filter(|m| !m.is_empty())
            .or_else(|| {
                let d = self.host.default_model(&provider);
                (!d.is_empty()).then_some(d)
            });
        let effort = input
            .effort
            .map(|e| e.trim().to_owned())
            .filter(|e| !e.is_empty())
            .or_else(|| {
                let d = self.host.default_effort(&provider);
                (!d.is_empty()).then_some(d)
            });
        let shape = if input.shape.trim().is_empty() {
            "flower".to_owned()
        } else {
            input.shape.trim().to_owned()
        };
        let color = if input.color.trim().is_empty() {
            "#b494f0".to_owned()
        } else {
            input.color.trim().to_owned()
        };
        let expression = if input.expression.trim().is_empty() {
            "neutral".to_owned()
        } else {
            input.expression.trim().to_owned()
        };
        let role = input.role.trim().to_owned();
        let soul = input.soul.trim().to_owned();
        let instructions = input.instructions.trim().to_owned();

        let requested_id = input.id.as_deref().map(str::trim).filter(|s| !s.is_empty());
        if let Some(id) = requested_id {
            let collides_non_bot = self
                .host
                .ctx
                .hub
                .snapshot()
                .agents
                .agents
                .iter()
                .any(|a| a.id == id && !a.is_bot())
                || lock(&self.agents.live)
                    .get(id)
                    .is_some_and(|h| !lock(&h.desk).agent.is_bot());
            if collides_non_bot {
                return Err(Refusal::NoBot);
            }
        }
        let existing = requested_id.and_then(|id| self.find_bot(id).ok());

        if let Some(mut bot) = existing {
            let prev = bot.bot.clone().unwrap_or_default();
            let cfg = BotConfig {
                role,
                soul,
                instructions: instructions.clone(),
                rules: input
                    .rules
                    .map(|r| r.trim().to_owned())
                    .unwrap_or(prev.rules),
                expression,
                notifications: input.notifications,
                paused: input.paused.unwrap_or(prev.paused),
                pinned: input.pinned.unwrap_or(prev.pinned),
                self_learning: input.self_learning.unwrap_or(prev.self_learning),
                override_local_setup: input
                    .override_local_setup
                    .unwrap_or(prev.override_local_setup),
                memories: prev.memories,
                wiki: prev.wiki,
            };
            bot.name = name;
            bot.folder = folder_id;
            bot.provider = provider;
            bot.model = model.clone();
            bot.effort = effort.clone();
            bot.avatar = AgentAvatar {
                shape,
                color,
                expression: None,
            };
            bot.bot = Some(cfg.clone());
            if let Some(handle) = lock(&self.agents.live).get(&bot.id).cloned() {
                self.update(&handle.desk, |desk| {
                    desk.agent.name = bot.name.clone();
                    desk.agent.folder = bot.folder.clone();
                    desk.agent.provider = bot.provider.clone();
                    desk.agent.model = bot.model.clone();
                    desk.agent.effort = bot.effort.clone();
                    desk.agent.avatar = bot.avatar.clone();
                    desk.agent.bot = Some(cfg.clone());
                    desk.papers.repo = repo.clone();
                    desk.papers.worktree = Some(repo.clone());
                    desk.papers.model = model.clone().unwrap_or_default();
                    desk.papers.effort = effort.clone().unwrap_or_default();
                    desk.papers.instructions = instructions.clone();
                });
            } else {
                let mut papers = self.papers(&bot).unwrap_or_default();
                papers.repo = repo.clone();
                papers.worktree = Some(repo);
                papers.model = model.unwrap_or_default();
                papers.effort = effort.unwrap_or_default();
                papers.instructions = instructions;
                let file = papers_file(&self.host.ctx.data_dir, &bot.id);
                if let Ok(bytes) = serde_json::to_vec_pretty(&papers) {
                    let _ = write_atomic(&file, &bytes);
                }
                self.emit_agent(Event::AgentUpserted(Box::new(bot)));
            }
            return Ok(());
        }

        let id = input
            .id
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| unique(&names::slug(&name, 24)));
        let now = now_ms();
        let cfg = BotConfig {
            role: role.clone(),
            soul,
            instructions: instructions.clone(),
            rules: input.rules.map(|r| r.trim().to_owned()).unwrap_or_default(),
            expression,
            notifications: input.notifications,
            paused: input.paused.unwrap_or(false),
            pinned: input.pinned.unwrap_or(false),
            self_learning: input.self_learning.unwrap_or(true),
            override_local_setup: input
                .override_local_setup
                .unwrap_or(settings.rules.override_local_setup),
            memories: Vec::new(),
            wiki: Vec::new(),
        };
        let bot = Agent {
            id: id.clone(),
            name,
            folder: folder_id,
            provider,
            model: model.clone(),
            effort: effort.clone(),
            task: role,
            status: Status::Done,
            started_at: now,
            finished_at: Some(now),
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: AgentAvatar {
                shape,
                color,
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
            bot: Some(cfg),
        };
        let papers = Papers {
            repo: repo.clone(),
            worktree: Some(repo),
            model: model.unwrap_or_default(),
            effort: effort.unwrap_or_default(),
            instructions,
            ..Papers::default()
        };
        let file = papers_file(&self.host.ctx.data_dir, &id);
        let bytes = serde_json::to_vec_pretty(&papers).map_err(failed)?;
        write_atomic(&file, &bytes).map_err(failed)?;
        self.emit_agent(Event::AgentUpserted(Box::new(bot)));
        Ok(())
    }

    fn upsert_scheduled_task(
        &self,
        input: mh_protocol::agents::ScheduledTaskInput,
    ) -> Result<(), Refusal> {
        let name = input.name.trim().to_owned();
        if name.is_empty() {
            return Err(Refusal::EmptyTaskName);
        }
        let prompt = input.prompt.trim().to_owned();
        if prompt.is_empty() {
            return Err(Refusal::EmptyTask);
        }
        match &input.target {
            TaskTarget::Bot { bot_id } => {
                let _ = self.find_bot(bot_id)?;
            }
            TaskTarget::Group { group_id, .. } => {
                let group = self.find_group(group_id)?;
                if !group.is_bot_group {
                    return Err(Refusal::NotBotGroup);
                }
            }
        }
        let mut schedule = input.schedule;
        schedule.hour = schedule.hour.min(23);
        schedule.minute = schedule.minute.min(59);
        match schedule.preset {
            mh_protocol::agents::SchedulePreset::Monthly => {
                if schedule.days.iter().any(|&d| d == 0 || d > 31) {
                    return Err(Refusal::InvalidMonthlyDays);
                }
                schedule.days.sort_unstable();
                schedule.days.dedup();
                schedule.interval_hours = None;
                schedule.window_start_hour = None;
                schedule.window_end_hour = None;
            }
            mh_protocol::agents::SchedulePreset::Daily
            | mh_protocol::agents::SchedulePreset::Weekdays
            | mh_protocol::agents::SchedulePreset::Weekly
            | mh_protocol::agents::SchedulePreset::Custom => {
                if schedule.days.iter().any(|&d| d > 6) {
                    return Err(Refusal::InvalidWeekday);
                }
                schedule.days.sort_unstable();
                schedule.days.dedup();
            }
        }
        let now = now_ms();
        let existing = input
            .id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .and_then(|id| self.find_task(id).ok());
        let next_run_at = input
            .enabled
            .then(|| compute_next_run_at(&schedule, now))
            .flatten();
        let agent_profile = input
            .agent_profile
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let task = match existing {
            Some(mut prev) => {
                prev.name = name;
                prev.prompt = prompt;
                prev.target = input.target;
                prev.agent_profile = agent_profile;
                prev.schedule = schedule;
                prev.enabled = input.enabled;
                prev.notify = input.notify;
                prev.next_run_at = next_run_at;
                prev.updated_at = now;
                prev
            }
            None => ScheduledTask {
                id: input
                    .id
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| unique(&names::slug(&name, 24))),
                name,
                prompt,
                target: input.target,
                agent_profile,
                schedule,
                enabled: input.enabled,
                notify: input.notify,
                next_run_at,
                last_run_at: None,
                runs: Vec::new(),
                created_at: now,
                updated_at: now,
            },
        };
        self.emit_agent(Event::ScheduledTaskUpserted(Box::new(task)));
        self.agents.schedule_wake.notify_one();
        Ok(())
    }

    fn prune_item_from_section_order(&self, pinned: bool, item: &BotListItem) {
        let snapshot = self.host.ctx.hub.snapshot().agents;
        let current = if pinned {
            &snapshot.pinned_bots_order
        } else {
            &snapshot.unpinned_bots_order
        };
        if current.iter().any(|entry| entry == item) {
            let next: Vec<BotListItem> = current
                .iter()
                .filter(|entry| *entry != item)
                .cloned()
                .collect();
            self.emit_agent(Event::BotsOrderUpdated {
                pinned,
                items: next,
            });
        }
    }

    fn reconcile_group_tasks_after_member_removal(
        &self,
        group: &Group,
        removed_refs: &[String],
        now: i64,
    ) {
        let snapshot = self.host.ctx.hub.snapshot().agents;
        let group_now_empty = group.members.is_empty() && group.chief.is_none();
        let matches_removed = |assignee: &str| {
            removed_refs
                .iter()
                .any(|r| r == assignee || r.eq_ignore_ascii_case(assignee))
        };
        for mut task in snapshot.scheduled_tasks {
            let TaskTarget::Group {
                group_id,
                assignees,
            } = &mut task.target
            else {
                continue;
            };
            if group_id != &group.id {
                continue;
            }
            let had_assignee = assignees.iter().any(|a| matches_removed(a));
            if had_assignee {
                assignees.retain(|a| !matches_removed(a));
                if assignees.is_empty() {
                    task.enabled = false;
                    task.next_run_at = None;
                }
                task.updated_at = now;
                self.emit_agent(Event::ScheduledTaskUpserted(Box::new(task)));
            } else if group_now_empty && task.enabled {
                task.enabled = false;
                task.next_run_at = None;
                task.updated_at = now;
                self.emit_agent(Event::ScheduledTaskUpserted(Box::new(task)));
            }
        }
    }

    fn group_member_bots(&self, group: &Group) -> Vec<Agent> {
        let bots: Vec<Agent> = self
            .known_agents()
            .into_iter()
            .filter(|a| a.is_bot())
            .collect();
        let mut out: Vec<Agent> = group
            .members
            .iter()
            .filter_map(|mid| {
                bots.iter()
                    .find(|b| b.id == *mid || b.name.eq_ignore_ascii_case(mid))
                    .cloned()
            })
            .collect();
        if let Some(cid) = group.chief.as_deref()
            && let Some(sup) = bots
                .iter()
                .find(|b| b.id == cid || b.name.eq_ignore_ascii_case(cid))
            && !out.iter().any(|b| b.id == sup.id)
        {
            out.push(sup.clone());
        }
        out
    }

    async fn deliver_group_message(
        self: &Arc<Self>,
        sender: &Sender,
        group: Group,
        text: String,
        attachments: Vec<Attachment>,
        reply_to: Option<MessageId>,
    ) -> Result<(), Refusal> {
        if !group.is_bot_group {
            return Err(Refusal::NotBotGroup);
        }
        let quoted_msg = reply_to
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .and_then(|id| group.messages.iter().find(|m| m.id == id))
            .cloned();
        let stored_reply_to = quoted_msg.as_ref().map(|m| m.id.clone());
        let msg = GroupMessage {
            id: unique("gm"),
            sender: match sender {
                Sender::Owner => GroupSender::Owner,
                Sender::Agent(id) if id == CHIEF => GroupSender::Chief,
                Sender::Agent(id) => match self.find_agent(id) {
                    Ok(a) => GroupSender::Agent {
                        id: a.id,
                        name: a.name,
                        folder: a.folder,
                        avatar: a.avatar,
                    },
                    Err(_) => GroupSender::Chief,
                },
            },
            text: text.clone(),
            at: now_ms(),
            attachments: attachments.clone(),
            error: None,
            scheduled_run: None,
            reply_to: stored_reply_to,
        };
        self.emit_agent(Event::GroupMessageUpserted {
            group: group.id.clone(),
            message: Box::new(msg),
        });
        self.route_bot_group_message(&group, sender, text, attachments, quoted_msg.as_ref())?;
        Ok(())
    }

    fn route_bot_group_message(
        self: &Arc<Self>,
        group: &Group,
        sender: &Sender,
        text: String,
        attachments: Vec<Attachment>,
        quoted: Option<&GroupMessage>,
    ) -> Result<(), Refusal> {
        let members = self.group_member_bots(group);
        if members.is_empty() {
            return Ok(());
        }
        let sender_bot_id = match sender {
            Sender::Agent(id) if id.as_str() != CHIEF => Some(id.as_str()),
            _ => None,
        };
        let mentioned: Vec<Agent> = parse_bot_mentions(&text, &members)
            .into_iter()
            .filter(|b| sender_bot_id != Some(b.id.as_str()))
            .collect();
        let replied_bot = quoted.and_then(|msg| match &msg.sender {
            GroupSender::Agent { id, .. } => members
                .iter()
                .find(|b| b.id == *id && sender_bot_id != Some(b.id.as_str()) && !b.is_bot_paused())
                .cloned(),
            _ => None,
        });
        let supervisor = group.chief.as_deref().and_then(|cid| {
            members
                .iter()
                .find(|b| b.id == cid || b.name.eq_ignore_ascii_case(cid))
                .cloned()
        });
        let sender_is_supervisor = supervisor
            .as_ref()
            .is_some_and(|sup| sender_bot_id == Some(sup.id.as_str()));
        let targets: Vec<Agent> = if !mentioned.is_empty() {
            mentioned
        } else if let Some(target) = replied_bot {
            vec![target]
        } else if sender_is_supervisor {
            return Ok(());
        } else if let Some(sup) = &supervisor {
            vec![sup.clone()]
        } else {
            members
                .iter()
                .filter(|b| sender_bot_id != Some(b.id.as_str()))
                .cloned()
                .collect()
        };
        let active_targets: Vec<Agent> =
            targets.into_iter().filter(|b| !b.is_bot_paused()).collect();
        if active_targets.is_empty() {
            return Ok(());
        }

        let need_supervisor_followup = supervisor.as_ref().is_some_and(|sup| {
            !sup.is_bot_paused() && !active_targets.iter().any(|t| t.id == sup.id)
        });
        let batch_id = need_supervisor_followup.then(|| {
            let id = unique("gb");
            let sup_id = supervisor.as_ref().unwrap().id.clone();
            let pending: HashSet<AgentId> = active_targets.iter().map(|t| t.id.clone()).collect();
            lock(&self.agents.group_turns).insert(
                id.clone(),
                GroupTurnBatch {
                    group_id: group.id.clone(),
                    supervisor_id: sup_id,
                    original_prompt: text.clone(),
                    pending,
                    replies: Vec::new(),
                },
            );
            id
        });

        let rules_block = if group.rules.trim().is_empty() {
            "If you have nothing to add, reply with literally [NO_REPLY].".to_owned()
        } else {
            format!(
                "{}\nIf you have nothing to add, reply with literally [NO_REPLY].",
                group.rules.trim()
            )
        };
        let body = match quoted {
            Some(msg) => {
                let chief_name =
                    matches!(msg.sender, GroupSender::Chief).then(|| self.chief_label());
                let author = match &msg.sender {
                    GroupSender::Owner => "Owner",
                    GroupSender::Chief => chief_name.as_deref().unwrap_or("Chief"),
                    GroupSender::Agent { name, .. } => name.as_str(),
                };
                let snippet = reply_snippet(&msg.text, msg.error.as_deref(), &msg.attachments);
                let quote = context::reply_quote(author, &snippet);
                if text.trim().is_empty() {
                    quote
                } else {
                    format!("{quote}\n\n{text}")
                }
            }
            None => text.clone(),
        };
        let prompt_text = format!(
            "[Bot group: {}]\n[Group rules: {}]\n{}",
            group.name, rules_block, body
        );

        for bot in active_targets {
            let delivered = match self.handle(&bot.id) {
                Ok(handle) => self
                    .deliver_note_with_meta(
                        &handle,
                        sender,
                        prompt_text.clone(),
                        attachments.clone(),
                        Some(group.id.clone()),
                        batch_id.clone(),
                        None,
                        false,
                        None,
                    )
                    .is_ok(),
                Err(_) => false,
            };
            if !delivered && let Some(bid) = batch_id.as_deref() {
                self.complete_group_batch_turn(bid, &bot.id, &bot.name, "");
            }
        }
        Ok(())
    }

    fn complete_group_batch_turn(
        self: &Arc<Self>,
        batch_id: &str,
        bot_id: &str,
        bot_name: &str,
        reply: &str,
    ) {
        let ready = {
            let mut turns = lock(&self.agents.group_turns);
            let Some(batch) = turns.get_mut(batch_id) else {
                return;
            };
            batch.pending.remove(bot_id);
            if !reply.trim().is_empty() {
                batch
                    .replies
                    .push((bot_name.to_owned(), reply.trim().to_owned()));
            }
            if batch.pending.is_empty() {
                turns.remove(batch_id)
            } else {
                None
            }
        };
        let Some(batch) = ready else {
            return;
        };
        let Ok(group) = self.find_group(&batch.group_id) else {
            return;
        };
        let Ok(handle) = self.handle(&batch.supervisor_id) else {
            return;
        };
        let summary_lines: Vec<String> = batch
            .replies
            .iter()
            .map(|(name, text)| format!("- {name}: {text}"))
            .collect();
        let sup_prompt = format!(
            "[Bot group: {} · Supervisor closing]\nOriginal message: {}\nMember replies:\n{}\n\nClose or synthesize briefly. If no closing is needed, reply [NO_REPLY].",
            group.name,
            batch.original_prompt,
            if summary_lines.is_empty() {
                "(no replies)".to_owned()
            } else {
                summary_lines.join("\n")
            }
        );
        let _ = self.deliver_note_with_meta(
            &handle,
            &Sender::Owner,
            sup_prompt,
            Vec::new(),
            Some(group.id),
            None,
            None,
            false,
            None,
        );
    }

    fn scheduled_task_prompt(&self, task: &ScheduledTask, header: &str) -> String {
        format!("{header}\n{}", task.prompt)
    }

    fn execute_scheduled_task(
        self: &Arc<Self>,
        task_id: &str,
        manual: bool,
    ) -> Result<(), Refusal> {
        let mut task = self.find_task(task_id)?;
        let now = now_ms();
        let advance_schedule = |this: &Arc<Self>, task: &mut ScheduledTask| {
            if !manual && task.enabled {
                task.next_run_at = compute_next_run_at(&task.schedule, now);
                task.updated_at = now;
                this.emit_agent(Event::ScheduledTaskUpserted(Box::new(task.clone())));
            }
        };

        let run_id = unique("run");
        let notice_id = unique("rn");
        let notice = ScheduledRunNotice {
            task_id: task.id.clone(),
            task_name: task.name.clone(),
            run_id: run_id.clone(),
            at: now,
            status: RunStatus::Running,
        };

        match task.target.clone() {
            TaskTarget::Bot { bot_id } => {
                let bot = match self.find_bot(&bot_id) {
                    Ok(bot) => bot,
                    Err(err) => {
                        advance_schedule(self, &mut task);
                        return Err(err);
                    }
                };
                if bot.is_bot_paused() && !manual {
                    advance_schedule(self, &mut task);
                    return Ok(());
                }
                let handle = match self.handle(&bot.id) {
                    Ok(h) => h,
                    Err(err) => {
                        advance_schedule(self, &mut task);
                        return Err(err);
                    }
                };

                task.last_run_at = Some(now);
                if !manual && task.enabled {
                    task.next_run_at = compute_next_run_at(&task.schedule, now);
                }
                task.runs.insert(
                    0,
                    TaskRun {
                        id: run_id.clone(),
                        started_at: now,
                        finished_at: None,
                        duration_ms: None,
                        status: RunStatus::Running,
                        excerpt: String::new(),
                        message_id: None,
                    },
                );
                task.runs.truncate(50);
                task.updated_at = now;
                self.emit_agent(Event::ScheduledTaskUpserted(Box::new(task.clone())));

                let notice_msg = AgentMessage {
                    id: notice_id.clone(),
                    sender: AgentMessageSender::Chief,
                    text: String::new(),
                    at: now,
                    attachments: Vec::new(),
                    error: None,
                    scheduled_run: Some(notice),
                    agent_completion: None,
                    reply_to: None,
                };
                {
                    let mut desk = lock(&handle.desk);
                    desk.agent.messages.push(notice_msg.clone());
                }
                self.emit_agent(Event::AgentMessageUpserted {
                    agent: bot.id.clone(),
                    message: Box::new(notice_msg),
                });
                let ctx = TaskRunContext {
                    task_id: task.id.clone(),
                    run_id,
                    notice_id,
                    group_id: None,
                };
                let header = format!("[Scheduled task: {}]", task.name);
                let prompt = self.scheduled_task_prompt(&task, &header);
                if let Err(err) = self.deliver_note_with_meta(
                    &handle,
                    &Sender::Owner,
                    prompt,
                    Vec::new(),
                    None,
                    None,
                    Some(ctx.clone()),
                    false,
                    None,
                ) {
                    self.complete_task_run(&ctx, &bot.id, false, "Delivery failed", None);
                    return Err(err);
                }
            }
            TaskTarget::Group {
                group_id,
                assignees,
            } => {
                let group = match self.find_group(&group_id) {
                    Ok(g) => g,
                    Err(err) => {
                        advance_schedule(self, &mut task);
                        return Err(err);
                    }
                };
                let members = self.group_member_bots(&group);
                let targets: Vec<Agent> = if assignees.is_empty() {
                    members
                } else {
                    members
                        .into_iter()
                        .filter(|b| {
                            assignees
                                .iter()
                                .any(|a| a == &b.id || a.eq_ignore_ascii_case(&b.name))
                        })
                        .collect()
                };
                let active: Vec<Agent> = targets
                    .into_iter()
                    .filter(|b| !b.is_bot_paused() || manual)
                    .collect();
                if active.is_empty() {
                    advance_schedule(self, &mut task);
                    if manual {
                        return Err(Refusal::BotPaused);
                    }
                    return Ok(());
                }

                let pending: HashSet<AgentId> = active.iter().map(|b| b.id.clone()).collect();
                lock(&self.agents.task_runs).insert(
                    run_id.clone(),
                    TaskRunAggregate {
                        pending,
                        any_failed: false,
                        excerpts: Vec::new(),
                        first_message_id: None,
                    },
                );

                task.last_run_at = Some(now);
                if !manual && task.enabled {
                    task.next_run_at = compute_next_run_at(&task.schedule, now);
                }
                task.runs.insert(
                    0,
                    TaskRun {
                        id: run_id.clone(),
                        started_at: now,
                        finished_at: None,
                        duration_ms: None,
                        status: RunStatus::Running,
                        excerpt: String::new(),
                        message_id: None,
                    },
                );
                task.runs.truncate(50);
                task.updated_at = now;
                self.emit_agent(Event::ScheduledTaskUpserted(Box::new(task.clone())));

                let notice_msg = GroupMessage {
                    id: notice_id.clone(),
                    sender: GroupSender::Chief,
                    text: String::new(),
                    at: now,
                    attachments: Vec::new(),
                    error: None,
                    scheduled_run: Some(notice),
                    reply_to: None,
                };
                self.emit_agent(Event::GroupMessageUpserted {
                    group: group.id.clone(),
                    message: Box::new(notice_msg),
                });
                let header = format!(
                    "[Group scheduled task: {} · Group: {}]",
                    task.name, group.name
                );
                let prompt = self.scheduled_task_prompt(&task, &header);
                for bot in active {
                    let ctx = TaskRunContext {
                        task_id: task.id.clone(),
                        run_id: run_id.clone(),
                        notice_id: notice_id.clone(),
                        group_id: Some(group.id.clone()),
                    };
                    let delivered = match self.handle(&bot.id) {
                        Ok(handle) => self
                            .deliver_note_with_meta(
                                &handle,
                                &Sender::Owner,
                                prompt.clone(),
                                Vec::new(),
                                Some(group.id.clone()),
                                None,
                                Some(ctx.clone()),
                                false,
                                None,
                            )
                            .is_ok(),
                        Err(_) => false,
                    };
                    if !delivered {
                        self.complete_task_run(&ctx, &bot.id, false, "Delivery failed", None);
                    }
                }
            }
        }
        Ok(())
    }

    fn complete_task_run(
        &self,
        ctx: &TaskRunContext,
        agent_id: &str,
        ok: bool,
        excerpt_raw: &str,
        message_id: Option<String>,
    ) {
        let cleaned_input = collapse(excerpt_raw);
        let (final_ok, final_excerpt, final_msg_id) = {
            let mut runs = lock(&self.agents.task_runs);
            if let Some(agg) = runs.get_mut(&ctx.run_id) {
                agg.pending.remove(agent_id);
                if !ok {
                    agg.any_failed = true;
                }
                if !cleaned_input.is_empty() {
                    agg.excerpts.push(cleaned_input.clone());
                }
                if agg.first_message_id.is_none() && message_id.is_some() {
                    agg.first_message_id = message_id.clone();
                }
                if !agg.pending.is_empty() {
                    return;
                }
                let done = runs.remove(&ctx.run_id).unwrap();
                (
                    !done.any_failed,
                    done.excerpts.join(" · "),
                    done.first_message_id,
                )
            } else {
                (ok, cleaned_input, message_id)
            }
        };
        let now = now_ms();
        let status = if final_ok {
            RunStatus::Done
        } else {
            RunStatus::Failed
        };
        if let Ok(mut task) = self.find_task(&ctx.task_id) {
            if let Some(run) = task.runs.iter_mut().find(|r| r.id == ctx.run_id) {
                run.finished_at = Some(now);
                run.duration_ms = Some((now - run.started_at).max(0) as u64);
                run.status = status;
                if !final_excerpt.is_empty() {
                    run.excerpt = truncate(&final_excerpt, 240);
                }
                if final_msg_id.is_some() {
                    run.message_id = final_msg_id;
                }
            }
            task.updated_at = now;
            self.emit_agent(Event::ScheduledTaskUpserted(Box::new(task)));
        }
        if let Some(group_id) = &ctx.group_id {
            if let Ok(group) = self.find_group(group_id)
                && let Some(mut msg) = group.messages.into_iter().find(|m| m.id == ctx.notice_id)
            {
                if let Some(n) = msg.scheduled_run.as_mut() {
                    n.status = status;
                }
                self.emit_agent(Event::GroupMessageUpserted {
                    group: group_id.clone(),
                    message: Box::new(msg),
                });
            }
        } else if let Some(handle) = lock(&self.agents.live).get(agent_id).cloned() {
            let updated = {
                let mut desk = lock(&handle.desk);
                desk.agent
                    .messages
                    .iter_mut()
                    .find(|m| m.id == ctx.notice_id)
                    .map(|m| {
                        if let Some(n) = m.scheduled_run.as_mut() {
                            n.status = status;
                        }
                        m.clone()
                    })
            };
            if let Some(msg) = updated {
                self.emit_agent(Event::AgentMessageUpserted {
                    agent: agent_id.to_owned(),
                    message: Box::new(msg),
                });
            }
        }
    }

    pub(crate) async fn run_scheduler(self: Arc<Self>) {
        let detach = self.host.detach_signal();
        let wake = self.agents.schedule_wake.clone();
        loop {
            let now = now_ms();
            let snapshot = self.host.ctx.hub.snapshot().agents;
            let mut due_ids = Vec::new();
            let mut earliest: Option<i64> = None;
            for task in &snapshot.scheduled_tasks {
                if !task.enabled {
                    continue;
                }
                let next = task
                    .next_run_at
                    .or_else(|| compute_next_run_at(&task.schedule, now));
                if let Some(ts) = next {
                    if ts <= now {
                        due_ids.push(task.id.clone());
                    } else {
                        earliest = Some(earliest.map_or(ts, |e| e.min(ts)));
                    }
                }
            }
            for id in due_ids {
                if let Err(err) = self.execute_scheduled_task(&id, false) {
                    tracing::warn!(?err, task = id, "scheduled task did not trigger");
                }
            }
            let sleep_ms = earliest
                .map(|ts| (ts - now_ms()).clamp(250, 30_000) as u64)
                .unwrap_or(30_000);
            tokio::select! {
                biased;
                () = detach.cancelled() => return,
                () = wake.notified() => {}
                () = tokio::time::sleep(std::time::Duration::from_millis(sleep_ms)) => {}
            }
        }
    }
}

pub(crate) fn routes(data_dir: PathBuf) -> axum::Router {
    axum::Router::new()
        .route("/v1/agents/{agent}/evidence/{file}", get(evidence))
        .with_state(data_dir)
}

fn safe_name(name: &str) -> bool {
    !name.starts_with('.')
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
}

async fn evidence(
    Shared(data_dir): Shared<PathBuf>,
    UrlPath((agent, file)): UrlPath<(String, String)>,
) -> Response {
    if !safe_name(&agent) || !safe_name(&file) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let kind = match file.rsplit('.').next() {
        Some("png") => "image/png",
        Some("jpg") => "image/jpeg",
        Some("webp") => "image/webp",
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    match tokio::fs::read(data_dir.join("evidence").join(agent).join(file)).await {
        Ok(bytes) => ([(header::CONTENT_TYPE, kind)], bytes).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(status: Status, progress: Option<u8>) -> Agent {
        Agent {
            id: "nori-1".to_owned(),
            name: "Nori".to_owned(),
            folder: "shield".to_owned(),
            provider: "openai".to_owned(),
            model: None,
            effort: None,
            task: "RLS".to_owned(),
            status,
            started_at: 0,
            finished_at: None,
            progress,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: names::avatar("Nori", &HashSet::new(), 0),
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

    fn pr() -> PullRequest {
        PullRequest {
            number: 482,
            title: "Checkout".to_owned(),
            url: String::new(),
            branch: String::new(),
            base: "main".to_owned(),
            additions: 1,
            deletions: 1,
            checks_passed: 14,
            checks_total: 14,
            mergeable: Some(true),
            updated_at: 0,
            files: Vec::new(),
            diff_omitted: false,
        }
    }

    fn visual() -> VisualEvidence {
        VisualEvidence {
            title: "Checkout".to_owned(),
            summary: String::new(),
            before: None,
            after: Shot {
                label: String::new(),
                caption: String::new(),
                path: String::new(),
                width: 1,
                height: 1,
            },
            notes: Vec::new(),
            pr: None,
            files_changed: 0,
            checks_passed: 0,
            checks_total: 0,
        }
    }

    fn gate(id: &str) -> Gate {
        Gate {
            id: id.to_owned(),
            title: "Políticas RLS".to_owned(),
            summary: String::new(),
            facts: Vec::new(),
            files: Vec::new(),
            requested_at: 0,
            diff_omitted: false,
        }
    }

    #[test]
    fn a_decision_only_lands_on_the_gate_it_names() {
        let mut papers = Papers {
            pr: Some(pr()),
            ..Papers::default()
        };
        assert!(same_gate(&papers, None).is_ok());
        assert!(same_gate(&papers, Some("g-1")).is_err());
        papers.gate = Some(gate("g-2"));
        assert!(same_gate(&papers, Some("g-2")).is_ok());
        for stale in [None, Some("g-1"), Some("")] {
            assert!(same_gate(&papers, stale).is_err(), "{stale:?}");
        }
    }

    #[test]
    fn the_output_names_the_most_useful_result() {
        let mut papers = Papers {
            said: "leyendo el esquema".to_owned(),
            ..Papers::default()
        };
        let running = agent(Status::Running, Some(62));
        assert_eq!(output(&running, &papers), "62%");
        assert_eq!(
            output(&agent(Status::Planning, None), &papers),
            "leyendo el esquema"
        );
        papers.visual = Some(visual());
        assert_eq!(output(&running, &papers), "img ready");
        papers.pr = Some(pr());
        assert_eq!(output(&running, &papers), "PR #482 · img");
        papers.visual = None;
        assert_eq!(output(&running, &papers), "PR #482");
    }

    #[test]
    fn a_finished_task_without_artifacts_shows_what_it_said_last() {
        let papers = Papers {
            note: "Borré saludo.txt.\nQuedó en un commit.".to_owned(),
            ..Papers::default()
        };
        assert_eq!(
            output(&agent(Status::Done, None), &papers),
            "Borré saludo.txt."
        );
        assert_eq!(output(&agent(Status::Running, None), &papers), "");
    }

    #[test]
    fn a_finished_task_shows_plain_words_cut_after_the_marks_are_gone() {
        for (note, shown) in [
            ("- `notas.py` es un programa", "notas.py es un programa"),
            (
                "## Revisión de `server.js`\n\nTexto",
                "Revisión de server.js",
            ),
            ("---\n\n> 1. **Listo**, sin errores", "Listo, sin errores"),
            ("| Caso | Antes |\n|---|---|\n| a | b |", "Caso Antes"),
            ("```sh\nnpm test\n```", "npm test"),
            ("Ver [el PR](https://example.com/pull/7) ya", "Ver el PR ya"),
            (
                "#482 y -5 grados | snake_case",
                "#482 y -5 grados | snake_cas...",
            ),
            (
                "**Quedó en un commit muy largo** hoy",
                "Quedó en un commit muy largo...",
            ),
            ("Borré `src/*.rs` **ya**", "Borré src/*.rs ya"),
            ("***", ""),
        ] {
            let papers = Papers {
                note: note.to_owned(),
                ..Papers::default()
            };
            assert_eq!(output(&agent(Status::Done, None), &papers), shown, "{note}");
        }
    }

    #[test]
    fn a_very_long_answer_says_that_it_was_cut() {
        let fits = "ñ".repeat(ANSWER_CHARS);
        assert_eq!(whole(&fits, Lang::En), fits);
        let cut = whole(&format!("{fits}ñ"), Lang::Es);
        let notice = cut.strip_prefix(&fits).unwrap();
        assert!(notice.starts_with("...\n\n_Esta respuesta se cortó"));
    }

    #[test]
    fn the_title_is_the_first_line_of_the_brief() {
        assert_eq!(
            title("\n  Quitar saludo.txt  \n\nMeta: ..."),
            "Quitar saludo.txt"
        );
        assert_eq!(title(&"x".repeat(200)).len(), TITLE_CHARS + 3);
    }

    #[test]
    fn a_gate_comes_before_evidence_and_evidence_carries_its_pull_request() {
        let mut papers = Papers {
            visual: Some(visual()),
            pr: Some(pr()),
            ..Papers::default()
        };
        let Some(Inspector::Visual(shown)) = inspector(&papers) else {
            panic!("no evidence");
        };
        assert_eq!((shown.checks_passed, shown.checks_total), (14, 14));
        assert_eq!(shown.pr.unwrap().number, 482);
        papers.gate = Some(gate("g-1"));
        assert!(matches!(inspector(&papers), Some(Inspector::Gate(_))));
        assert_eq!(inspector(&Papers::default()), None);
    }

    #[test]
    fn evidence_names_cannot_leave_their_folder() {
        assert!(safe_name("after-19a.png"));
        for name in ["..", "../a.png", ".hidden", "a/b", "a%2fb"] {
            assert!(!safe_name(name), "{name}");
        }
    }

    #[test]
    fn format_duration_ms_formats_compact_ranges() {
        assert_eq!(format_duration_ms(0), "<1s");
        assert_eq!(format_duration_ms(999), "<1s");
        assert_eq!(format_duration_ms(1_000), "1s");
        assert_eq!(format_duration_ms(42_500), "42s");
        assert_eq!(format_duration_ms(125_000), "2m 05s");
        assert_eq!(format_duration_ms(3_900_000), "1h 05m");
    }

    #[test]
    fn build_parent_completion_includes_pr_duration_and_truncated_summary() {
        let mut ag = agent(Status::Done, None);
        ag.started_at = 1_000;
        ag.finished_at = Some(43_000);
        ag.task = "Check RLS policies".to_owned();
        let mut pr_item = pr();
        pr_item.url = "https://github.com/org/shield/pull/482".to_owned();
        let papers = Papers {
            pr: Some(pr_item),
            ..Papers::default()
        };
        let desk = Desk {
            agent: ag,
            papers,
            file: PathBuf::from("/tmp/agent.json"),
            activity: ActivityLog {
                file: PathBuf::from("/tmp/activity.json"),
                data: Default::default(),
                last_emitted_ms: 0,
            },
            dismissed: false,
        };
        let long_text = format!("Summary: {}", "x".repeat(500));
        let built = build_parent_completion(&desk, "bot-ops".into(), &long_text, None);
        assert_eq!(built.parent_id, "bot-ops");
        assert_eq!(built.notice.agent_id, "nori-1");
        assert_eq!(built.notice.agent_name, "Nori");
        assert_eq!(built.notice.folder, "shield");
        assert_eq!(built.notice.status, RunStatus::Done);
        assert_eq!(built.notice.duration_ms, Some(42_000));
        assert_eq!(built.notice.pr_number, Some(482));
        assert_eq!(
            built.notice.pr_url.as_deref(),
            Some("https://github.com/org/shield/pull/482")
        );
        assert!(built.notice.summary.chars().count() <= COMPLETION_SUMMARY_CHARS + 3);
        assert!(built.prompt.contains("[Deployed agent finished]"));
        assert!(built.prompt.contains("Agent: Nori (nori-1)"));
        assert!(built.prompt.contains("Folder: #shield"));
        assert!(built.prompt.contains("Task: Check RLS policies"));
        assert!(built.prompt.contains("Status: done"));
        assert!(built.prompt.contains("Duration: 42s"));
        assert!(
            built
                .prompt
                .contains("PR: #482 (https://github.com/org/shield/pull/482)")
        );
        assert!(built.prompt.contains("Summary:"));
    }

    #[test]
    fn deployed_agents_persist_activity_on_disk_while_bots_stay_clean() {
        struct LocalHub {
            state: Mutex<mh_protocol::WorkspaceState>,
            tx: tokio::sync::broadcast::Sender<Arc<(u64, mh_protocol::Event)>>,
        }
        impl mh_core::Hub for LocalHub {
            fn emit(&self, event: mh_protocol::Event) {
                self.state.lock().unwrap().apply(&event);
                let _ = self.tx.send(Arc::new((1, event)));
            }
            fn snapshot(&self) -> mh_protocol::WorkspaceState {
                self.state.lock().unwrap().clone()
            }
            fn subscribe(
                &self,
            ) -> tokio::sync::broadcast::Receiver<Arc<(u64, mh_protocol::Event)>> {
                self.tx.subscribe()
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let (tx, _) = tokio::sync::broadcast::channel(32);
        let hub = Arc::new(LocalHub {
            state: Mutex::default(),
            tx,
        });
        let rt = Runtime::new(mh_core::Ctx {
            data_dir: dir.path().to_path_buf(),
            hub: hub.clone(),
        });

        let deployed = agent(Status::Running, None);
        let deployed_desk = Mutex::new(rt.desk(deployed, Papers::default()));
        // Verify chunk-boundary sanitization preserves whitespace and catches split "AC"+"P" / "ac"+"px".
        rt.record_thinking_chunk(&deployed_desk, "Checking AC");
        rt.record_thinking_chunk(&deployed_desk, "P and ac");
        rt.record_thinking_chunk(&deployed_desk, "px compatibility in protocol.");
        rt.record_tool_call(
            &deployed_desk,
            ToolCallDraft {
                id: "tc-read".into(),
                kind: ActivityKind::Reading,
                title: "read_file".into(),
                target: Some("history.rs".into()),
                targets: vec!["history.rs".into()],
                detail: Some("read history.rs".into()),
                output: None,
                status: ToolCallStatus::Running,
            },
        );
        rt.record_tool_call(
            &deployed_desk,
            ToolCallDraft {
                id: "tc-read".into(),
                kind: ActivityKind::Reading,
                title: "read_file".into(),
                target: Some("history.rs".into()),
                targets: vec!["history.rs".into()],
                detail: Some("read history.rs".into()),
                output: Some("120 lines read".into()),
                status: ToolCallStatus::Done,
            },
        );

        let disk_path = activity_file(dir.path(), "nori-1");
        let saved: AgentActivityResponse =
            serde_json::from_slice(&std::fs::read(&disk_path).unwrap()).unwrap();
        assert_eq!(saved.thinking.len(), 1);
        assert!(!saved.thinking[0].active);
        assert!(!saved.thinking[0].text.to_ascii_lowercase().contains("acp"));
        assert_eq!(
            saved.thinking[0].text,
            "Checking provider and provider compatibility in protocol."
        );
        assert_eq!(saved.tool_calls.len(), 1);
        assert_eq!(saved.tool_calls[0].status, ToolCallStatus::Done);
        assert_eq!(
            saved.tool_calls[0].output.as_deref(),
            Some("120 lines read")
        );
        {
            let locked = lock(&deployed_desk);
            assert_eq!(locked.agent.tool_count, 1);
            assert_eq!(locked.agent.thinking_count, 1);
            assert!(locked.agent.activity_rev >= 2);
        }

        // Bots NEVER persist or emit tool calls or thinking traces.
        let mut bot = agent(Status::Running, None);
        bot.id = "bot-sol".into();
        bot.bot = Some(BotConfig::default());
        let bot_desk = Mutex::new(rt.desk(bot, Papers::default()));
        rt.record_thinking_chunk(&bot_desk, "secret bot thought");
        rt.record_tool_call(
            &bot_desk,
            ToolCallDraft {
                id: "tc-bot".into(),
                kind: ActivityKind::Running,
                title: "bash".into(),
                target: None,
                targets: Vec::new(),
                detail: None,
                output: None,
                status: ToolCallStatus::Running,
            },
        );
        assert!(!activity_file(dir.path(), "bot-sol").exists());
        let bot_locked = lock(&bot_desk);
        assert_eq!(bot_locked.agent.tool_count, 0);
        assert_eq!(bot_locked.agent.thinking_count, 0);
        assert_eq!(bot_locked.agent.activity_rev, 0);

        // Entering Status::Gate finishes active thinking & running tools so UIs never spin at idle.
        let gate_agent = agent(Status::Running, None);
        let gate_papers = Papers {
            gate: Some(gate("g-gate")),
            ..Papers::default()
        };
        let gate_desk = Mutex::new(rt.desk(gate_agent, gate_papers));
        rt.record_thinking_chunk(&gate_desk, "Waiting for approval");
        {
            let mut locked = lock(&gate_desk);
            rt.settle(&mut locked, Status::Done, "");
            assert_eq!(locked.agent.status, Status::Gate);
            assert!(!locked.activity.data.thinking[0].active);
            assert!(locked.activity.data.thinking[0].finished_at.is_some());
        }
    }
}
