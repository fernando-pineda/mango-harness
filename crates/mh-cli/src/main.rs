mod args;
mod journey;
mod link;
mod ops;
mod plan;
mod retry;

use std::time::{SystemTime, UNIX_EPOCH};

use clap::Parser;

use args::{Cli, Verb};
use link::Link;
use plan::{Plan, added_connector, deployed, format_connector, plan};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let me = std::env::var("MH_AGENT").ok().filter(|me| !me.is_empty());
    match cli.verb {
        Verb::Session(verb) => {
            println!("{}", ops::run_session(verb, me.as_deref())?);
            return Ok(());
        }
        Verb::Daemon(verb) => {
            println!("{}", ops::run_daemon(verb, me.as_deref())?);
            return Ok(());
        }
        Verb::Media(args::MediaVerb::Inspect { path }) => {
            println!("{}", ops::run_media_inspect(&path, me.as_deref())?);
            return Ok(());
        }
        Verb::Push(verb) => {
            println!("{}", ops::run_push(verb, me.as_deref())?);
            return Ok(());
        }
        other => {
            let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as i64;
            let mut link = Link::open().await?;
            match plan(other, &link.state, me.as_deref(), now)? {
                Plan::Print(text) => println!("{text}"),
                Plan::Publish { id, file } => println!("{}", journey::publish(&id, &file)?),
                Plan::Send { command, done } => {
                    link.run(command).await?;
                    println!("{done}");
                }
                Plan::SendWithAttachments {
                    mut command,
                    files,
                    done,
                } => {
                    let mut uploaded = Vec::with_capacity(files.len());
                    for path in &files {
                        uploaded.push(link.upload_file(path)?);
                    }
                    if let mh_protocol::Command::Agents(
                        mh_protocol::agents::Command::SendMessage { attachments, .. }
                        | mh_protocol::agents::Command::SendGroupMessage { attachments, .. },
                    ) = &mut command
                    {
                        *attachments = uploaded;
                    }
                    link.run(command).await?;
                    println!("{done}");
                }
                Plan::AddConnector {
                    command,
                    name,
                    exposed,
                } => {
                    let before: Vec<_> = link
                        .state
                        .connectors
                        .servers
                        .iter()
                        .map(|s| s.id.clone())
                        .collect();
                    link.run(command).await?;
                    let added = loop {
                        if let Some(server) = added_connector(&link.state, &before, &name) {
                            break server.clone();
                        }
                        link.next().await?;
                    };
                    if !exposed {
                        link.run(mh_protocol::Command::Connectors(
                            mh_protocol::connectors::Command::SetExposed {
                                server: added.id.clone(),
                                exposed: false,
                            },
                        ))
                        .await?;
                    }
                    let current = link
                        .state
                        .connectors
                        .servers
                        .iter()
                        .find(|s| s.id == added.id)
                        .unwrap_or(&added);
                    println!("{}", format_connector(current));
                }
                Plan::Dispatch { command, task } => {
                    let before: Vec<_> = link
                        .state
                        .agents
                        .agents
                        .iter()
                        .map(|a| a.id.clone())
                        .collect();
                    link.run(command).await?;
                    loop {
                        if let Some(agent) = deployed(&link.state, &before, &task) {
                            println!("{} works in #{} ({})", agent.name, agent.folder, agent.id);
                            break;
                        }
                        link.next().await?;
                    }
                }
            }
        }
    }
    Ok(())
}
