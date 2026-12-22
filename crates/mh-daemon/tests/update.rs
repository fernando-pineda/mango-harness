mod common;

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::Mutex;
use std::time::Duration;

use common::*;
use mh_client::update::Updater;
use mh_daemon::{Config, Daemon, Exit, UpdateConfig};
use mh_protocol::envelope::{self, ClientKind};
use mh_protocol::{ClientMsg, Command, Event, chat, connectors, settings};
use mh_update::{APP, SecretKey, Source, bundle};

struct Bench {
    dir: tempfile::TempDir,
    key: SecretKey,
}

impl Bench {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            key: SecretKey::generate().unwrap(),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn token(&self) -> String {
        token(self.dir.path())
    }

    fn publish(&self, build: &str, release: u64, says: &str) {
        self.publish_with(&self.key, build, release, says);
    }

    fn publish_with(&self, key: &SecretKey, build: &str, release: u64, says: &str) {
        let tree = self.path(build);
        let daemon = format!("#!/bin/sh\n[ \"$1\" = check ] && echo {says}\n");
        executable(&tree.join("bin/mango-harnessd"), &daemon);
        executable(&tree.join("bin/mango-harness"), &format!("desktop {build}"));
        let app = tree.join(APP).join("Contents/MacOS/mango-harness");
        executable(&app, &format!("app {build}"));
        let trees = [(mh_update::platform(), tree)];
        bundle::write(&self.path("feed"), build, release, &trees, key).unwrap();
    }

    fn config(&self, build: &str) -> Config {
        Config {
            build: build.into(),
            update: Some(UpdateConfig {
                feed: Source::Folder(self.path("feed")),
                key: self.key.public(),
                every: Duration::from_millis(5),
                trial: Duration::from_millis(5),
                quiet: Duration::from_millis(5),
                check_args: Vec::new(),
            }),
            ..config(self.dir.path())
        }
    }

    fn updater(&self, build: &str) -> mh_daemon::Updater {
        let update = self.config(build).update.unwrap();
        mh_daemon::Updater::new(update, &self.path("data"), build)
    }

    fn release(&self, build: &str) -> PathBuf {
        self.path("data/releases").join(build)
    }

    async fn updated_daemon(&self) -> Daemon {
        self.publish("b2", 2, "b2");
        let daemon = Daemon::start(self.config("b1")).await.unwrap();
        assert!(matches!(daemon.wait().await.unwrap(), Exit::Restart(_)));
        Daemon::start(self.config("b2")).await.unwrap()
    }

    fn desktop(&self, daemon: &Daemon, exe: &Path, build: &str) -> Device {
        let mut config =
            mh_client::Config::new(endpoint(daemon.addr(), &self.token()), ClientKind::Desktop);
        config.build = build.into();
        config.updater = Some(Updater {
            key: self.key.public(),
            exe: exe.into(),
            relaunch,
        });
        config.outbox = Some(self.path("outbox"));
        Device::with_config(config)
    }
}

