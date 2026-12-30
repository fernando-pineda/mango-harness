mod support;

use std::time::Duration;

use mh_core::{Domain, Hub};
use mh_curator::{ChatConfig, Service};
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

#[tokio::test]
async fn main_chat_saves_scoped_and_global_lessons_and_skips_history_after_restart() {
    let chat_review = r#"{"memories":[{"folder":"shield","category":"decision","text":"Keep RLS strict in #shield"}],
"wiki":[{"folder":"global","category":"lesson","text":"Write PR descriptions in English"}]}"#;
    let first = World::with("resume", options(), learning).await;
    std::fs::write(first.dir.path().join("fake/review"), chat_review).unwrap();
    let config = ChatConfig {
        message_threshold: 4,
        idle_timeout: Duration::from_secs(600),
    };
    let service = Service::with_chat_config(first.ctx(), options(), config);
    service.start().await.unwrap();

    first.ask("For #shield keep RLS strict").await;
    first.ask("Always write PR descriptions in English").await;

    let entries = first
        .until("main chat learning entries", |state| {
            (state.learning.entries.len() == 2 && state.learning.active_tasks.is_empty())
                .then(|| state.learning.entries.clone())
        })
        .await;
    assert_eq!(entries[0].store, Store::Memorias);
    assert_eq!(entries[0].folder, "shield");
    assert_eq!(entries[0].agent.as_deref(), Some("chief"));
    assert_eq!(entries[1].store, Store::Wiki);
    assert_eq!(entries[1].folder, "global");
    assert_eq!(entries[1].agent.as_deref(), Some("chief"));

    let prompts = first.prompts();
    let chat_prompt = prompts
        .iter()
        .find(|p| p.contains("Review one segment of the main chat"))
        .expect("expected a main-chat review prompt");
    assert!(
        chat_prompt.contains("Detected scope: shield"),
        "{chat_prompt}"
    );

    let cursor_json: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(first.data().join("learning/main-chat-cursor.json")).unwrap(),
    )
    .unwrap();
    assert!(cursor_json["last_id"].is_string(), "{cursor_json}");
    assert!(
        first
            .data()
            .join("learning/shield/memorias")
            .join(format!("{}.md", entries[0].id))
            .is_file()
    );
    assert!(
        first
            .data()
            .join("learning/global/wiki")
            .join(format!("{}.md", entries[1].id))
            .is_file()
    );

    service.stop().await;
    drop(service);

    let second = first
        .restart(|state| {
            learning(state);
            state.learning.active_tasks.push("chief".to_owned());
        })
        .await;
    std::fs::write(second.dir.path().join("fake/review"), chat_review).unwrap();
    let service = Service::with_chat_config(
        second.ctx(),
        options(),
        ChatConfig {
            message_threshold: 2,
            idle_timeout: Duration::from_millis(50),
        },
    );
    service.start().await.unwrap();

    second
        .until("stale chief indicator cleared", |state| {
            state.learning.active_tasks.is_empty().then_some(())
        })
        .await;
    let prompts_before = second.prompts().len();
    second.ask("New turn after restart").await;
    let prompt = second
        .until("review for new turn only", |_| {
            let prompts = second.prompts();
            prompts[prompts_before..]
                .iter()
                .find(|p| p.contains("Review one segment of the main chat"))
                .cloned()
        })
        .await;
    assert!(prompt.contains("New turn after restart"), "{prompt}");
    assert!(!prompt.contains("For #shield keep RLS strict"), "{prompt}");

    service.stop().await;
}

#[tokio::test]
async fn main_chat_idle_trigger_fires_after_exchange_settles() {
    let chat_review =
        r#"{"memories":[{"category":"decision","text":"Use English for commits"}],"wiki":[]}"#;
    let world = World::with("resume", options(), learning).await;
    std::fs::write(world.dir.path().join("fake/review"), chat_review).unwrap();
    let service = Service::with_chat_config(
        world.ctx(),
        options(),
        ChatConfig {
            message_threshold: 12,
            idle_timeout: Duration::from_millis(120),
        },
    );
    service.start().await.unwrap();

    world.ask("Use English for commits").await;
    let entries = world
        .until("idle main chat entry", |state| {
            (state.learning.entries.len() == 1 && state.learning.active_tasks.is_empty())
                .then(|| state.learning.entries.clone())
        })
        .await;
    assert_eq!(entries[0].store, Store::Memorias);
    assert_eq!(entries[0].folder, "global");
    assert_eq!(entries[0].text, "Use English for commits");

    service.stop().await;
}

