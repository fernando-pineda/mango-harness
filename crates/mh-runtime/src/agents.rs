use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::extract::{Path as UrlPath, State as Shared};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use mh_core::{Sender, under_home};
use mh_i18n::Lang;
use mh_protocol::AgentId;
use mh_protocol::agents::{
    AGENT_SHAPES, Agent, AgentAvatar, AgentMessage, AgentMessageSender, Command, Event, Gate,
    Group, GroupMessage, GroupSender, Inspector, PullRequest, Shot, ShotFile, Status,
    VisualEvidence,
};
use mh_protocol::chat::{ActivityKind, Attachment, ChiefActivity};
use mh_protocol::settings::{AgentProfile, Project};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, watch};

use crate::acp::Response as AcpResponse;
use crate::chief::Voice;
use crate::context::{Speaker, agent_system_with_group, collapse, first_words, truncate};
use crate::conversation::{Conversation, Input, Need, Reattached, Turn};
use crate::error::{ProviderError, Refusal, failed};
use crate::session::{End, Step, SubagentState};
use crate::texts;
use crate::thread::{TurnProgress, write_atomic};
use crate::{CHIEF, Runtime, git, lock, names, now_ms, random, routing, unique};

const OUTPUT_CHARS: usize = 28;
const NOTE_CHARS: usize = 600;
const ANSWER_CHARS: usize = 20_000;
const TITLE_CHARS: usize = 80;

