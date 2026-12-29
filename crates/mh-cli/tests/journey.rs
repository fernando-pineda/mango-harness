#[path = "../../mh-daemon/tests/common/mod.rs"]
mod common;

use std::net::SocketAddr;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::Arc;

use common::{Device, config, http, token};
use mh_client::{Client, Endpoint, Pairing};
use mh_core::Hub;
use mh_daemon::{Config, Daemon};
use mh_protocol::agents::{Agent, Command, Inspector, Status};
use mh_protocol::envelope::{BUILD, ClientKind};
use mh_protocol::journeys;
use mh_protocol::settings::{Event, Project, ProviderConfig};
use mh_protocol::{Command as AnyCommand, Event as AnyEvent};
use serde_json::{Value, json};

const MH: &str = env!("CARGO_BIN_EXE_mh");
const PNG: &[u8] =
    b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\
\0\0\0\rIDATx\xdac\x64\xf8\xcf\x50\x0f\0\x03\x86\x01\x80\x5a\x34\x7d\x6b\0\0\0\0IEND\xaeB\x60\x82";

struct Office {
    daemon: Daemon,
    addr: SocketAddr,
    env: Vec<(String, String)>,
    dir: tempfile::TempDir,
}

impl Office {
    async fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = std::env::var("PATH").unwrap();
        let tools = Path::new(MH).parent().unwrap().display();
        let env = vec![
            ("PATH".to_owned(), format!("{tools}:{path}")),
            (
                "CLAUDE_CODE_EXECUTABLE".to_owned(),
                "/no/real/claude/in/tests".to_owned(),
            ),
            ("HOME".to_owned(), dir.path().display().to_string()),
        ];
        let mut config = Config {
            build: BUILD.to_owned(),
            ..config(dir.path())
        };
        config.runtime.env = Some(env.clone());
        config.runtime.usage_every = None;
        let daemon = Daemon::start(config).await.unwrap();
        let office = Self {
            addr: daemon.addr(),
            dir,
            daemon,
            env,
        };
        office.furnish();
        office
    }

    fn furnish(&self) {
        let [bin, fake, shop] = ["bin", "fake", "shop"].map(|name| self.path(name));
        for dir in [&bin, &fake, &shop] {
            std::fs::create_dir(dir).unwrap();
        }
        let provider = bin.join("claude-agent-acp");
        symlink(env!("CARGO_BIN_EXE_mh-cli-fake-agent"), &provider).unwrap();
        std::fs::write(fake.join("forbidden"), token(self.dir.path())).unwrap();
        std::fs::write(shop.join("policy.sql"), "using (true);\n").unwrap();
        for args in [
            &["init", "--quiet"][..],
            &["add", "."],
            &["commit", "--quiet", "-m", "first"],
        ] {
            let mut git = std::process::Command::new("git");
            git.args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]);
            assert!(
                git.args(args)
                    .current_dir(&shop)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let hub = self.hub();
        let mut chief = hub.snapshot().settings.chief;
        chief.provider = "anthropic".to_owned();
        for event in [
            Event::Chief(chief),
            Event::Provider(ProviderConfig {
                id: "anthropic".to_owned(),
                enabled: true,
                command: format!("'{}' acp '{}' resume", provider.display(), fake.display()),
                default_model: String::new(),
                default_effort: String::new(),
            }),
            Event::ProjectUpserted(Project {
                id: "shop".to_owned(),
                name: "Shop".to_owned(),
                path: shop.display().to_string(),
                instructions: String::new(),
            }),
        ] {
            hub.emit(AnyEvent::Settings(event));
        }
    }

    fn hub(&self) -> Arc<dyn Hub> {
        self.daemon.hub()
    }

    fn owner(&self) -> Endpoint {
        common::endpoint(self.addr, &token(self.dir.path()))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn mh(&self, agent: &str, args: &[&str]) -> Output {
        let token = self.hub().issue_agent_token(agent).unwrap();
        std::process::Command::new(MH)
            .args(args)
            .env_clear()
            .envs(self.env.iter().cloned())
            .env("MH_AGENT", agent)
            .env("MANGO_HARNESS_TOKEN", token)
            .env("MANGO_HARNESS_URL", format!("http://{}", self.addr))
            .output()
            .unwrap()
    }

    fn draw(&self, capture: &str, status: &str) -> PathBuf {
        let folder = self.path("flow");
        std::fs::create_dir_all(folder.join("shots")).unwrap();
        std::fs::write(folder.join("shots").join(capture), PNG).unwrap();
        let shot = format!("shots/{capture}");
        let journey = json!({
            "title": "Sign in",
            "platform": "mobile",
            "status": status,
            "nodes": [{ "id": "form", "title": "Form", "screen": "form" }],
            "screens": { "form": { "dark": shot, "light": shot } },
        });
        let file = folder.join("journey.json");
        std::fs::write(&file, journey.to_string()).unwrap();
        file
    }

    async fn pair(&self, desktop: &mut Device) -> Device {
        desktop.client.request_pairing();
        desktop.wait_until("the link arrives", |c| {
            matches!(c.pairing(), Pairing::Ready { .. })
        });
        let Pairing::Ready { link, .. } = desktop.client.pairing() else {
            unreachable!()
        };
        let code = link.rsplit('=').next().unwrap();
        let body = json!({ "code": code, "name": "iPhone" }).to_string();
        let (_, paired) = http(self.addr, "POST", "/v1/pair", None, &body).await;
        let paired: Value = serde_json::from_str(&paired).unwrap();
        let token = paired["token"].as_str().unwrap().to_owned();
        let url = format!("http://{}", self.addr);
        connect(Endpoint { url, token }, ClientKind::Mobile)
    }
}