#[tokio::test]
async fn global_learning_toggle_governs_bot_child_reviews_exclusively() {
    use std::sync::{Arc, Mutex};

    use mh_curator::BotCommandSink;
    use mh_protocol::agents::{self, Agent, AgentAvatar, BotConfig};

    let bot = Agent {
        id: "bot-sol".into(),
        name: "Sol".into(),
        folder: "shield".into(),
        provider: "google".into(),
        model: Some("gemini-3-flash".into()),
        effort: None,
        task: "Growth".into(),
        status: Status::Done,
        started_at: 0,
        finished_at: None,
        progress: None,
        output: String::new(),
        answer: String::new(),
        approved: false,
        parent: None,
        avatar: AgentAvatar {
            shape: "tito".into(),
            color: "#f2a18f".into(),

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
        bot: Some(BotConfig {
            self_learning: true,
            ..BotConfig::default()
        }),

        activity_rev: 0,
        thinking_count: 0,
        tool_count: 0,
    };

    // 1. Global self-learning OFF blocks review even when legacy bot.self_learning is true.
    let world = World::with("resume", options(), |state| {
        learning(state);
        state.settings.chief.self_learning.enabled = false;
        state.agents.agents.push(bot.clone());
    })
    .await;
    std::fs::write(world.dir.path().join("fake/review"), REVIEW).unwrap();

    let captured = Arc::new(Mutex::new(Vec::new()));
    let sink_captured = captured.clone();
    let sink: BotCommandSink = Arc::new(move |cmd| {
        sink_captured.lock().unwrap().push(cmd);
        Box::pin(async { Ok(()) })
    });
    let service = Service::with_bot_sink(world.ctx(), options(), sink);
    service.start().await.unwrap();

    let mut events = world.hub.subscribe();
    world
        .agents(agents::Command::Dispatch {
            project: "#shield".to_owned(),
            task: "child while global off".to_owned(),
            provider: None,
            model: None,
            effort: None,
            agent_profile: None,
            parent: Some("bot-sol".to_owned()),

            avatar: None,
            name: None,
        })
        .await
        .unwrap();
    let first_child = world
        .state()
        .agents
        .agents
        .iter()
        .find(|a| a.parent.as_deref() == Some("bot-sol"))
        .unwrap()
        .clone();
    world.agent(&first_child.id, Status::Done).await;
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(
        captured.lock().unwrap().is_empty(),
        "global OFF must block bot child review even if legacy bot.self_learning=true"
    );

    // 2. Flip global self-learning ON and set legacy bot.self_learning = false:
    //    child tasks MUST still be reviewed and persisted to the bot.
    let mut updated_bot = bot;
    updated_bot.bot.as_mut().unwrap().self_learning = false;
    world
        .hub
        .emit(AnyEvent::Agents(agents::Event::AgentUpserted(Box::new(
            updated_bot,
        ))));
    let mut chief = world.state().settings.chief;
    chief.self_learning.enabled = true;
    world
        .hub
        .emit(AnyEvent::Settings(SettingsEvent::Chief(chief)));

    world
        .agents(agents::Command::Dispatch {
            project: "#shield".to_owned(),
            task: "child while global on".to_owned(),
            provider: None,
            model: None,
            effort: None,
            agent_profile: None,
            parent: Some("bot-sol".to_owned()),

            avatar: None,
            name: None,
        })
        .await
        .unwrap();
    let second_child = world
        .state()
        .agents
        .agents
        .iter()
        .find(|a| a.parent.as_deref() == Some("bot-sol") && a.id != first_child.id)
        .unwrap()
        .clone();
    world.agent(&second_child.id, Status::Done).await;

    world
        .until("bot sink entries after global enabled", |_| {
            let cmds = captured.lock().unwrap();
            (cmds.len() == 2).then_some(())
        })
        .await;

    let mut started = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let AnyEvent::Learning(Event::ReviewStarted { agent, .. }) = &event.1 {
            started.push(agent.clone());
        }
    }
    assert_eq!(started, [second_child.id]);
    {
        let cmds = captured.lock().unwrap();
        assert!(matches!(
            &cmds[0],
            agents::Command::UpsertBotMemory { bot, .. } if bot == "bot-sol"
        ));
        assert!(matches!(
            &cmds[1],
            agents::Command::UpsertBotWiki { bot, .. } if bot == "bot-sol"
        ));
    }

    service.stop().await;
}