#[derive(Default)]
pub(crate) struct Agents {
    live: Mutex<HashMap<AgentId, Handle>>,
    naming: Mutex<()>,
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

struct Desk {
    agent: Agent,
    papers: Papers,
    file: PathBuf,
    dismissed: bool,
}

fn working(agent: &Agent) -> bool {
    matches!(agent.status, Status::Planning | Status::Running)
}

fn papers_file(data_dir: &Path, id: &str) -> PathBuf {
    data_dir.join("sessions").join(id).join("agent.json")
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

    pub(crate) fn replace_unknown_avatars(&self) {
        let known = self.known_agents();
        let mut shapes: HashSet<_> = known
            .iter()
            .flat_map(|a| [a.avatar.shape.clone(), a.name.to_lowercase()])
            .collect();
        for mut agent in known {
            if !AGENT_SHAPES.contains(&agent.avatar.shape.as_str()) {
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

    fn group_chief_agent(&self, group: &Group, chief: &str) -> Option<Agent> {
        let state = self.host.ctx.hub.snapshot().agents;
        if let Some(agent) = state.group_chief_for(group) {
            return Some(agent.clone());
        }
        let settings = self.host.settings();
        let profile = settings
            .agents
            .iter()
            .find(|profile| profile.id == chief || profile.name.eq_ignore_ascii_case(chief))?;
        state
            .agents
            .iter()
            .filter(|agent| {
                agent.group.as_deref() == Some(group.id.as_str())
                    && (agent.profile_id.as_deref() == Some(profile.id.as_str())
                        || agent.name.eq_ignore_ascii_case(&profile.name))
            })
            .max_by_key(|agent| matches!(agent.status, Status::Planning | Status::Running))
            .cloned()
    }

    fn inherited_group(&self, agent: &Agent) -> Option<mh_protocol::GroupId> {
        let state = self.host.ctx.hub.snapshot().agents;
        state.agent_group(agent).map(|group| group.id.clone())
    }

    fn resolve_profile(
        &self,
        profiles: &[AgentProfile],
        wanted: Option<&str>,
        project_id: &str,
    ) -> Option<AgentProfile> {
        if let Some(wanted) = wanted.map(str::trim).filter(|w| !w.is_empty()) {
            return profiles
                .iter()
                .find(|p| p.id.eq_ignore_ascii_case(wanted))
                .or_else(|| {
                    profiles
                        .iter()
                        .find(|p| p.name.eq_ignore_ascii_case(wanted))
                })
                .cloned();
        }
        if profiles.is_empty() {
            return None;
        }
        let busy: HashSet<String> = self
            .known_agents()
            .into_iter()
            .filter(|a| matches!(a.status, Status::Planning | Status::Running | Status::Gate))
            .filter_map(|a| a.profile_id)
            .collect();
        profiles
            .iter()
            .find(|p| !busy.contains(&p.id) && p.default_project.as_deref() == Some(project_id))
            .or_else(|| profiles.iter().find(|p| !busy.contains(&p.id)))
            .cloned()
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
                agent_profile,
                parent,
            } => {
                if matches!(&sender, Sender::Agent(id) if id != CHIEF)
                    || parent.as_deref().is_some_and(|p| p != CHIEF)
                {
                    return Err(Refusal::NoSubagentDispatch);
                }
                let task = Note::new(&sender, task);
                self.dispatch(
                    &project,
                    task,
                    provider,
                    model,
                    effort,
                    agent_profile,
                    parent,
                )
                .await
            }
            Command::SetEffort { agent, effort } => {
                let handle = self.handle(&agent)?;
                let effort = effort.trim().to_owned();
                self.update(&handle.desk, |desk| {
                    desk.papers.effort = effort.clone();
                    desk.agent.effort = (!effort.is_empty()).then_some(effort);
                });
                Ok(())
            }
            Command::SendMessage {
                agent,
                text,
                attachments,
            } => {
                if text.trim().is_empty() && attachments.is_empty() {
                    return Err(Refusal::EmptyNote);
                }
                let handle = self.handle(&agent)?;
                let group = match &sender {
                    Sender::Agent(id) if id.as_str() != CHIEF => {
                        let target = lock(&handle.desk).agent.clone();
                        let state = self.host.ctx.hub.snapshot().agents;
                        let sender_agent = self.find_agent(id)?;
                        Some(
                            state
                                .groups
                                .iter()
                                .find(|group| {
                                    state.agent_is_group_chief(&sender_agent, group)
                                        && state.agent_in_group(group, &target)
                                })
                                .map(|group| group.id.clone())
                                .ok_or(Refusal::NotGroupChief)?,
                        )
                    }
                    _ => None,
                };
                self.deliver_live_note(&handle, &sender, text, attachments, group)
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
                    return self.deliver_live_note(&handle, &sender, note, Vec::new(), None);
                }
                self.decide(&handle, &sender, gate.as_deref(), false, |_| Ok(note))
            }
            Command::RequestChangesAudio {
                agent,
                gate,
                mime,
                data_b64,
            } => {
                let voice = Voice::new(mime, data_b64)?;
                let handle = self.handle(&agent)?;
                let epoch = *handle.stop.borrow();
                let live_note = gate.is_none() && lock(&handle.desk).papers.gate.is_none();
                if !live_note {
                    self.reviewed(&lock(&handle.desk), &sender, gate.as_deref())?;
                }
                let note = self.listen(voice).await?;
                if live_note {
                    if *handle.stop.borrow() != epoch {
                        return Err(Refusal::AgentStopped);
                    }
                    return self.deliver_live_note(&handle, &sender, note, Vec::new(), None);
                }
                self.decide(&handle, &sender, gate.as_deref(), false, |_| {
                    let stopped = *handle.stop.borrow() != epoch;
                    (!stopped).then_some(note).ok_or(Refusal::AgentStopped)
                })
            }
            Command::Stop { agent } => {
                let handle = self.handle(&agent)?;
                let mut desk = lock(&handle.desk);
                handle.stop.send_modify(|epoch| *epoch += 1);
                if matches!(desk.agent.status, Status::Done | Status::Failed) {
                    return Err(Refusal::Ended);
                }
                desk.papers.settle(|_| true);
                let note = texts::STOPPED.get(self.host.ctx.hub.lang());
                self.settle(&mut desk, Status::Failed, note);
                Ok(())
            }
            Command::Resume { agent, text } => {
                let handle = self.handle(&agent)?;
                let text = text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
                if let Some(text) = text {
                    return self.deliver_live_note(&handle, &sender, text, Vec::new(), None);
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
                let files = match self.changed_files(&handle.desk, &request.paths).await? {
                    Some(files) if files.is_empty() && !request.paths.is_empty() => {
                        return Err(Refusal::NoChanges);
                    }
                    Some(files) => files,
                    None => Vec::new(),
                };
                let mut desk = lock(&handle.desk);
                if desk.agent.status == Status::Failed {
                    return Err(Refusal::AgentStopped);
                }
                let id = unique("g");
                desk.agent.status = Status::Gate;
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
            } => {
                let name = name.trim().to_owned();
                if name.is_empty() {
                    return Err(Refusal::EmptyGroupName);
                }
                let now = now_ms();
                let existing = id.as_deref().and_then(|gid| self.find_group(gid).ok());
                let chief = match chief {
                    Some(chief) => {
                        let member = members
                            .iter()
                            .any(|m| m.eq_ignore_ascii_case(chief.as_str()));
                        if !member {
                            return Err(Refusal::ChiefNotMember);
                        }
                        Some(chief)
                    }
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
                let group = match existing {
                    Some(mut g) => {
                        g.name = name;
                        g.members = members;
                        g.chief = chief;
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
                            created_at: now,
                            updated_at: now,
                            messages: Vec::new(),
                        }
                    }
                };
                self.emit_agent(Event::GroupUpserted(Box::new(group)));
                Ok(())
            }
            Command::RemoveGroup { id } => {
                let group = self.find_group(&id)?;
                self.emit_agent(Event::GroupRemoved { id: group.id });
                Ok(())
            }
            Command::SendGroupMessage {
                group,
                text,
                attachments,
            } => {
                if text.trim().is_empty() && attachments.is_empty() {
                    return Err(Refusal::EmptyMessage);
                }
                let group = self.find_group(&group)?;
                let sender_agent = match &sender {
                    Sender::Agent(id) if id.as_str() != CHIEF => self.find_agent(id).ok(),
                    _ => None,
                };
                if let Sender::Agent(id) = &sender
                    && id.as_str() != CHIEF
                    && !sender_agent.as_ref().is_some_and(|agent| {
                        agent.group.as_deref() == Some(group.id.as_str())
                            && group.matches_chief(agent)
                    })
                {
                    return Err(Refusal::NotGroupChief);
                }
                let msg = GroupMessage {
                    id: unique("gm"),
                    sender: match &sender {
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
                };
                self.emit_agent(Event::GroupMessageUpserted {
                    group: group.id.clone(),
                    message: Box::new(msg),
                });
                let sender_is_chief = sender_agent.as_ref().is_some_and(|agent| {
                    agent.group.as_deref() == Some(group.id.as_str()) && group.matches_chief(agent)
                });
                if !sender_is_chief && let Some(chief_id) = group.chief.as_deref() {
                    let prompt_text = if group.rules.trim().is_empty() {
                        format!("[Group: {}]\n{}", group.name, text)
                    } else {
                        format!(
                            "[Group: {}]\n[Group rules: {}]\n{}",
                            group.name,
                            group.rules.trim(),
                            text
                        )
                    };
                    if let Some(chief) = self.group_chief_agent(&group, chief_id)
                        && let Ok(handle) = self.handle(&chief.id)
                    {
                        let _ = self.deliver_live_note(
                            &handle,
                            &sender,
                            prompt_text,
                            attachments,
                            Some(group.id.clone()),
                        );
                    } else {
                        let settings = self.host.settings();
                        if let Some(profile) = settings
                            .agents
                            .iter()
                            .find(|p| p.id == chief_id || p.name.eq_ignore_ascii_case(chief_id))
                            && let Some(project) = group
                                .project
                                .as_deref()
                                .and_then(|pid| {
                                    mh_protocol::agents::find_project(&settings.projects, pid)
                                })
                                .or_else(|| {
                                    profile.default_project.as_deref().and_then(|pid| {
                                        settings.projects.iter().find(|p| p.id == pid)
                                    })
                                })
                                .or_else(|| settings.projects.first())
                        {
                            let note = Note {
                                attachments,
                                group: Some(group.id.clone()),
                                ..Note::new(&sender, prompt_text)
                            };
                            let _ = self
                                .dispatch(
                                    &project.id,
                                    note,
                                    None,
                                    None,
                                    None,
                                    Some(profile.id.clone()),
                                    None,
                                )
                                .await;
                        }
                    }
                }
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
        agent_profile: Option<String>,
        parent: Option<AgentId>,
    ) -> Result<(), Refusal> {
        let settings = self.host.settings();
        let project = routing::resolve(&settings.projects, folder)?;
        if task.text.trim().is_empty() {
            return Err(Refusal::EmptyTask);
        }
        let profile = self.resolve_profile(&settings.agents, agent_profile.as_deref(), &project.id);
        let provider = provider
            .filter(|id| !id.trim().is_empty())
            .or_else(|| {
                profile
                    .as_ref()
                    .map(|p| p.provider.clone())
                    .filter(|id| !id.trim().is_empty())
            })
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
            .or_else(|| {
                profile
                    .as_ref()
                    .map(|p| p.model.clone())
                    .filter(|m| !m.trim().is_empty())
            })
            .unwrap_or_else(|| self.host.default_model(&provider));
        let effort = effort
            .filter(|e| !e.trim().is_empty())
            .or_else(|| {
                profile
                    .as_ref()
                    .map(|p| p.effort.clone())
                    .filter(|e| !e.trim().is_empty())
            })
            .unwrap_or_else(|| self.host.default_effort(&provider));
        let profile_instructions = profile
            .as_ref()
            .map(|p| p.instructions.clone())
            .unwrap_or_default();
        let profile_id = profile.as_ref().map(|p| p.id.clone());
        let group = task.group.clone().or_else(|| {
            parent_agent
                .as_ref()
                .and_then(|agent| self.inherited_group(agent))
        });
        let profile_face = profile.as_ref().map(|p| {
            (
                p.name.clone(),
                AgentAvatar {
                    shape: if p.avatar.shape.is_empty() {
                        "bean".into()
                    } else {
                        p.avatar.shape.clone()
                    },
                    color: if p.avatar.color.is_empty() {
                        "durazno".into()
                    } else {
                        p.avatar.color.clone()
                    },
                },
            )
        });
        let initial_sender = if by_chief {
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
        };
        let mut task = task;
        task.group = group.clone();
        let id = self.deploy(
            Papers {
                repo: under_home(&project.path),
                model: model.clone(),
                effort: effort.clone(),
                instructions: profile_instructions,
                pending: vec![task.clone()],
                ..Papers::default()
            },
            profile_face,
            |name, avatar| Agent {
                id: unique(&names::slug(&name, 24)),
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
                profile_id,
                group,
                activity: None,
                plan: Vec::new(),
                archived: false,
                recovered: false,
                messages: vec![initial_msg],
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
        fixed_face: Option<(String, AgentAvatar)>,
        make: impl FnOnce(String, AgentAvatar) -> Agent,
    ) -> Result<AgentId, Refusal> {
        let mut live = lock(&self.agents.live);
        let naming = lock(&self.agents.naming);
        let (name, avatar) = fixed_face.unwrap_or_else(|| self.new_face());
        let mut desk = self.desk(make(name, avatar), papers);
        let id = desk.agent.id.clone();
        let conversation = Conversation::open(self.host.clone(), &id).map_err(failed)?;
        self.store(&mut desk)?;
        self.publish(&desk);
        drop(naming);
        self.hire(&mut live, desk, conversation, false);
        Ok(id)
    }

    fn desk(&self, agent: Agent, papers: Papers) -> Desk {
        Desk {
            file: papers_file(&self.host.ctx.data_dir, &agent.id),
            agent,
            papers,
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
        let papers = self.papers(&agent)?;
        let resumed = working(&agent);
        let conversation = Conversation::open(self.host.clone(), &agent.id).map_err(failed)?;
        Ok(self.hire(live, self.desk(agent, papers), conversation, resumed))
    }

    fn reviewed(
        &self,
        desk: &Desk,
        sender: &Sender,
        seen: Option<&str>,
    ) -> Result<Option<String>, Refusal> {
        if desk.dismissed {
            return Err(Refusal::NoAgent);
        }
        same_gate(&desk.papers, seen)?;
        let subject = under_review(&desk.papers);
        if subject.is_none() && working(&desk.agent) {
            return Err(Refusal::NothingToReview);
        }
        let asked = match &desk.papers.gate {
            Some(gate) => Some(gate.requested_at),
            None => desk.agent.finished_at,
        };
        if *sender != Sender::Owner && !asked.is_some_and(|at| self.owner_spoke_since(at)) {
            return Err(Refusal::OwnerSilent);
        }
        Ok(subject)
    }

    fn deliver_live_note(
        &self,
        handle: &Handle,
        sender: &Sender,
        text: String,
        attachments: Vec<Attachment>,
        group: Option<String>,
    ) -> Result<(), Refusal> {
        let mut desk = lock(&handle.desk);
        if desk.dismissed {
            return Err(Refusal::NoAgent);
        }
        let should_steer = working(&desk.agent) && desk.papers.gate.is_none();
        let note = Note {
            attachments: attachments.clone(),
            group,
            steer: true,
            ..Note::new(sender, text.clone())
        };
        let msg = AgentMessage {
            id: note.id.clone(),
            sender: match sender {
                Sender::Owner => AgentMessageSender::Owner,
                Sender::Agent(_) => AgentMessageSender::Chief,
            },
            text,
            at: now_ms(),
            attachments,
            error: None,
        };
        let agent_id = desk.agent.id.clone();
        desk.agent.messages.push(msg.clone());
        let res = self.hand_over(handle, &mut desk, note, false);
        if res.is_ok() {
            if should_steer {
                handle.steer.send_modify(|epoch| *epoch += 1);
            }
            self.emit_agent(Event::AgentMessageUpserted {
                agent: agent_id,
                message: Box::new(msg),
            });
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
        } else if desk.papers.pending.is_empty() {
            desk.agent.status = status;
            desk.agent.finished_at = Some(now_ms());
            desk.agent.archived = false;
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

    fn dismiss(self: &Arc<Self>, live: &mut HashMap<AgentId, Handle>, agent: &Agent) {
        for child in self.known_agents() {
            if child.parent.as_ref() == Some(&agent.id) {
                self.dismiss(live, &child);
            }
        }
        let _ = crate::sidecar::kill_sidecar_by_key(&self.host.ctx.data_dir, &agent.id);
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
    ) -> Result<Option<Vec<mh_protocol::agents::FileDiff>>, Refusal> {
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
        let files = git::committed(&worktree, &base, env).await?;
        let pr = PullRequest { files, ..pr };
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
        let (top_level, child_agents): (Vec<_>, Vec<_>) =
            known.iter().cloned().partition(|a| a.parent.is_none());
        let mut reattached_parents = HashSet::new();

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
            if !working(&agent) && !waits(&papers) {
                continue;
            }
            let Ok(mut conversation) = Conversation::open(self.host.clone(), &agent.id) else {
                tracing::info!(agent = agent.id, "an agent does not resume");
                self.emit_agent(Event::AgentUpserted(Box::new(Agent {
                    status: Status::Failed,
                    finished_at: Some(now_ms()),
                    output: texts::INTERRUPTED.get(self.host.ctx.hub.lang()).to_owned(),
                    ..agent
                })));
                continue;
            };
            let reattached = conversation.try_reattach().await;
            let mut restored_children = HashMap::new();
            if !matches!(reattached, Reattached::None) {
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
                output: texts::INTERRUPTED.get(self.host.ctx.hub.lang()).to_owned(),
                ..agent
            })));
        }
    }

    pub(crate) fn sweep_orphaned_sidecars(&self) {
        let mut keep: HashSet<String> = self.known_agents().into_iter().map(|a| a.id).collect();
        keep.insert(CHIEF.to_owned());
        crate::sidecar::sweep_orphaned_sidecars(&self.host.ctx.data_dir, &keep);
    }
}

enum Next {
    Turn {
        asked: Option<Input>,
        heard: Vec<String>,
        reply_group: Option<String>,
    },
    Rest {
        checks: bool,
    },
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
        match reattached {
            Reattached::InFlight { prompt, progress } => {
                self.resume_turn(prompt, *progress).await;
                if detach.is_cancelled() {
                    return;
                }
            }
            Reattached::Background => {
                self.turn(None, Vec::new(), None).await;
                if detach.is_cancelled() {
                    return;
                }
            }
            Reattached::Idle => {
                if resumed {
                    self.look_for_pr().await;
                    let mut desk = lock(&self.desk);
                    if working(&desk.agent) {
                        self.runtime.settle(&mut desk, Status::Done, "");
                    }
                }
            }
            Reattached::None => {
                cut = resumed && !gated && self.conversation.interrupted();
                if resumed && !cut {
                    self.look_for_pr().await;
                    let mut desk = lock(&self.desk);
                    if working(&desk.agent) {
                        self.runtime.settle(&mut desk, Status::Done, "");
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
                Next::Turn {
                    asked,
                    heard,
                    reply_group,
                } => {
                    self.turn(asked, heard, reply_group).await;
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
                    () = self.conversation.rest() => {}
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
            return Some(Next::Turn {
                asked: Some(Input::Continue),
                heard: Vec::new(),
                reply_group: None,
            });
        }
        let waiting = desk.papers.deliverable();
        if !waiting.is_empty() {
            let first_steer = waiting[0].steer && waiting[0].gate.is_none();
            let speaker = waiting[0].speaker;
            let reply_group = waiting[0].group.clone();
            let take_count = if first_steer {
                waiting
                    .iter()
                    .take_while(|n| {
                        n.steer
                            && n.gate.is_none()
                            && n.speaker == speaker
                            && n.group == reply_group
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
            return Some(Next::Turn {
                asked: Some(Input::Say {
                    id,
                    speaker,
                    text: texts.join("\n\n"),
                    attachments,
                }),
                heard: ids,
                reply_group,
            });
        }
        if self.conversation.at_work() {
            if desk.agent.status == Status::Done {
                desk.agent.status = Status::Running;
                desk.agent.finished_at = None;
                self.runtime.show(&mut desk);
            }
            self.steer.borrow_and_update();
            return Some(Next::Turn {
                asked: None,
                heard: Vec::new(),
                reply_group: None,
            });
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
        let host = &self.runtime.host;
        let path = host
            .ctx
            .data_dir
            .join("worktrees")
            .join(names::slug(&agent.folder, 60))
            .join(&agent.id);
        let suffix = agent.id.rsplit('-').next().unwrap_or(&agent.id);
        let branch = format!("mh/{}-{suffix}", names::slug(&agent.task, 40));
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
        let project = settings
            .projects
            .iter()
            .find(|project: &&Project| project.id == agent.folder);
        let group = snapshot.agents.agent_group(agent);
        let system = agent_system_with_group(
            project,
            &desk.papers.instructions,
            group.map(|g| g.name.as_str()),
            group.map(|g| g.rules.as_str()),
        );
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
        self.finish_worker_turn(result, heard, reply_group).await;
    }

    async fn resume_turn(&mut self, prompt: Option<(u64, AcpResponse)>, progress: TurnProgress) {
        let heard = progress.heard_ids.clone();
        let reply_group = progress.reply_group.clone();
        let result = self
            .resume_run(prompt, progress, &heard, reply_group.as_deref())
            .await;
        self.finish_worker_turn(result, heard, reply_group).await;
    }

    async fn finish_worker_turn(
        &mut self,
        result: Result<Turn, ProviderError>,
        heard: Vec<String>,
        reply_group: Option<String>,
    ) {
        if matches!(&result, Ok(turn) if matches!(turn.end, End::Detached { .. })) {
            return;
        }
        let ended = |end| matches!(&result, Ok(turn) if turn.end == end);
        let (done, open, steered) = (ended(End::Done), ended(End::Open), ended(End::Steered));
        let pre_stop = self.stop.has_changed().unwrap_or(true);
        let interrupted_for_steer = steered || (!pre_stop && ended(End::Cancelled));
        if !open && !interrupted_for_steer {
            let status = if done { Status::Done } else { Status::Failed };
            self.runtime
                .release(&mut self.children, &mut lock(&self.desk), status);
        }
        if done {
            self.look_for_pr().await;
        }
        let mut desk = lock(&self.desk);
        desk.papers.settle(|note| heard.contains(&note.id));
        let agent_id = desk.agent.id.clone();
        desk.agent.activity = None;
        self.runtime.emit_agent(Event::AgentActivity {
            id: agent_id.clone(),
            activity: None,
        });
        if self.stop.has_changed().unwrap_or(true) {
            return;
        }
        match result {
            Ok(_) if open || interrupted_for_steer => {
                if !desk.papers.pending.is_empty() {
                    desk.agent.status = Status::Running;
                    desk.agent.archived = false;
                }
                self.runtime.show(&mut desk);
            }
            Ok(turn) => {
                let trimmed = turn.text.trim().to_owned();
                if !trimmed.is_empty() {
                    let already_logged = desk.agent.messages.last().is_some_and(|m| {
                        m.sender == AgentMessageSender::Agent && m.text.trim() == trimmed
                    });
                    if !already_logged {
                        let msg = AgentMessage {
                            id: unique("am"),
                            sender: AgentMessageSender::Agent,
                            text: trimmed.clone(),
                            at: now_ms(),
                            attachments: Vec::new(),
                            error: None,
                        };
                        desk.agent.messages.push(msg.clone());
                        self.runtime.emit_agent(Event::AgentMessageUpserted {
                            agent: agent_id.clone(),
                            message: Box::new(msg),
                        });
                    }
                    if let Some(group_id) = reply_group {
                        let gmsg = GroupMessage {
                            id: unique("gm"),
                            sender: GroupSender::Agent {
                                id: desk.agent.id.clone(),
                                name: desk.agent.name.clone(),
                                folder: desk.agent.folder.clone(),
                                avatar: desk.agent.avatar.clone(),
                            },
                            text: trimmed,
                            at: now_ms(),
                            attachments: Vec::new(),
                            error: None,
                        };
                        self.runtime.emit_agent(Event::GroupMessageUpserted {
                            group: group_id,
                            message: Box::new(gmsg),
                        });
                    }
                }
                self.runtime.settle(&mut desk, Status::Done, &turn.text);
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
                };
                desk.agent.messages.push(msg.clone());
                self.runtime.emit_agent(Event::AgentMessageUpserted {
                    agent: agent_id,
                    message: Box::new(msg),
                });
                self.runtime.settle(&mut desk, Status::Failed, &note);
            }
        }
    }

    async fn run(
        &mut self,
        asked: Option<(Need, Input)>,
        heard: &[String],
        reply_group: Option<&str>,
    ) -> Result<Turn, ProviderError> {
        self.run_inner(asked, None, heard, reply_group).await
    }

    async fn resume_run(
        &mut self,
        prompt: Option<(u64, AcpResponse)>,
        progress: TurnProgress,
        heard: &[String],
        reply_group: Option<&str>,
    ) -> Result<Turn, ProviderError> {
        self.run_inner(None, Some((prompt, progress)), heard, reply_group)
            .await
    }

    async fn run_inner(
        &mut self,
        asked: Option<(Need, Input)>,
        resuming: Option<(Option<(u64, AcpResponse)>, TurnProgress)>,
        heard: &[String],
        reply_group: Option<&str>,
    ) -> Result<Turn, ProviderError> {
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
        let mut last_activity: Option<ChiefActivity> = None;
        let mut streaming_msg_id: Option<String> = resuming
            .as_ref()
            .and_then(|(_, progress)| progress.streaming_msg_id.clone());
        let streaming_ref = Arc::new(Mutex::new(streaming_msg_id.clone()));
        let streaming_cb = streaming_ref.clone();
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
        let mut on = |step: Step<'_>| match step {
            Step::Acted => {
                if let Some(gate) = &decision {
                    runtime.update(&desk, |desk| desk.papers.forget(gate));
                }
            }
            _ if stop.has_changed().unwrap_or(true) => {}
            Step::Thinking => set_activity(ChiefActivity {
                kind: ActivityKind::Thinking,
                target: None,
            }),
            Step::Text { text, .. } if !text.is_empty() => {
                set_activity(ChiefActivity {
                    kind: ActivityKind::Replying,
                    target: None,
                });
                if let Some(mid) = &streaming_msg_id {
                    let mut locked = lock(&desk);
                    if let Some(m) = locked.agent.messages.iter_mut().find(|m| &m.id == mid) {
                        m.text.push_str(text);
                    }
                    runtime.emit_agent(Event::AgentTextAppended {
                        agent: agent_id.clone(),
                        id: mid.clone(),
                        text: text.to_owned(),
                    });
                } else {
                    let mid = unique("am");
                    let msg = AgentMessage {
                        id: mid.clone(),
                        sender: AgentMessageSender::Agent,
                        text: text.to_owned(),
                        at: now_ms(),
                        attachments: Vec::new(),
                        error: None,
                    };
                    lock(&desk).agent.messages.push(msg.clone());
                    runtime.emit_agent(Event::AgentMessageUpserted {
                        agent: agent_id.clone(),
                        message: Box::new(msg),
                    });
                    streaming_msg_id = Some(mid.clone());
                    *lock(&streaming_cb) = Some(mid);
                }
            }
            Step::Tool { kind, activity } => {
                if starts_work(kind) {
                    runtime.advance(&desk, Status::Running, None);
                }
                if let Some(activity) = activity {
                    set_activity(activity);
                }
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
                runtime.update(&desk, |desk| runtime.hear_answer(desk, text));
            }
            Step::Quota(status) => runtime.observe_quota(&provider, status),
            _ => {}
        };
        let mut stop = self.stop.clone();
        let mut steer = self.steer.clone();
        let turn = match resuming {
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
        };
        if matches!(turn.end, End::Detached { .. }) {
            let final_streaming = lock(&streaming_ref).clone();
            self.conversation.record_detach_meta(
                heard.to_vec(),
                reply_group.map(str::to_owned),
                final_streaming,
                None,
            );
            return Ok(turn);
        }
        if let Some(told) = undecided.filter(|_| turn.end != End::Cancelled) {
            lock(&self.desk).papers.forget(&told.gate);
        }
        if let Some(model) = self.conversation.model() {
            lock(&self.desk).agent.model = Some(model);
        }
        if let Some(effort) = self.conversation.effort() {
            lock(&self.desk).agent.effort = Some(effort);
        }
        Ok(turn)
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
        if !desk.papers.children.is_empty() {
            desk.papers.children.clear();
            let _ = self.store(desk);
        }
        for (_, child) in children.drain() {
            if child.status == Status::Running && self.still_shown(desk, &child) {
                self.emit_agent(Event::AgentUpserted(Box::new(Agent {
                    status,
                    finished_at: Some(now_ms()),
                    activity: None,
                    ..child
                })));
            }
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
            let (name, avatar) = self.new_face();
            let group = self.inherited_group(&desk.agent);
            let child = Agent {
                id: unique(&names::slug(&name, 24)),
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
                archived: false,
                recovered: false,
                messages: Vec::new(),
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
}