fn executable(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_release_waits_for_the_chief_and_then_restarts_the_daemon() {
    let bench = Bench::new();
    let daemon = Daemon::start(bench.config("b1")).await.unwrap();
    let mut phone = Wire::phone("phone", &bench.token(), daemon.addr()).await;
    let (_, mut state) = phone.snapshot().await;
    phone.command(1, say("hola")).await;
    phone.reply(&mut state).await;
    phone.until_idle(&mut state).await;
    drop(phone);
    let hub = daemon.hub();
    hub.emit(Event::Chat(chat::Event::ChiefBusy(true)));
    bench.publish("b2", 2, "b2");
    until("the release is downloaded", || bench.release("b2").exists()).await;
    hub.emit(Event::Chat(chat::Event::MessageRemoved { id: "x".into() }));
    let current = bench.path("data/current");
    assert!(!current.exists());

    let mut phone = Wire::phone("phone", &bench.token(), daemon.addr()).await;
    phone.snapshot().await;
    phone.send(&ClientMsg::SetActive { active: true }).await;
    until("the phone is in use", || {
        hub.presence().iter().any(|p| p.active)
    })
    .await;
    hub.emit(Event::Chat(chat::Event::ChiefBusy(false)));
    for id in 2..=20 {
        phone.command(id, add_project("kinal-web")).await;
        assert_eq!(phone.reply(&mut state).await, Some(id));
    }
    assert!(!current.exists());

    drop(hub);
    phone.send(&ClientMsg::SetActive { active: false }).await;
    drop(phone);
    let exe = current.join("bin/mango-harnessd");
    assert_eq!(daemon.wait().await.unwrap(), Exit::Restart(exe.clone()));
    assert_eq!(
        exe.canonicalize().unwrap(),
        bench
            .release("b2")
            .join("bin/mango-harnessd")
            .canonicalize()
            .unwrap()
    );

    let daemon = Daemon::start(bench.config("b2")).await.unwrap();
    bench.publish("b1", 1, "b1");
    bench.publish("b3", 3, "b3");
    assert!(matches!(daemon.wait().await.unwrap(), Exit::Restart(_)));
    assert!(bench.release("b3").exists());
    assert!(!bench.release("b1").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_release_never_replaces_the_running_one() {
    let bench = Bench::new();
    let stranger = SecretKey::generate().unwrap();
    bench.publish_with(&stranger, "b2", 2, "b2");
    let error = bench.updater("b1").install().await.unwrap_err();
    assert!(error.to_string().contains("signature"), "{error}");
    assert!(!bench.path("data").exists());

    fs::create_dir_all(bench.path("data")).unwrap();
    for (build, release, says) in [("b3", 3, "b9"), ("b4", 4, "; exit 1")] {
        bench.publish(build, release, says);
        let error = bench.updater("b1").install().await.unwrap_err();
        assert!(error.to_string().contains("refused"), "{error}");
        assert!(!bench.path("data/current").exists());
    }

    bench.publish("b5", 5, "b5");
    bench.updater("b1").install().await.unwrap();
    assert!(bench.path("data/current/bin/mango-harnessd").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_release_that_cannot_stay_up_gives_way_to_the_previous_one() {
    let bench = Bench::new();
    let current = || fs::read_link(bench.path("data/current")).unwrap();
    bench.publish("b1", 1, "b1");
    bench.updater("dev").install().await.unwrap();
    let daemon = Daemon::start(bench.config("b1")).await.unwrap();
    bench.publish("b2", 2, "b2");
    assert!(matches!(daemon.wait().await.unwrap(), Exit::Restart(_)));

    let broken = bench.updater("b2");
    for _ in 0..3 {
        assert_eq!(broken.leave_broken_release().await.unwrap(), None);
    }
    assert!(broken.leave_broken_release().await.unwrap().is_some());
    assert!(current().ends_with("b1"));

    bench.updater("b1").install().await.unwrap();
    assert!(current().ends_with("b1"));
    bench.publish("b2", 3, "b2");
    bench.updater("b1").install().await.unwrap();
    assert!(current().ends_with("b2"));
}

#[tokio::test(flavor = "multi_thread")]
async fn updates_go_on_after_a_damaged_or_replaced_key() {
    let bench = Bench::new();
    bench.publish("b1", 1, "b1");
    bench.updater("dev").install().await.unwrap();
    fs::write(bench.release("b1").join("feed/bundle.json"), "").unwrap();
    bench.updater("b1").install().await.unwrap();
    bench.publish("b2", 2, "b2");
    bench.updater("b1").install().await.unwrap();

    let rotated = Bench {
        dir: bench.dir,
        key: SecretKey::generate().unwrap(),
    };
    rotated.publish("b3", 3, "b3");
    rotated.updater("b2").install().await.unwrap();
    let current = fs::read_link(rotated.path("data/current")).unwrap();
    assert!(current.ends_with("b3"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_switch_that_fails_is_tried_again() {
    let bench = Bench::new();
    let blocked = bench.path("data/current");
    fs::create_dir_all(&blocked).unwrap();
    bench.publish("b2", 2, "b2");
    let daemon = Daemon::start(bench.config("b1")).await.unwrap();
    until("the switch was tried", || {
        bench.release("b2").join("starts-on-trial").exists()
    })
    .await;
    fs::remove_dir(&blocked).unwrap();
    assert!(matches!(daemon.wait().await.unwrap(), Exit::Restart(_)));
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_token_opens_the_release() {
    let bench = Bench::new();
    bench.publish("b1", 1, "b1");
    bench.updater("dev").install().await.unwrap();
    let daemon = Daemon::start(bench.config("b1")).await.unwrap();
    let owner = bench.token();
    for (token, expected) in [(None, 401), (Some("guess"), 401), (Some(&*owner), 200)] {
        let path = "/v1/update/bundle.json";
        let (status, _) = http(daemon.addr(), "GET", path, token, "").await;
        assert_eq!(status, expected, "{token:?}");
    }
    daemon.stop().await.unwrap();
}

static RELAUNCHES: Mutex<Vec<(PathBuf, String, bool)>> = Mutex::new(Vec::new());

fn relaunch(exe: &Path, build: &str, in_use: bool) -> io::Error {
    let call = (exe.to_path_buf(), build.to_string(), in_use);
    RELAUNCHES.lock().unwrap().push(call);
    io::ErrorKind::Unsupported.into()
}

async fn relaunched(exe: &Path) -> (String, bool) {
    let call = || {
        let calls = RELAUNCHES.lock().unwrap();
        let (_, build, in_use) = calls.iter().find(|(path, ..)| path == exe)?;
        Some((build.clone(), *in_use))
    };
    until("the desktop starts again", || call().is_some()).await;
    call().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_nobody_uses_replaces_its_whole_folder() {
    let bench = Bench::new();
    let daemon = bench.updated_daemon().await;
    let exe = bench.path("Mine.app/Contents/MacOS/mango-harness");
    executable(&exe, "app b1");
    let old = bench.path("Mine.app/Contents/old");
    fs::write(&old, "").unwrap();

    let desktop = bench.desktop(&daemon, &exe, "b1");
    assert_eq!(relaunched(&exe).await, ("b2".into(), false));
    assert_eq!(fs::read_to_string(&exe).unwrap(), "app b2");
    assert!(!old.exists());
    drop(desktop);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_old_desktop_replaces_itself_before_it_syncs() {
    let bench = Bench::new();
    let daemon = bench.updated_daemon().await;
    let exe = bench.path("app/mango-harness");
    executable(&exe, "desktop b1");
    let desktop = |build: &str| bench.desktop(&daemon, &exe, build);
    let mut old = desktop("b1");
    old.client.set_active(true);
    let queued = settings::Command::UpsertProject(project("while-updating"));
    old.client.send(Command::Settings(queued.clone()));
    let message = say("hola");
    old.client.send(message.clone());
    for secret in [
        connectors::Command::Connect {
            server: "github".into(),
            credentials: connectors::Credentials {
                token: Some("marker-secret".into()),
                ..Default::default()
            },
        },
        connectors::Command::AddServer {
            name: None,
            target: "https://mcp.example.com/mcp?key=marker-secret".into(),
            credentials: Default::default(),
        },
        connectors::Command::CompleteAuthorization {
            callback_url: "http://localhost:8080/oauth/callback?code=marker-secret".into(),
        },
    ] {
        old.client.send(Command::Connectors(secret));
    }
    assert_eq!(relaunched(&exe).await, ("b2".into(), true));
    assert_eq!(fs::read_to_string(&exe).unwrap(), "desktop b2");
    assert!(daemon.hub().snapshot().settings.projects.is_empty());
    drop(old);
    for saved in fs::read_dir(bench.path("outbox")).unwrap() {
        let saved = fs::read_to_string(saved.unwrap().path()).unwrap();
        assert!(!saved.contains("marker-secret"), "{saved}");
    }

    let mut new = desktop("b2");
    assert_eq!(project_ids(new.client.state()), ["while-updating"]);
    assert_eq!(new.client.queued().collect::<Vec<_>>(), [&message]);
    new.wait_until_confirmed(&Event::Settings(queued.event()));
    drop(new);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_binary_checks_the_data_while_the_old_one_runs() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let data = dir.path().join("data");
    fs::write(
        dir.path().join("daemon.toml"),
        format!("data_dir = {data:?}"),
    )
    .unwrap();
    let check = || {
        Process::new(env!("CARGO_BIN_EXE_mango-harnessd"))
            .args(["check", "--config", "daemon.toml"])
            .current_dir(dir.path())
            .env("HOME", dir.path())
            .output()
            .unwrap()
    };
    let healthy = check();
    assert!(healthy.status.success());
    assert_eq!(
        String::from_utf8(healthy.stdout).unwrap().trim(),
        envelope::BUILD
    );
    daemon.stop().await.unwrap();

    fs::write(data.join("workspace.sqlite3"), "not a database at all").unwrap();
    assert!(!check().status.success());
}
