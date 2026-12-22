use std::sync::{Arc, Mutex, MutexGuard};

use mh_core::{BoxFuture, Ctx, Domain, DomainError, Hub, Sender, now_ms};
use mh_i18n::Lang;
use mh_protocol::WorkspaceState;
use mh_protocol::journeys::{
    Branch, Command, Comment, Event, Journey, JourneyStatus, Reply, Screen,
};
use tokio::task::spawn_blocking;

use crate::captures::{self, Delivery, Shelf};
use crate::error::{Error, Refusal, Result};
use crate::manifest::Manifest;
use crate::{routes, texts};

const MAX_TEXT_CHARS: usize = 10_000;
const CHIEF: &str = "chief";

pub struct Service {
    desk: Arc<Desk>,
}

pub struct Desk {
    hub: Arc<dyn Hub>,
    pub shelf: Shelf,
    turn: Mutex<()>,
}

impl Service {
    pub fn new(ctx: Ctx) -> Self {
        let shelf = Shelf::new(&ctx.data_dir);
        let stored = ctx.hub.snapshot().journeys.journeys;
        if let Err(error) = shelf.sweep(&stored) {
            tracing::warn!(%error, "cannot remove unused journey captures");
        }
        for mut journey in stored {
            let mut changed = false;
            for screen in &mut journey.screens {
                if screen.dark_size.is_none()
                    && let Some(url) = screen.dark.as_deref()
                    && let Some(size) = shelf.png_size(&journey.id, url)
                {
                    screen.dark_size = Some(size);
                    changed = true;
                }
                if screen.light_size.is_none()
                    && let Some(url) = screen.light.as_deref()
                    && let Some(size) = shelf.png_size(&journey.id, url)
                {
                    screen.light_size = Some(size);
                    changed = true;
                }
            }
            if changed {
                ctx.hub
                    .emit(mh_protocol::Event::Journeys(Event::JourneyUpserted(
                        journey,
                    )));
            }
        }
        Self {
            desk: Arc::new(Desk {
                hub: ctx.hub,
                shelf,
                turn: Mutex::new(()),
            }),
        }
    }
}

impl Domain for Service {
    type Command = Command;

    fn handle(&self, command: Command) -> BoxFuture<'_, Result<(), DomainError>> {
        self.handle_from(Sender::Owner, command)
    }

    fn handle_from(
        &self,
        sender: Sender,
        command: Command,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        let desk = self.desk.clone();
        Box::pin(async move {
            spawn_blocking(move || {
                desk.run(sender.clone(), command)
                    .map_err(|refusal| texts::refusal(refusal).get(desk.lang(&sender)))
            })
            .await
            .expect("a journey command does not panic")
            .map_err(|reason| DomainError::Invalid(reason.into()))
        })
    }

    fn routes(&self) -> axum::Router {
        routes::router(self.desk.clone())
    }
}

impl Desk {
    fn lang(&self, sender: &Sender) -> Lang {
        match sender {
            Sender::Owner => self.hub.lang(),
            Sender::Agent(_) => Lang::En,
        }
    }

