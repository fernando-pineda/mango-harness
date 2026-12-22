mod review;
mod texts;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use mh_core::{BoxFuture, Ctx, Domain, DomainError, Sender};
use mh_i18n::Lang;
use mh_protocol::agents::{Agent, Event as AgentEvent, Status};
use mh_protocol::learning::{Command, Entry, EntryStatus, Event, Store};
use mh_protocol::settings::Event as SettingsEvent;
use mh_protocol::{AgentId, Event as AnyEvent};
use mh_runtime::{OneShots, Options, lang_of, transcript};
use tokio::sync::Semaphore;
use tokio::sync::broadcast::error::RecvError;

const AT_ONCE: usize = 2;

pub struct Service {
    curator: Arc<Curator>,
}

struct Curator {
    ctx: Ctx,
    reviewers: OneShots,
    slots: Semaphore,
}

impl Service {
    pub fn new(ctx: Ctx) -> Self {
        Self::with_options(ctx, Options::default())
    }

    pub fn with_options(ctx: Ctx, options: Options) -> Self {
        Self {
            curator: Arc::new(Curator {
                reviewers: OneShots::new(ctx.clone(), options),
                slots: Semaphore::new(AT_ONCE),
                ctx,
            }),
        }
    }
}

impl Domain for Service {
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
            let lang = lang_of(&*self.curator.ctx.hub, &sender);
            match command {
                Command::Forget { id } => self.curator.forget(&id, lang),
            }
        })
    }

    fn start(&self) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async {
            self.curator.clone().start();
            Ok(())
        })
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.curator.reviewers.stop())
    }
}

fn finished(agent: &Agent) -> bool {
    matches!(agent.status, Status::Done | Status::Failed)
}

impl Curator {
    fn emit(&self, event: Event) {
        self.ctx.hub.emit(AnyEvent::Learning(event));
    }

    fn start(self: Arc<Self>) {
        let events = self.ctx.hub.subscribe();
        let state = self.ctx.hub.snapshot();
        for id in state.learning.active_tasks {
            self.emit(Event::ReviewFinished { agent: id.clone() });
            if let Some(agent) = state.agents.agents.iter().find(|agent| agent.id == id) {
                self.reviewers.spawn(self.clone().review(agent.clone()));
            }
        }
        let settled = state.agents.agents.iter().filter(|agent| finished(agent));
        let settled = settled.map(|agent| agent.id.clone()).collect();
        let enabled = state.settings.chief.self_learning.enabled;
        let watch = self.clone().watch(events, settled, enabled);
        self.reviewers.spawn(watch);
    }

    async fn watch(
        self: Arc<Self>,
        mut events: tokio::sync::broadcast::Receiver<Arc<(u64, AnyEvent)>>,
        mut settled: HashSet<AgentId>,
        mut enabled: bool,
    ) {
        loop {
            let seen = match events.recv().await {
                Ok(event) => match &event.1 {
                    AnyEvent::Agents(AgentEvent::AgentUpserted(agent)) => vec![(**agent).clone()],
                    AnyEvent::Settings(SettingsEvent::Chief(chief)) => {
                        enabled = chief.self_learning.enabled;
                        continue;
                    }
                    _ => continue,
                },
                Err(RecvError::Lagged(_)) => {
                    let state = self.ctx.hub.snapshot();
                    enabled = state.settings.chief.self_learning.enabled;
                    state.agents.agents
                }
                Err(RecvError::Closed) => return,
            };
            for agent in seen {
                if !finished(&agent) {
                    settled.remove(&agent.id);
                } else if settled.insert(agent.id.clone()) && enabled {
                    self.reviewers.spawn(self.clone().review(agent));
                }
            }
        }
    }

