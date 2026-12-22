mod support;

use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use mh_core::Hub;
use mh_protocol::agents::Status;
use mh_protocol::{Event, settings};
use serde_json::{Value, json};
use support::{NO_CLAUDE, World, options};

const MODEL: &str = "claude-opus-5-6";
const FAKE: &str = env!("CARGO_BIN_EXE_mh-fake-agent");
const EXECUTABLE: &str = "CLAUDE_CODE_EXECUTABLE";

struct Machine(tempfile::TempDir);

impl Machine {
    fn new() -> Self {
        let machine = Self(tempfile::tempdir().unwrap());
        let path = std::env::var_os("PATH").unwrap();
        for tool in ["git", "ps"] {
            let mut found = std::env::split_paths(&path).map(|dir| dir.join(tool));
            let program = found.find(|program| program.is_file()).unwrap();
            symlink(program, machine.0.path().join(tool)).unwrap();
        }
        machine
    }

    fn installs(self, version: &str) -> Self {
        let program = self.0.path().join("claude");
        symlink(FAKE, &program).unwrap();
        std::fs::write(program.with_extension("version"), version).unwrap();
        self
    }

    fn wraps(self) -> Self {
        let program = self.0.path().join("claude");
        std::fs::write(&program, "#!/bin/sh\necho '9.0.0 (Claude Code)'\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        self
    }

    fn cli(&self) -> Value {
        json!(self.0.path().join("claude"))
    }

    async fn world(&self, provider: &str, chosen: Option<&str>) -> World {
        let mut options = options();
        let env = options.env.get_or_insert_default();
        env.retain(|(key, _)| key != EXECUTABLE);
        env.extend(chosen.map(|cli| (EXECUTABLE.to_owned(), cli.to_owned())));
        env.push(("PATH".to_owned(), self.0.path().display().to_string()));
        World::with("resume", options, |state| {
            let mut configs = state.settings.providers.iter_mut();
            let anthropic = configs.next().unwrap();
            let adapter = anthropic.command.split('\'').nth(1).unwrap();
            std::fs::write(Path::new(adapter).with_extension("version"), "2.1.353").unwrap();
            anthropic.default_model = MODEL.to_owned();
            configs.next().unwrap().default_model = "fake-small".to_owned();
            state.settings.chief.provider = provider.to_owned();
        })
        .await
    }
}

fn started_with(world: &World) -> Vec<(Value, Value)> {
    let opened = world.requests("rules").into_iter();
    opened
        .map(|rules| (rules["claude"].clone(), rules["custom_model"].clone()))
        .collect()
}

#[tokio::test]
async fn the_chief_and_the_agents_run_the_installed_claude_with_the_chosen_model() {
    for version in ["2.1.353", "2.1.354"] {
        let machine = Machine::new().installs(version);
        let world = machine.world("anthropic", None).await;
        assert_eq!(world.ask("hola").await.error, None);
        let agent = world.dispatch("hola").await;
        world.agent(&agent.id, Status::Done).await;
        let expected = (machine.cli(), json!(MODEL));
        assert_eq!(started_with(&world), [expected.clone(), expected]);
    }
}

#[tokio::test]
async fn an_older_missing_or_wrapped_claude_leaves_the_shipped_one() {
    let new = Machine::new;
    let machines = [
        new().installs("2.1.99"),
        new().installs("broken"),
        new(),
        new().wraps(),
    ];
    for machine in machines {
        let world = machine.world("anthropic", None).await;
        assert_eq!(world.ask("hola").await.error, None);
        assert_eq!(started_with(&world), [(Value::Null, json!(MODEL))]);
    }
}

#[tokio::test]
async fn the_claude_that_the_owner_chose_stays() {
    let machine = Machine::new().installs("2.1.354");
    let world = machine.world("anthropic", Some(NO_CLAUDE)).await;
    assert_eq!(world.ask("hola").await.error, None);
    assert_eq!(started_with(&world), [(json!(NO_CLAUDE), json!(MODEL))]);
}

#[tokio::test]
async fn an_agent_keeps_the_model_it_started_with() {
    let machine = Machine::new().installs("2.1.354");
    let world = machine.world("anthropic", None).await;
    let agent = world.dispatch("!wait").await;
    world.asked("session/prompt").await;
    let mut config = world.state().settings.providers.remove(0);
    config.default_model = "opus".to_owned();
    let changed = settings::Event::Provider(config);
    world.hub.emit(Event::Settings(changed));
    let world = world.restart(|_| {}).await;
    world.agent(&agent.id, Status::Done).await;
    let expected = (machine.cli(), json!(MODEL));
    assert_eq!(started_with(&world), [expected.clone(), expected]);
}

#[tokio::test]
async fn another_provider_gets_nothing_of_claude() {
    let machine = Machine::new().installs("2.1.354");
    let world = machine.world("google", None).await;
    assert_eq!(world.ask("hola").await.error, None);
    assert_eq!(started_with(&world), [(Value::Null, Value::Null)]);
}