    fn run(&self, sender: Sender, command: Command) -> Result<(), Refusal> {
        match command {
            Command::AddComment {
                journey,
                screen,
                screens,
                pin_x,
                pin_y,
                bulk,
                body,
            } => {
                let (author, by_agent) = self.author(sender)?;
                let body = written(&body)?;
                if !bulk && ![pin_x, pin_y].iter().all(|at| (0.0..=1.0).contains(at)) {
                    return Err(Refusal::PinOutside);
                }
                let id = new_id()?;
                self.edit(&journey, |journey| {
                    let targets = if screens.is_empty() {
                        vec![screen.clone()]
                    } else {
                        screens
                    };
                    if targets.is_empty()
                        || targets
                            .iter()
                            .any(|target| journey.screens.iter().all(|s| s.id != *target))
                    {
                        return Err(Refusal::NoScreen);
                    }
                    let primary = targets[0].clone();
                    journey.comments.push(Comment {
                        id,
                        screen: primary,
                        screens: if bulk || targets.len() > 1 {
                            targets
                        } else {
                            Vec::new()
                        },
                        pin_x: if bulk { 0.5 } else { pin_x },
                        pin_y: if bulk { 0.5 } else { pin_y },
                        bulk,
                        author,
                        body,
                        at: now_ms(),
                        resolved: false,
                        replies: Vec::new(),
                        by_agent,
                        delivered: by_agent,
                    });
                    Ok(())
                })
            }
            Command::Reply {
                journey,
                comment,
                body,
            } => {
                let (author, by_agent) = self.author(sender)?;
                let body = written(&body)?;
                self.edit(&journey, |journey| {
                    let comment = find(journey, &comment)?;
                    comment.resolved &= by_agent;
                    comment.replies.push(Reply {
                        author,
                        body,
                        at: now_ms(),
                        by_agent,
                        delivered: by_agent,
                    });
                    Ok(())
                })
            }
            Command::Resolve { journey, comment } => self.settle(&journey, &comment, true),
            Command::Reopen { journey, comment } => self.settle(&journey, &comment, false),
            Command::DeleteComment { journey, comment } => self.edit(&journey, |journey| {
                let before = journey.comments.len();
                journey.comments.retain(|c| c.id != comment);
                if journey.comments.len() == before {
                    return Err(Refusal::NoComment);
                }
                Ok(())
            }),
            Command::SendComments { journey } => self.edit(&journey, |journey| {
                for comment in &mut journey.comments {
                    if !comment.resolved {
                        comment.delivered = true;
                        for reply in &mut comment.replies {
                            reply.delivered = true;
                        }
                    }
                }
                Ok(())
            }),
            Command::Remove { journey } => self.remove(journey),
        }
    }