    async fn review(self: Arc<Self>, agent: Agent) {
        let Ok(_slot) = self.slots.acquire().await else {
            return;
        };
        let learning = self.ctx.hub.snapshot().settings.chief.self_learning;
        if !learning.enabled {
            return;
        }
        let lines = match transcript(&self.ctx.data_dir, &agent.id) {
            Ok(lines) if !lines.is_empty() => lines,
            Ok(_) => return,
            Err(error) => {
                tracing::warn!(%error, agent = agent.id, "cannot read the transcript of a task");
                return;
            }
        };
        let opened = self
            .reviewers
            .open_light(&learning.provider, &learning.model)
            .await;
        let mut reviewer = match opened {
            Ok(reviewer) => reviewer,
            Err(error) => {
                tracing::warn!(%error, provider = learning.provider, "a task was not reviewed");
                return;
            }
        };
        self.emit(Event::ReviewStarted {
            agent: agent.id.clone(),
            provider: learning.provider,
            model: reviewer.model().to_owned(),
        });
        let known = self.known(&agent.folder);
        let lang = self.ctx.hub.lang();
        match reviewer
            .ask(&review::prompt(&agent, &lines, &known, lang))
            .await
        {
            Ok(reply) => {
                if let Err(error) = self.learn(&agent, &reply) {
                    tracing::warn!(%error, agent = agent.id, "a review left no entries");
                }
            }
            Err(error) => tracing::warn!(%error, agent = agent.id, "a review did not finish"),
        }
        self.emit(Event::ReviewFinished { agent: agent.id });
        reviewer.close().await;
    }

    fn known(&self, folder: &str) -> Vec<Entry> {
        let entries = self.ctx.hub.snapshot().learning.entries;
        entries
            .into_iter()
            .filter(|entry| entry.folder == folder)
            .collect()
    }

    fn learn(&self, agent: &Agent, reply: &str) -> Result<(), String> {
        let lessons = review::lessons(reply, &self.known(&agent.folder))?;
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_millis() as i64;
        for (number, (store, lesson)) in lessons.into_iter().enumerate() {
            let entry = Entry {
                id: format!("{}-{at:x}-{number}", agent.id),
                store,
                folder: agent.folder.clone(),
                category: lesson.category,
                text: lesson.text,
                agent: Some(agent.id.clone()),
                at,
                status: EntryStatus::Saved,
            };
            save(&self.path(&entry), &entry, &agent.name).map_err(|error| error.to_string())?;
            self.emit(Event::EntryUpserted(entry));
        }
        Ok(())
    }

    fn path(&self, entry: &Entry) -> PathBuf {
        let store = match entry.store {
            Store::Memorias => "memorias",
            Store::Wiki => "wiki",
        };
        self.ctx
            .data_dir
            .join("learning")
            .join(safe(&entry.folder))
            .join(store)
            .join(format!("{}.md", safe(&entry.id)))
    }

    fn forget(&self, id: &str, lang: Lang) -> Result<(), DomainError> {
        let entries = self.ctx.hub.snapshot().learning.entries;
        let entry = entries
            .iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| DomainError::Invalid(texts::GONE.get(lang).to_owned()))?;
        match std::fs::remove_file(self.path(entry)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                tracing::error!(%error, id, "cannot delete an entry");
                return Err(DomainError::Internal(texts::KEPT.get(lang).to_owned()));
            }
            _ => {}
        }
        self.emit(Event::EntryRemoved { id: id.to_owned() });
        Ok(())
    }
}

fn safe(name: &str) -> String {
    let safe = |ch: char| ch.is_alphanumeric() || matches!(ch, '-' | '_');
    name.chars()
        .map(|ch| if safe(ch) { ch } else { '-' })
        .collect()
}

fn save(path: &Path, entry: &Entry, agent: &str) -> std::io::Result<()> {
    let quoted = |text: &str| serde_json::Value::from(text).to_string();
    let text = format!(
        "---\nid: {}\nfolder: {}\ncategory: {}\nagent: {}\nat: {}\n---\n\n{}\n",
        quoted(&entry.id),
        quoted(&entry.folder),
        quoted(entry.category.id()),
        quoted(agent),
        entry.at,
        entry.text
    );
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_name_cannot_leave_the_learning_directory() {
        assert_eq!(safe("../../etc"), "------etc");
        assert_eq!(safe("kinal-web_2"), "kinal-web_2");
    }
}