fn connect(endpoint: Endpoint, kind: ClientKind) -> Device {
    Device::with_config(mh_client::Config::new(endpoint, kind))
}

fn agent(client: &Client) -> Option<&Agent> {
    client.state().agents.agents.first()
}

fn said(output: &[u8]) -> String {
    String::from_utf8(output.to_vec()).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_owner_asks_on_the_desktop_and_approves_on_the_phone() {
    let office = Office::open().await;
    let mut desktop = connect(office.owner(), ClientKind::Desktop);
    let mut phone = office.pair(&mut desktop).await;
    phone.wait_until("the phone is online", |c| c.online());

    let task = office.path("task");
    std::fs::write(
        &task,
        "Protect the orders\n\
         !run echo 'using (owner_id = auth.uid());' > policy.sql\n\
         !run mh gate 'Orders policy' --summary 'Only the buyer reads them' --path policy.sql",
    )
    .unwrap();
    desktop.client.send(common::say(&format!(
        "Protect the orders in #shop\n!run mh dispatch '#shop' \"$(cat '{}')\"",
        task.display()
    )));
    let waits = |c: &Client| agent(c).is_some_and(|a| a.status == Status::Gate);
    for device in [&mut desktop, &mut phone] {
        device.wait_until("the gate opens", waits);
    }
    let asked = agent(&phone.client).unwrap().clone();
    assert_eq!(asked.folder, "shop");
    let Some(Inspector::Gate(gate)) = &asked.inspector else {
        panic!("no gate: {asked:?}");
    };
    assert_eq!(gate.title, "Orders policy");
    let [file] = &gate.files[..] else {
        panic!("not one file: {gate:?}");
    };
    assert_eq!(
        (file.path.as_str(), file.additions, file.deletions),
        ("policy.sql", 1, 1)
    );
    phone.wait_until("the chat shows who works on it", |c| {
        let messages = &c.state().chat.messages;
        messages.iter().any(|m| m.routed == [asked.id.clone()])
    });

    let gate = asked.gate_id();
    let stale_approve = ["approve", &asked.name, "--gate", "stale-gate"];
    let stale = office.mh("chief", &stale_approve);
    assert!(!stale.status.success());
    let reason = said(&stale.stderr);
    assert!(reason.contains("not for the gate"), "{reason}");
    assert!(waits(&desktop.client));

    phone.client.send(AnyCommand::Agents(Command::ApproveGate {
        agent: asked.id.clone(),
        gate,
    }));
    for device in [&mut desktop, &mut phone] {
        device.wait_until("the agent finishes", |c| {
            agent(c).is_some_and(|a| a.status == Status::Done)
        });
    }
    let messages = &desktop.client.state().chat.messages;
    assert!(messages.iter().all(|m| m.error.is_none()), "{messages:?}");
    drop((desktop, phone));
    office.daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_publishes_a_journey_and_reads_the_daemons_refusals() {
    let office = Office::open().await;
    let folder = office.path("flow");
    let file = folder.join("journey.json");
    let write = |status: &str| office.draw("sign in.png", status);
    write("review");
    let args = ["journey", "publish", "sign-in", file.to_str().unwrap()];
    let published = office.mh("tito", &args);
    assert_eq!(
        said(&published.stdout),
        "Published \"Sign in\". Screens: 1. The owner reviews it in Journeys.\n",
        "{published:?}"
    );
    let stored = || office.hub().snapshot().journeys.journeys;
    assert_eq!(stored()[0].published_by.as_deref(), Some("tito"));

    // Another agent can replace the journey and publish any valid status without permission blocks.
    assert!(office.mh("nico", &args).status.success());
    write("approved");
    assert!(office.mh("tito", &args).status.success());

    // Data integrity checks (invalid id, missing capture) still return clean errors.
    let refusal = |agent: &str| said(&office.mh(agent, &args).stderr);
    let odd = ["journey", "publish", "sign-in#2", file.to_str().unwrap()];
    assert_eq!(
        said(&office.mh("tito", &odd).stderr),
        "Error: a journey id has only lowercase letters, digits and hyphens, up to 64\n"
    );
    std::fs::remove_file(folder.join("shots/sign in.png")).unwrap();
    assert!(refusal("tito").starts_with("Error: cannot read the capture"));
    assert_eq!(stored().len(), 1);
    office.daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_owner_comments_on_the_phone_and_the_agent_answers_there() {
    let office = Office::open().await;
    let mut desktop = connect(office.owner(), ClientKind::Desktop);
    let mut phone = office.pair(&mut desktop).await;
    phone.wait_until("the phone is online", |c| c.online());

    let file = office.draw("form.png", "review");
    desktop.client.send(AnyCommand::Agents(Command::Dispatch {
        project: "shop".to_owned(),
        task: format!(
            "Show the form\n!run mh journey publish sign-in '{}'",
            file.display()
        ),
        provider: None,
        model: None,
        effort: None,
        agent_profile: None,
        name: None,
        avatar: None,
        parent: None,
    }));
    phone.wait_until("the journey arrives and the agent ends", |c| {
        let published = !c.state().journeys.journeys.is_empty();
        published && agent(c).is_some_and(|a| a.status == Status::Done)
    });
    phone
        .client
        .send(AnyCommand::Journeys(journeys::Command::AddComment {
            journey: "sign-in".to_owned(),
            screen: "form".to_owned(),
            screens: Vec::new(),
            pin_x: 0.5,
            pin_y: 0.25,
            bulk: false,
            body: "Bigger button\n\
                   !run id=$(mh journey comments sign-in | grep -o 'c-[0-9a-f]\\{16\\}') && \
                   mh journey reply sign-in $id 'Done, 48 px now' && \
                   mh journey resolve sign-in $id"
                .to_owned(),
        }));
    phone.wait_until("the comment is saved before sending", |c| {
        c.state()
            .journeys
            .journeys
            .first()
            .is_some_and(|j| j.pending_owner_updates() == 1)
    });
    phone
        .client
        .send(AnyCommand::Journeys(journeys::Command::SendComments {
            journey: "sign-in".to_owned(),
        }));
    for device in [&mut desktop, &mut phone] {
        device.wait_until("the answer below the comment", |c| {
            let journeys = &c.state().journeys.journeys;
            let comment = journeys.first().and_then(|j| j.comments.first());
            comment.is_some_and(|comment| comment.resolved)
        });
        let state = device.client.state();
        let name = &state.agents.agents[0].name;
        let [answer] = &state.journeys.journeys[0].comments[0].replies[..] else {
            panic!("not one answer: {:?}", state.journeys);
        };
        assert_eq!((&answer.author, answer.by_agent), (name, true));
        assert_eq!(answer.body, "Done, 48 px now");
    }
    drop((desktop, phone));
    office.daemon.stop().await.unwrap();
}