    fn turn(&self) -> MutexGuard<'_, ()> {
        self.turn.lock().expect("no code panics during its turn")
    }

    fn journey(&self, id: &str) -> Option<Journey> {
        let journeys = self.hub.snapshot().journeys.journeys;
        journeys.into_iter().find(|journey| journey.id == id)
    }

    fn author(&self, sender: Sender) -> Result<(String, bool), Refusal> {
        match sender {
            Sender::Owner => Ok((String::new(), false)),
            Sender::Agent(id) => agent_name(&self.hub.snapshot(), &id)
                .map(|name| (name, true))
                .ok_or(Refusal::NoAgent),
        }
    }

    fn emit(&self, event: Event) {
        self.hub.emit(mh_protocol::Event::Journeys(event));
    }

    fn edit(
        &self,
        id: &str,
        change: impl FnOnce(&mut Journey) -> Result<(), Refusal>,
    ) -> Result<(), Refusal> {
        let _turn = self.turn();
        let mut journey = self.journey(id).ok_or(Refusal::NoJourney)?;
        change(&mut journey)?;
        journey.updated_at = now_ms();
        self.emit(Event::JourneyUpserted(journey));
        Ok(())
    }

    fn settle(&self, journey: &str, comment: &str, resolved: bool) -> Result<(), Refusal> {
        self.edit(journey, |journey| {
            find(journey, comment)?.resolved = resolved;
            Ok(())
        })
    }

    fn remove(&self, id: String) -> Result<(), Refusal> {
        let _turn = self.turn();
        self.journey(&id).ok_or(Refusal::NoJourney)?;
        self.emit(Event::JourneyRemoved { id: id.clone() });
        self.tidy(&id, &Vec::from_iter(&self.journey(&id)));
        Ok(())
    }

    pub fn publish(
        &self,
        sender: Sender,
        id: &str,
        mut manifest: Manifest,
        delivery: Delivery,
    ) -> Result<(Journey, bool)> {
        let status = manifest.status.unwrap_or(JourneyStatus::Published);
        if status == JourneyStatus::Approved && sender != Sender::Owner {
            return Err(Error::NotApprover);
        }
        let (shots, parsed_branches) = manifest.parse_graph()?;
        if let Some(unknown) = delivery.labels().find(|label| !manifest.names(label)) {
            return Err(Error::UnknownCapture(unknown.into()));
        }
        let variant = |label: Option<String>| match label {
            Some(label) => match (delivery.name(&label), delivery.size(&label)) {
                (Some(name), size) => Ok((Some(captures::url(id, name)), size)),
                (None, _) => Err(Error::MissingCapture(label)),
            },
            None => Ok((None, None)),
        };
        let screens = shots
            .into_iter()
            .map(|shot| {
                let (dark, dark_size) = variant(shot.dark)?;
                let (light, light_size) = variant(shot.light)?;
                Ok(Screen {
                    id: shot.id,
                    title: shot.title,
                    subtitle: shot.subtitle,
                    dark,
                    light,
                    next_label: shot.next_label,
                    dark_size,
                    light_size,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let branches: Vec<Branch> = parsed_branches
            .into_iter()
            .filter(|b| screens.iter().any(|s| s.id == b.from))
            .map(|b| Branch {
                id: b.id,
                from: b.from,
                title: b.title,
                action: b.action,
                screens: b.screens,
            })
            .collect();

        let _turn = self.turn();
        let replaced = self.journey(id);
        if replaced
            .as_ref()
            .is_some_and(|it| !may_replace(&sender, it))
        {
            return Err(Error::NotPublisher);
        }
        let created = replaced.is_none();
        let journey = Journey {
            id: id.into(),
            platform: manifest.platform,
            title: manifest.title,
            status,
            updated_at: now_ms(),
            screens,
            branches,
            comments: replaced
                .as_ref()
                .map_or_else(Vec::new, |journey| journey.comments.clone()),
            published_by: match (&replaced, sender) {
                (Some(journey), _) => journey.published_by.clone(),
                (None, Sender::Agent(id)) => Some(id),
                (None, Sender::Owner) => None,
            },
        };
        let placed = self.shelf.place(id, &delivery);
        if placed.is_ok() {
            self.emit(Event::JourneyUpserted(journey.clone()));
        }
        let stored = self.journey(id);
        self.tidy(id, &Vec::from_iter(replaced.iter().chain(&stored)));
        placed?;
        if stored.as_ref() != Some(&journey) {
            return Err(Error::Unsaved);
        }
        Ok((journey, created))
    }

    fn tidy(&self, id: &str, versions: &[&Journey]) {
        if let Err(error) = self.shelf.tidy(id, versions) {
            tracing::warn!(id, %error, "cannot remove unused journey captures");
        }
    }
}

fn may_replace(sender: &Sender, journey: &Journey) -> bool {
    match sender {
        Sender::Owner => true,
        Sender::Agent(id) => id == CHIEF || journey.published_by.as_ref() == Some(id),
    }
}

fn agent_name(state: &WorkspaceState, id: &str) -> Option<String> {
    if id == CHIEF {
        return Some(state.settings.chief.name.clone());
    }
    let mut agents = state.agents.agents.iter();
    agents
        .find(|agent| agent.id == id)
        .map(|agent| agent.name.clone())
}

fn new_id() -> Result<String, Refusal> {
    let number = getrandom::u64().map_err(|error| {
        tracing::error!(%error, "no randomness for a comment id");
        Refusal::NoId
    })?;
    Ok(format!("c-{number:016x}"))
}

fn written(text: &str) -> Result<String, Refusal> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Refusal::EmptyText);
    }
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(Refusal::LongText);
    }
    Ok(text.into())
}

fn find<'a>(journey: &'a mut Journey, comment: &str) -> Result<&'a mut Comment, Refusal> {
    let mut comments = journey.comments.iter_mut();
    comments.find(|c| c.id == comment).ok_or(Refusal::NoComment)
}

#[cfg(test)]
mod tests {
    use mh_protocol::{agents, settings};
    use mh_store::Store;
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;
    use crate::png::samples::png;

    struct Room {
        dir: TempDir,
        store: Arc<Store>,
        service: Service,
    }

    impl Room {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let store = Arc::new(Store::in_memory().unwrap());
            let service = Service::new(Ctx {
                data_dir: dir.path().into(),
                hub: store.clone(),
            });
            Self {
                dir,
                store,
                service,
            }
        }

