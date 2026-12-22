use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::extract::{Path as UrlPath, State as Shared};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use mh_core::{DomainError, Sender};
use mh_protocol::AgentId;
use mh_protocol::agents::{
    AGENT_SHAPES, Agent, AgentAvatar, Command, Event, Gate, Inspector, PullRequest, Shot, ShotFile,
    Status, VisualEvidence,
};
use mh_protocol::settings::Project;
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, watch};

use crate::acp::ProviderError;
use crate::chief::Voice;
use crate::context::{Speaker, agent_system, collapse, truncate};
use crate::conversation::{Conversation, Input, Need, Turn};
use crate::host::expand_home;
use crate::session::{End, Step, SubagentState};
use crate::thread::write_atomic;
use crate::{CHIEF, Runtime, git, internal, lock, names, now_ms, random, routing, unique};

const OUTPUT_CHARS: usize = 28;
const NOTE_CHARS: usize = 600;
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
    desk: Arc<Mutex<Desk>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Note {
    id: String,
    #[serde(default)]
    speaker: Speaker,
    text: String,
}

impl Note {
    fn new(sender: &Sender, text: String) -> Self {
        Self {
            id: unique("n"),
            speaker: sender.into(),
            text,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Papers {
    pending: Vec<Note>,
    repo: PathBuf,
    model: String,
    worktree: Option<PathBuf>,
    base: String,
    upstream: Option<String>,
    gate: Option<Gate>,
    visual: Option<VisualEvidence>,
    pr: Option<PullRequest>,
    checks_pending: bool,
    said: String,
    note: String,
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
                truncate(papers.note.lines().next().unwrap_or(""), OUTPUT_CHARS)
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

fn same_gate(papers: &Papers, seen: Option<&str>) -> Result<(), DomainError> {
    let open = papers.gate.as_ref();
    if open.map(|gate| gate.id.as_str()) == seen {
        return Ok(());
    }
    Err(DomainError::Invalid(match open {
        Some(gate) => format!(
            "la decisión no corresponde al gate abierto: {} ({})",
            gate.title, gate.id
        ),
        None => "ese gate ya no está abierto".to_owned(),
    }))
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

    fn find_agent(&self, wanted: &str) -> Result<Agent, DomainError> {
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
            .ok_or_else(|| DomainError::NotFound(format!("el agente {wanted}")))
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
            tracing::error!(%error, agent = desk.agent.id, "cannot store an agent");
        }
        self.publish(desk);
    }

    fn store(&self, desk: &mut Desk) -> Result<(), DomainError> {
        desk.agent.output = output(&desk.agent, &desk.papers);
        desk.agent.inspector = inspector(&desk.papers);
        let papers = serde_json::to_vec_pretty(&desk.papers).map_err(internal)?;
        write_atomic(&desk.file, &papers).map_err(internal)
    }

    fn publish(&self, desk: &mut Desk) {
        if let Some(shown) = self.known_agents().iter().find(|a| a.id == desk.agent.id) {
            desk.agent.browser_active = shown.browser_active;
        }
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

    pub(crate) async fn agents(
        self: Arc<Self>,
        sender: Sender,
        command: Command,
    ) -> Result<(), DomainError> {
        match command {
            Command::Dispatch {
                project,
                task,
                provider,
                parent,
            } => {
                let task = Note::new(&sender, task);
                self.dispatch(&project, task, provider, parent).await
            }
            Command::ApproveGate { agent, gate } => {
                let handle = self.handle(&agent)?;
                self.decide(&handle, &sender, gate.as_deref(), |subject| {
                    format!("Aprobado: {subject}. Puedes continuar.")
                })
            }
            Command::RequestChanges { agent, gate, note } => {
                if note.trim().is_empty() {
                    return Err(DomainError::Invalid("la nota está vacía".to_owned()));
                }
                let handle = self.handle(&agent)?;
                self.decide(&handle, &sender, gate.as_deref(), |_| note)
            }
            Command::RequestChangesAudio {
                agent,
                gate,
                mime,
                data_b64,
            } => {
                let voice = Voice::new(mime, data_b64)?;
                let handle = self.handle(&agent)?;
                self.reviewed(&lock(&handle.desk), &sender, gate.as_deref())?;
                let note = self.listen(voice).await?;
                self.decide(&handle, &sender, gate.as_deref(), |_| note)
            }
            Command::Stop { agent } => {
                let handle = self.handle(&agent)?;
                let mut desk = lock(&handle.desk);
                if matches!(desk.agent.status, Status::Done | Status::Failed) {
                    return Err(DomainError::Invalid(format!("{agent} ya terminó")));
                }
                desk.papers.pending.clear();
                handle.stop.send_modify(|epoch| *epoch += 1);
                self.settle(&mut desk, Status::Failed, "Detenido");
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
                let files = self.changed_files(&handle.desk, &request.paths).await?;
                if files.is_empty() && !request.paths.is_empty() {
                    return Err(DomainError::Invalid(
                        "esos archivos no tienen cambios; haz el cambio en tu worktree y abre el gate de nuevo"
                            .to_owned(),
                    ));
                }
                let mut desk = lock(&handle.desk);
                if desk.agent.status == Status::Failed {
                    return Err(DomainError::Invalid(format!(
                        "{} está detenido",
                        desk.agent.name
                    )));
                }
                desk.agent.status = Status::Gate;
                desk.papers.gate = Some(Gate {
                    id: unique("g"),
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
                if self.refresh_pr(&handle.desk).await.map_err(internal)? {
                    Ok(())
                } else {
                    Err(DomainError::NotFound(
                        "un pull request en la rama de este worktree".to_owned(),
                    ))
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
                self.update(&handle.desk, |desk| desk.papers.visual = Some(visual));
                Ok(())
            }
        }
    }

    async fn dispatch(
        self: &Arc<Self>,
        folder: &str,
        task: Note,
        provider: Option<String>,
        parent: Option<AgentId>,
    ) -> Result<(), DomainError> {
        let settings = self.host.settings();
        let project = routing::resolve(&settings.projects, folder)?;
        if task.text.trim().is_empty() {
            return Err(DomainError::Invalid("la tarea está vacía".to_owned()));
        }
        let provider = provider
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| self.host.default_provider());
        self.host
            .command(&provider)
            .await
            .map_err(|error| DomainError::Invalid(error.visible()))?;
        let by_chief = parent.as_deref() == Some(CHIEF);
        let parent = match parent.filter(|_| !by_chief) {
            Some(parent) => Some(self.find_agent(&parent)?.id),
            None => None,
        };
        let model = self.host.default_model(&provider);
        let id = self.deploy(
            Papers {
                repo: expand_home(&project.path),
                model: model.clone(),
                pending: vec![task.clone()],
                ..Papers::default()
            },
            |name, avatar| Agent {
                id: unique(&names::slug(&name, 24)),
                name,
                folder: project.id.clone(),
                provider,
                model: (!model.is_empty()).then_some(model),
                task: title(&task.text),
                status: Status::Planning,
                started_at: now_ms(),
                finished_at: None,
                progress: None,
                output: String::new(),
                parent,
                avatar,
                browser_active: false,
                inspector: None,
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
        make: impl FnOnce(String, AgentAvatar) -> Agent,
    ) -> Result<AgentId, DomainError> {
        let mut live = lock(&self.agents.live);
        let naming = lock(&self.agents.naming);
        let (name, avatar) = self.new_face();
        let mut desk = self.desk(make(name, avatar), papers);
        let id = desk.agent.id.clone();
        let conversation = Conversation::open(self.host.clone(), &id).map_err(internal)?;
        self.store(&mut desk)?;
        self.publish(&mut desk);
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
        mut desk: Desk,
        conversation: Conversation,
        resumed: bool,
    ) -> Handle {
        let id = desk.agent.id.clone();
        let heard = |note: &Note| conversation.thread.lines.iter().any(|l| l.id == note.id);
        desk.papers.pending.retain(|note| !heard(note));
        let handle = Handle {
            wake: Arc::default(),
            stop: Arc::new(watch::Sender::new(0)),
            desk: Arc::new(Mutex::new(desk)),
        };
        live.insert(id, handle.clone());
        let worker = Worker {
            runtime: self.clone(),
            conversation,
            wake: handle.wake.clone(),
            desk: handle.desk.clone(),
            stop: handle.stop.subscribe(),
            children: HashMap::new(),
        };
        self.host.spawn(worker.work(resumed));
        handle
    }

    fn papers(&self, agent: &Agent) -> Result<Papers, DomainError> {
        let file = papers_file(&self.host.ctx.data_dir, &agent.id);
        let papers = std::fs::read(&file).map_err(|_| {
            DomainError::Invalid(format!("{} trabaja dentro de otro agente", agent.name))
        })?;
        serde_json::from_slice(&papers).map_err(internal)
    }

    fn handle(self: &Arc<Self>, wanted: &str) -> Result<Handle, DomainError> {
        self.employ(&mut lock(&self.agents.live), wanted)
    }

    fn employ(
        self: &Arc<Self>,
        live: &mut HashMap<AgentId, Handle>,
        wanted: &str,
    ) -> Result<Handle, DomainError> {
        let agent = self.find_agent(wanted)?;
        if let Some(handle) = live.get(&agent.id) {
            return Ok(handle.clone());
        }
        let papers = self.papers(&agent)?;
        let resumed = working(&agent);
        let conversation = Conversation::open(self.host.clone(), &agent.id).map_err(internal)?;
        Ok(self.hire(live, self.desk(agent, papers), conversation, resumed))
    }

    fn reviewed(
        &self,
        desk: &Desk,
        sender: &Sender,
        seen: Option<&str>,
    ) -> Result<String, DomainError> {
        if desk.dismissed {
            return Err(DomainError::NotFound(format!(
                "el agente {}",
                desk.agent.name
            )));
        }
        same_gate(&desk.papers, seen)?;
        let subject = under_review(&desk.papers).ok_or_else(|| {
            DomainError::Invalid(format!("{} no tiene nada por revisar", desk.agent.name))
        })?;
        let asked = match &desk.papers.gate {
            Some(gate) => Some(gate.requested_at),
            None => desk.agent.finished_at,
        };
        if *sender != Sender::Owner && !asked.is_some_and(|at| self.owner_spoke_since(at)) {
            return Err(DomainError::Invalid(format!(
                "the owner has not written since \"{subject}\" was ready for review; ask them and wait for their answer"
            )));
        }
        Ok(subject)
    }

    fn decide(
        &self,
        handle: &Handle,
        sender: &Sender,
        seen: Option<&str>,
        note: impl FnOnce(&str) -> String,
    ) -> Result<(), DomainError> {
        let mut desk = lock(&handle.desk);
        let subject = self.reviewed(&desk, sender, seen)?;
        let before = (desk.agent.clone(), desk.papers.clone());
        desk.papers.pending.push(Note::new(sender, note(&subject)));
        desk.papers.gate = None;
        desk.papers.said.clear();
        desk.agent.status = Status::Running;
        desk.agent.finished_at = None;
        desk.agent.progress = None;
        if let Err(error) = self.store(&mut desk) {
            (desk.agent, desk.papers) = before;
            return Err(error);
        }
        self.publish(&mut desk);
        handle.wake.notify_one();
        Ok(())
    }

    fn settle(&self, desk: &mut Desk, status: Status, note: &str) {
        if status == Status::Failed {
            desk.papers.gate = None;
            desk.papers.said = note.to_owned();
        }
        if !note.is_empty() {
            desk.papers.note = truncate(note.trim(), NOTE_CHARS);
        }
        if desk.papers.gate.is_some() {
            desk.agent.status = Status::Gate;
        } else if desk.papers.pending.is_empty() {
            desk.agent.status = status;
            desk.agent.finished_at = Some(now_ms());
        } else {
            desk.agent.status = Status::Running;
        }
        self.show(desk);
    }

    fn dismiss(self: &Arc<Self>, live: &mut HashMap<AgentId, Handle>, agent: &Agent) {
        for child in self.known_agents() {
            if child.parent.as_ref() == Some(&agent.id) {
                self.dismiss(live, &child);
            }
        }
        let removed = Event::AgentRemoved {
            id: agent.id.clone(),
        };
        let handle = match self.employ(live, &agent.id) {
            Ok(handle) => handle,
            Err(error) => {
                tracing::debug!(%error, agent = agent.id, "a dismissed agent has no worktree");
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
    ) -> Result<Vec<mh_protocol::agents::FileDiff>, DomainError> {
        let papers = lock(desk).papers.clone();
        let worktree = papers
            .worktree
            .ok_or_else(|| DomainError::Invalid("el agente aún no tiene worktree".to_owned()))?;
        let env = self.host.env().await;
        let base = git::fork_point(&worktree, papers.upstream.as_deref(), &papers.base, env).await;
        git::diff(&worktree, &base, paths, env)
            .await
            .map_err(DomainError::Invalid)
    }

    async fn refresh_pr(&self, desk: &Mutex<Desk>) -> Result<bool, String> {
        let papers = lock(desk).papers.clone();
        let Some(worktree) = papers.worktree else {
            return Ok(false);
        };
        let env = self.host.env().await;
        let Some((pr, pending)) = git::pull_request(&worktree, env).await? else {
            return Ok(false);
        };
        let target = format!("origin/{}", pr.base);
        let base = git::fork_point(&worktree, Some(&target), &papers.base, env).await;
        let files = git::committed(&worktree, &base, env).await?;
        let pr = PullRequest { files, ..pr };
        if (papers.pr.as_ref(), papers.checks_pending) != (Some(&pr), pending) {
            self.update(desk, |desk| {
                desk.papers.pr = Some(pr);
                desk.papers.checks_pending = pending;
            });
        }
        Ok(true)
    }

    fn store_shot(&self, agent: &str, side: &str, shot: ShotFile) -> Result<Shot, DomainError> {
        let refuse = |error: &dyn std::fmt::Display| {
            DomainError::Invalid(format!("la captura {}: {error}", shot.file))
        };
        let bytes = std::fs::read(&shot.file).map_err(|error| refuse(&error))?;
        let kind = imagesize::image_type(&bytes).map_err(|error| refuse(&error))?;
        let extension = match kind {
            imagesize::ImageType::Png => "png",
            imagesize::ImageType::Jpeg => "jpg",
            imagesize::ImageType::Webp => "webp",
            _ => return Err(refuse(&"usa PNG, JPEG o WebP")),
        };
        let size = imagesize::blob_size(&bytes).map_err(|error| refuse(&error))?;
        let dir = self.host.ctx.data_dir.join("evidence").join(agent);
        let name = format!("{}.{extension}", unique(side));
        std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(dir.join(&name), &bytes))
            .map_err(internal)?;
        Ok(Shot {
            label: shot.label,
            caption: shot.caption,
            path: format!("/v1/agents/{agent}/evidence/{name}"),
            width: size.width as u32,
            height: size.height as u32,
        })
    }

    pub(crate) fn resume_agents(self: Arc<Self>) {
        let mut live = lock(&self.agents.live);
        for agent in self.known_agents() {
            let waits = |papers: Papers| papers.checks_pending || !papers.pending.is_empty();
            if !working(&agent) && !self.papers(&agent).is_ok_and(waits) {
                continue;
            }
            if let Err(error) = self.employ(&mut live, &agent.id) {
                tracing::info!(%error, agent = agent.id, "an agent does not resume");
                self.emit_agent(Event::AgentUpserted(Box::new(Agent {
                    status: Status::Failed,
                    finished_at: Some(now_ms()),
                    output: "Interrumpido".to_owned(),
                    ..agent
                })));
            }
        }
    }
}

enum Next {
    Turn(Input),
    Rest { checks: bool },
}

struct Worker {
    runtime: Arc<Runtime>,
    conversation: Conversation,
    wake: Arc<Notify>,
    desk: Arc<Mutex<Desk>>,
    stop: watch::Receiver<u64>,
    children: HashMap<String, Agent>,
}

impl Worker {
    async fn work(mut self, resumed: bool) {
        let checks_every = self.runtime.host.options.checks_every;
        let mut cut = resumed && self.conversation.interrupted();
        if resumed && !cut {
            self.look_for_pr().await;
            let mut desk = lock(&self.desk);
            if working(&desk.agent) {
                self.runtime.settle(&mut desk, Status::Done, "");
            }
        }
        while let Some(next) = self.next(&mut cut) {
            match next {
                Next::Turn(input) => self.turn(input).await,
                Next::Rest { checks } => tokio::select! {
                    () = self.wake.notified() => {}
                    never = self.conversation.rest() => match never {},
                    () = tokio::time::sleep(checks_every), if checks => self.look_for_pr().await,
                },
            }
        }
        let papers = lock(&self.desk).papers.clone();
        let runtime = self.runtime.clone();
        drop(self);
        if let Some(worktree) = papers.worktree {
            let env = runtime.host.env().await;
            if let Err(error) = git::remove_worktree(&papers.repo, &worktree, env).await {
                tracing::warn!(%error, worktree = %worktree.display(), "a dismissed worktree stays on disk");
            }
        }
    }

    fn next(&mut self, cut: &mut bool) -> Option<Next> {
        let desk = lock(&self.desk);
        if desk.dismissed {
            return None;
        }
        self.stop.borrow_and_update();
        if std::mem::take(cut) && working(&desk.agent) {
            return Some(Next::Turn(Input::Continue));
        }
        Some(match desk.papers.pending.first().cloned() {
            Some(Note { id, speaker, text }) => Next::Turn(Input::Say { id, speaker, text }),
            None => Next::Rest {
                checks: desk.papers.checks_pending,
            },
        })
    }

    async fn make_worktree(&self) -> Result<(), String> {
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
        let made = git::add_worktree(&repo, &path, &branch, host.env().await).await?;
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
            self.make_worktree().await.map_err(ProviderError::Setup)?;
        }
        self.need()
    }

    fn need(&self) -> Result<Need, ProviderError> {
        let settings = self.runtime.host.settings();
        let desk = lock(&self.desk);
        let agent = &desk.agent;
        let system = settings
            .projects
            .iter()
            .find(|project: &&Project| project.id == agent.folder)
            .map(agent_system)
            .unwrap_or_default();
        let cwd = desk
            .papers
            .worktree
            .clone()
            .ok_or_else(|| ProviderError::Setup("el worktree no existe".to_owned()))?;
        Ok(Need {
            provider: agent.provider.clone(),
            model: desk.papers.model.clone(),
            cwd,
            system,
        })
    }

    async fn turn(&mut self, input: Input) {
        let heard = match &input {
            Input::Say { id, .. } => Some(id.clone()),
            Input::Continue => None,
        };
        let result = match self.prepare().await {
            Ok(need) => self.run(need, input).await,
            Err(error) => Err(error),
        };
        let done = matches!(&result, Ok(turn) if turn.end == End::Done);
        self.release_children(if done { Status::Done } else { Status::Failed });
        if done {
            self.look_for_pr().await;
        }
        let mut desk = lock(&self.desk);
        desk.papers
            .pending
            .retain(|note| Some(&note.id) != heard.as_ref());
        if self.stop.has_changed().unwrap_or(true) {
            return;
        }
        match result {
            Ok(turn) => self.runtime.settle(&mut desk, Status::Done, &turn.text),
            Err(error) => {
                self.runtime
                    .settle(&mut desk, Status::Failed, &error.visible());
            }
        }
    }

    fn release_children(&mut self, status: Status) {
        let desk = lock(&self.desk);
        for (_, child) in self.children.drain() {
            if child.status == Status::Running && self.runtime.still_shown(&desk, &child) {
                self.runtime
                    .emit_agent(Event::AgentUpserted(Box::new(Agent {
                        status,
                        finished_at: Some(now_ms()),
                        ..child
                    })));
            }
        }
    }

    async fn run(&mut self, need: Need, input: Input) -> Result<Turn, ProviderError> {
        let runtime = self.runtime.clone();
        let desk = self.desk.clone();
        let children = &mut self.children;
        let provider = need.provider.clone();
        let stop = self.stop.clone();
        let mut on = |step: Step<'_>| match step {
            _ if stop.has_changed().unwrap_or(true) => {}
            Step::Tool { kind } if starts_work(kind) => {
                runtime.advance(&desk, Status::Running, None);
            }
            Step::Plan {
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
                runtime.advance(&desk, status, (done > 0).then_some(percent));
            }
            Step::Subagent { id, title, state } => {
                runtime.follow(&desk, children, id, title, state);
            }
            Step::Quota(status) => runtime.observe_quota(&provider, status),
            _ => {}
        };
        let mut stop = self.stop.clone();
        let turn = self
            .conversation
            .turn(need, input, &mut stop, &mut on)
            .await?;
        if let Some(model) = self.conversation.model() {
            lock(&self.desk).agent.model = Some(model);
        }
        Ok(turn)
    }

    async fn look_for_pr(&self) {
        if let Err(error) = self.runtime.refresh_pr(&self.desk).await {
            tracing::warn!(%error, "cannot read the pull request of an agent");
        }
    }
}

impl Runtime {
    fn still_shown(&self, desk: &Desk, child: &Agent) -> bool {
        !desk.dismissed && self.known_agents().iter().any(|a| a.id == child.id)
    }

    fn follow(
        &self,
        desk: &Mutex<Desk>,
        children: &mut HashMap<String, Agent>,
        session: &str,
        title: Option<&str>,
        state: SubagentState,
    ) {
        let desk = lock(desk);
        if desk.dismissed {
            return;
        }
        let child = children.entry(session.to_owned()).or_insert_with(|| {
            let _naming = lock(&self.agents.naming);
            let (name, avatar) = self.new_face();
            let child = Agent {
                id: unique(&names::slug(&name, 24)),
                name,
                task: title.unwrap_or("Subtarea").to_owned(),
                status: Status::Running,
                started_at: now_ms(),
                finished_at: None,
                progress: None,
                output: String::new(),
                parent: Some(desk.agent.id.clone()),
                avatar,
                browser_active: false,
                inspector: None,
                ..desk.agent.clone()
            };
            self.emit_agent(Event::AgentUpserted(Box::new(child.clone())));
            child
        });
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
        child.finished_at = (status != Status::Running).then(now_ms);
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
            task: "RLS".to_owned(),
            status,
            started_at: 0,
            finished_at: None,
            progress,
            output: String::new(),
            parent: None,
            avatar: names::avatar("Nori", &HashSet::new(), 0),
            browser_active: false,
            inspector: None,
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
