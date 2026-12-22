mod support;

use mh_core::{Domain, Hub};
use mh_curator::Service;
use mh_protocol::agents::Status;
use mh_protocol::learning::{Command, Event, Store};
use mh_protocol::settings::Event as SettingsEvent;
use mh_protocol::{Event as AnyEvent, WorkspaceState};
use support::{World, options};

const REVIEW: &str = r#"{"memories":[{"category":"avoided_mistake","text":"Agregar política DELETE para admin en RLS"}],
"wiki":[{"category":"lesson","text":"Las migraciones RLS viven en policy.sql"}]}"#;

fn learning(state: &mut WorkspaceState) {
    state.settings.chief.self_learning.enabled = true;
    state.settings.chief.self_learning.provider = "google".to_owned();
    state.settings.chief.self_learning.model = "gemini-3-flash".to_owned();
}

async fn world(review: &str, change: impl FnOnce(&mut WorkspaceState)) -> (World, Service) {
    let world = World::with("resume", options(), change).await;
    std::fs::write(world.dir.path().join("fake/review"), review).unwrap();
    let service = Service::with_options(world.ctx(), options());
    service.start().await.unwrap();
    (world, service)
}

#[tokio::test]
async fn a_finished_task_leaves_memorias_and_wiki_without_blocking_the_chat() {
    let (world, service) = world(REVIEW, learning).await;
    let mut events = world.hub.subscribe();
    let agent = world
        .dispatch("!run echo 'permission denied' >&2; false")
        .await;
    world.agent(&agent.id, Status::Done).await;
    assert_eq!(world.ask("hola").await.text, "got: hola");
    let entries = world
        .until("both entries", |state| {
            let learning = &state.learning;
            (learning.entries.len() == 2 && learning.active_tasks.is_empty())
                .then(|| learning.entries.clone())
        })
        .await;
    assert_eq!(
        (entries[0].store, entries[1].store),
        (Store::Memorias, Store::Wiki)
    );
    assert!(
        entries
            .iter()
            .all(|e| e.folder == "shield" && e.agent.as_ref() == Some(&agent.id))
    );

    let started = loop {
        let event = events.recv().await.unwrap();
        if let AnyEvent::Learning(Event::ReviewStarted { model, .. }) = &event.1 {
            break model.clone();
        }
    };
    assert_eq!(started, "fake-small");

    let prompts = world.prompts();
    let review = prompts
        .iter()
        .find(|p| p.contains("Answer with JSON only"))
        .unwrap();
    assert!(
        review.contains("Failed step: Bash: permission denied"),
        "{review}"
    );

    let dir = world.data().join("learning/shield/memorias");
    let file = dir.join(format!("{}.md", entries[0].id));
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(saved.contains("category: \"avoided_mistake\""));
    assert!(saved.ends_with("Agregar política DELETE para admin en RLS\n"));

    let forget = Command::Forget {
        id: entries[0].id.clone(),
    };
    service.handle(forget.clone()).await.unwrap();
    assert!(!file.exists());
    assert_eq!(world.state().learning.entries.len(), 1);
    assert!(service.handle(forget).await.is_err());
}

#[tokio::test]
async fn a_task_is_reviewed_once_and_only_after_its_background_work() {
    let (world, _service) = world(REVIEW, learning).await;
    let agent = world
        .dispatch("!busy\n!tasks a\n!say Working.\n!result\n!answer\n!idle\n!until a\n!tasks\n!busy\n!say It is true now.\n!result\n!idle")
        .await;
    world
        .until("the first answer", |_| {
            (world.transcript(&agent.id).len() == 2).then_some(())
        })
        .await;
    world.reach("a");
    world.agent(&agent.id, Status::Done).await;
    world
        .until("the review", |state| {
            (state.learning.entries.len() == 2).then_some(())
        })
        .await;
    let prompts = world.prompts();
    let mut reviews = prompts
        .iter()
        .filter(|p| p.contains("Answer with JSON only"));
    assert!(reviews.next().unwrap().contains("It is true now."));
    assert_eq!(reviews.next(), None);
}

#[tokio::test]
async fn off_reviews_nothing_and_on_reviews_only_what_finishes_later() {
    let (world, _service) = world(REVIEW, |state| {
        learning(state);
        state.settings.chief.self_learning.enabled = false;
    })
    .await;
    let mut events = world.hub.subscribe();
    let ignored = world.dispatch("one").await;
    world.agent(&ignored.id, Status::Done).await;
    let mut state = world.state();
    learning(&mut state);
    let chief = SettingsEvent::Chief(state.settings.chief);
    world.hub.emit(AnyEvent::Settings(chief));
    let reviewed = world.dispatch("two").await;
    world
        .until("the second task to be reviewed", |state| {
            (state.learning.entries.len() == 2).then_some(())
        })
        .await;
    let mut started = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let AnyEvent::Learning(Event::ReviewStarted { agent, .. }) = &event.1 {
            started.push(agent.clone());
        }
    }
    assert_eq!(started, [reviewed.id]);
}

#[tokio::test]
async fn an_unreadable_review_ends_without_entries() {
    let (world, _service) = world("nothing to add", learning).await;
    let mut events = world.hub.subscribe();
    let agent = world.dispatch("one").await;
    let wait = async {
        loop {
            let event = events.recv().await.unwrap();
            if let AnyEvent::Learning(Event::ReviewFinished { agent }) = &event.1 {
                return agent.clone();
            }
        }
    };
    let reviewed = tokio::time::timeout(support::LIMIT, wait).await.unwrap();
    assert_eq!(reviewed, agent.id);
    assert!(world.state().learning.entries.is_empty());
    assert!(world.state().learning.active_tasks.is_empty());
}

#[tokio::test]
async fn a_review_cut_by_a_restart_runs_again() {
    let (first, service) = world(REVIEW, |state| {
        learning(state);
        state.settings.chief.self_learning.enabled = false;
    })
    .await;
    let agent = first.dispatch("one").await;
    first.agent(&agent.id, Status::Done).await;
    let id = agent.id.clone();
    service.stop().await;
    drop(service);
    let second = first
        .restart(|state| {
            learning(state);
            state.learning.active_tasks.push(id);
        })
        .await;
    let service = Service::with_options(second.ctx(), options());
    service.start().await.unwrap();
    second
        .until("the review to run again", |state| {
            (state.learning.entries.len() == 2).then_some(())
        })
        .await;
}