        fn published() -> Self {
            let room = Self::new();
            room.publish(&["chat", "voz"], b"one").unwrap();
            room
        }

        fn publish(&self, screens: &[&str], pixels: &[u8]) -> Result<(Journey, bool)> {
            let nodes: Vec<_> = screens
                .iter()
                .map(|id| json!({ "id": id, "title": id, "screen": "all" }))
                .collect();
            let manifest = json!({
                "title": "Kinal",
                "platform": "mobile",
                "nodes": nodes,
                "screens": { "all": { "dark": "/tmp/all.png" } },
            });
            let manifest = Manifest::parse(manifest.to_string().as_bytes()).unwrap();
            let mut delivery = self.service.desk.shelf.open_delivery().unwrap();
            delivery
                .add("/tmp/all.png".into(), &png(8, 8, &[pixels]))
                .unwrap();
            let desk = &self.service.desk;
            desk.publish(Sender::Owner, "kinal", manifest, delivery)
        }

        fn run(&self, sender: Sender, command: Command) -> Result<(), Refusal> {
            self.service.desk.run(sender, command)
        }

        fn journey(&self) -> Journey {
            self.service.desk.journey("kinal").unwrap()
        }

        fn commented(&self) -> String {
            self.run(Sender::Owner, comment("chat", 0.5, "Sobra un paso"))
                .unwrap();
            self.journey().comments.last().unwrap().id.clone()
        }

        fn restarted(&self) {
            Service::new(Ctx {
                data_dir: self.dir.path().into(),
                hub: self.store.clone(),
            });
        }

