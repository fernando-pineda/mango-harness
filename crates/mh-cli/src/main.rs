mod args;
mod journey;
mod link;
mod plan;

use std::time::{SystemTime, UNIX_EPOCH};

use clap::Parser;

use args::Cli;
use link::Link;
use plan::{Plan, deployed, plan};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let me = std::env::var("MH_AGENT").ok().filter(|me| !me.is_empty());
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as i64;
    let mut link = Link::open().await?;
    match plan(cli.verb, &link.state, me.as_deref(), now)? {
        Plan::Print(text) => println!("{text}"),
        Plan::Publish { id, file } => println!("{}", journey::publish(&id, &file)?),
        Plan::Send { command, done } => {
            link.run(command).await?;
            println!("{done}");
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
                    println!("{} trabaja en #{} ({})", agent.name, agent.folder, agent.id);
                    break;
                }
                link.next().await?;
            }
        }
    }
    Ok(())
}
