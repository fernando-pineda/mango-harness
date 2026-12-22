use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use mh_client::{Client, Config};
use mh_i18n::Lang;
use mh_protocol::envelope::ClientKind;
use mh_protocol::{Command, settings};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let usage = "usage: watch <label> <seconds> [--revoke <device>] [project-to-add]...";
    let label = args.next().ok_or(usage)?;
    let seconds = args.next().ok_or(usage)?.parse()?;

    let (wake, woken) = mpsc::channel();
    let waker = Arc::new(move || {
        let _ = wake.send(());
    });
    let mut client = Client::connect(Config::load(ClientKind::Cli)?, waker);
    let mut args = args.peekable();
    if args.next_if_eq("--revoke").is_some() {
        let id = args.next().ok_or(usage)?;
        client.send(Command::Settings(settings::Command::RevokeDevice { id }));
    }
    for id in args {
        client.send(Command::Settings(settings::Command::UpsertProject(
            settings::Project {
                name: id.clone(),
                path: format!("~/code/{id}"),
                id,
                ..settings::Project::default()
            },
        )));
    }

    let started = Instant::now();
    let deadline = started + Duration::from_secs(seconds);
    let mut online = false;
    while woken
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .is_ok()
    {
        let at = started.elapsed().as_millis();
        for event in client.poll() {
            println!("[{label} {at:>5} ms] {}", serde_json::to_string(&event)?);
        }
        for failure in client.take_failures() {
            println!(
                "[{label} {at:>5} ms] failed: {}",
                failure.problem.text(Lang::En)
            );
        }
        if client.online() != online {
            online = client.online();
            println!("[{label} {at:>5} ms] online: {online}");
        }
    }
    let projects = &client.state().settings.projects;
    let ids: Vec<_> = projects.iter().map(|p| p.id.as_str()).collect();
    println!("[{label}] final projects: {ids:?}");
    Ok(())
}