        fn files(&self) -> usize {
            let home = self.dir.path().join("journeys/kinal");
            std::fs::read_dir(home).map_or(0, Iterator::count)
        }
    }

    fn comment(screen: &str, pin: f32, body: &str) -> Command {
        Command::AddComment {
            journey: "kinal".into(),
            screen: screen.into(),
            screens: Vec::new(),
            pin_x: pin,
            pin_y: pin,
            bulk: false,
            body: body.into(),
        }
    }

    fn reply(comment: &str) -> Command {
        Command::Reply {
            journey: "kinal".into(),
            comment: comment.into(),
            body: " De acuerdo ".into(),
        }
    }

    fn agent(id: &str) -> Sender {
        Sender::Agent(id.into())
    }

    #[test]
    fn the_author_is_whoever_sends_the_command() {
        let room = Room::published();
        room.store
            .emit(mh_protocol::Event::Settings(settings::Event::Chief(
                settings::Chief {
                    name: "Mango".into(),
                    ..settings::Chief::default()
                },
            )));
        let tito = mh_fixtures::demo().agents.agents.remove(0);
        room.store
            .emit(mh_protocol::Event::Agents(agents::Event::AgentUpserted(
                Box::new(tito),
            )));
        let id = room.commented();
        for sender in [Sender::Owner, agent(CHIEF), agent("tito")] {
            room.run(sender, reply(&id)).unwrap();
        }
        room.run(agent("tito"), comment_on_chat("Hola")).unwrap();
        let comments = room.journey().comments;
        let signed: Vec<_> = comments
            .iter()
            .map(|c| (c.author.as_str(), c.by_agent))
            .collect();
        assert_eq!(signed, [("", false), ("Tito", true)]);
        let signed: Vec<_> = comments[0]
            .replies
            .iter()
            .map(|r| (r.author.as_str(), r.by_agent))
            .collect();
        assert_eq!(signed, [("", false), ("Mango", true), ("Tito", true)]);
        assert_eq!(comments[0].replies[0].body, "De acuerdo");
        assert_eq!(room.run(agent("nadie"), reply(&id)), Err(Refusal::NoAgent));
    }

    fn comment_on_chat(body: &str) -> Command {
        comment("chat", 0.5, body)
    }

    #[test]
    fn a_comment_can_be_resolved_and_reopened() {
        let room = Room::published();
        let comment = room.commented();
        let journey = String::from("kinal");
        let settle = |resolved: bool| {
            let (journey, comment) = (journey.clone(), comment.clone());
            let command = if resolved {
                Command::Resolve { journey, comment }
            } else {
                Command::Reopen { journey, comment }
            };
            room.run(Sender::Owner, command).unwrap();
            room.journey().comments[0].resolved
        };
        assert!(settle(true));
        assert!(!settle(false));

        assert!(settle(true));
        let resolved = |sender| {
            room.run(sender, reply(&comment)).unwrap();
            room.journey().comments[0].resolved
        };
        assert!(resolved(agent(CHIEF)));
        assert!(!resolved(Sender::Owner));
    }

    #[test]
    fn refused_commands_explain_why_and_change_nothing() {
        let room = Room::published();
        let before = room.journey();
        let gone = Command::Remove {
            journey: "otro".into(),
        };
        let long = "a".repeat(MAX_TEXT_CHARS + 1);
        for (command, reason) in [
            (gone, Refusal::NoJourney),
            (reply("c-0"), Refusal::NoComment),
            (comment("pago", 0.5, "Hola"), Refusal::NoScreen),
            (comment_on_chat(" \n"), Refusal::EmptyText),
            (comment_on_chat(&long), Refusal::LongText),
            (comment("chat", 1.1, "Hola"), Refusal::PinOutside),
            (comment("chat", f32::NAN, "Hola"), Refusal::PinOutside),
        ] {
            assert_eq!(room.run(Sender::Owner, command), Err(reason));
        }
        assert_eq!(room.journey(), before);
    }

    #[tokio::test]
    async fn the_owner_reads_refusals_in_the_language_of_the_app_and_agents_in_english() {
        let room = Room::published();
        let mut general = room.store.snapshot().settings.general;
        general.language = Lang::Es.code().into();
        let general = settings::Event::General(general);
        room.store.emit(mh_protocol::Event::Settings(general));
        let refusal = async |sender| {
            let refused = room.service.handle_from(sender, reply("c-0")).await;
            refused.unwrap_err().to_string()
        };
        assert_eq!(refusal(Sender::Owner).await, "ese comentario ya no existe");
        assert_eq!(refusal(agent(CHIEF)).await, "that comment no longer exists");
    }

    #[test]
    fn a_new_version_keeps_the_comments_and_the_captures_it_replaced() {
        let room = Room::published();
        let first = room.journey();
        let id = room.commented();
        let (second, created) = room.publish(&["chat"], b"two").unwrap();
        assert!(!created);
        assert_eq!(second, room.journey());
        assert_eq!(second.comments[0].id, id);
        assert_ne!(second.screens[0].dark, first.screens[0].dark);
        assert_eq!(room.files(), 2);
        room.publish(&["chat"], b"three").unwrap();
        assert_eq!(room.files(), 2);
        room.restarted();
        assert_eq!(room.files(), 1);
    }

    #[test]
    fn a_refused_version_leaves_the_stored_one_whole() {
        let room = Room::published();
        let before = room.journey();
        assert!(matches!(
            room.publish(&["chat", "chat"], b"two"),
            Err(Error::RepeatedScreen(_))
        ));
        let blocked = room.dir.path().join("journeys/kinal");
        let kept = room.dir.path().join("kept");
        std::fs::rename(&blocked, &kept).unwrap();
        std::fs::write(&blocked, "").unwrap();
        assert!(matches!(
            room.publish(&["chat"], b"two"),
            Err(Error::Disk(_))
        ));
        assert_eq!(room.journey(), before);
    }

    #[test]
    fn a_removed_journey_takes_its_captures_with_it() {
        let room = Room::published();
        assert_eq!(room.files(), 1);
        let remove = Command::Remove {
            journey: "kinal".into(),
        };
        room.run(Sender::Owner, remove).unwrap();
        assert!(room.store.snapshot().journeys.journeys.is_empty());
        assert!(!room.dir.path().join("journeys/kinal").exists());
    }

    #[test]
    fn starting_keeps_the_captures_in_use() {
        let room = Room::published();
        let stray = room.dir.path().join("journeys/kinal/stray.png");
        std::fs::write(&stray, "").unwrap();
        room.restarted();
        assert_eq!(room.files(), 1);
        assert!(!stray.exists());
    }
}
