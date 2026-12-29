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
use plan::{
    Plan, added_connector, deployed, format_agent_activity, format_agent_diff,
    format_agent_history, format_chat_history, format_connector, format_group_history, plan,
};

fn fetch_all_pages<T>(
    mut fetch_page: impl FnMut(
        Option<&str>,
        Option<usize>,
    ) -> anyhow::Result<mh_protocol::history::HistoryPage<T>>,
    id_of: impl Fn(&T) -> &str,
    before: Option<&str>,
    limit: Option<usize>,
    all: bool,
) -> anyhow::Result<mh_protocol::history::HistoryPage<T>> {
    if !all {
        return fetch_page(before, limit);
    }
    let page_size = Some(mh_protocol::history::HISTORY_MAX_LIMIT);
    let mut cursor = before.map(str::to_owned);
    let mut chunks: Vec<Vec<T>> = Vec::new();
    let mut total = 0u32;
    loop {
        let page = fetch_page(cursor.as_deref(), page_size)?;
        total = total.max(page.total);
        if page.messages.is_empty() {
            break;
        }
        let next_cursor = id_of(&page.messages[0]).to_owned();
        let has_more = page.has_more;
        chunks.push(page.messages);
        if !has_more || cursor.as_deref() == Some(next_cursor.as_str()) {
            break;
        }
        cursor = Some(next_cursor);
    }
    let mut combined = Vec::new();
    for mut chunk in chunks.into_iter().rev() {
        combined.append(&mut chunk);
    }
    Ok(mh_protocol::history::HistoryPage {
        messages: combined,
        has_more: false,
        total,
    })
}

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
                Plan::FetchChatHistory { before, limit, all } => {
                    let endpoint = link.endpoint().clone();
                    let page = fetch_all_pages(
                        |b, l| mh_client::fetch_chat_history(&endpoint, b, l),
                        |m| m.id.as_str(),
                        before.as_deref(),
                        limit,
                        all,
                    )?;
                    println!("{}", format_chat_history(&page));
                }
                Plan::FetchAgentHistory {
                    agent_id,
                    name,
                    before,
                    limit,
                    all,
                } => {
                    let endpoint = link.endpoint().clone();
                    let page = fetch_all_pages(
                        |b, l| mh_client::fetch_agent_history(&endpoint, &agent_id, b, l),
                        |m| m.id.as_str(),
                        before.as_deref(),
                        limit,
                        all,
                    )?;
                    println!("{}", format_agent_history(&name, &page));
                }
                Plan::FetchGroupHistory {
                    group_id,
                    name,
                    before,
                    limit,
                    all,
                } => {
                    let endpoint = link.endpoint().clone();
                    let page = fetch_all_pages(
                        |b, l| mh_client::fetch_group_history(&endpoint, &group_id, b, l),
                        |m| m.id.as_str(),
                        before.as_deref(),
                        limit,
                        all,
                    )?;
                    println!("{}", format_group_history(&name, &page));
                }
                Plan::FetchAgentDiff { agent_id, name } => {
                    let diff = mh_client::fetch_agent_diff(link.endpoint(), &agent_id)?;
                    println!("{}", format_agent_diff(&name, &diff));
                }
                Plan::FetchAgentActivity { agent_id, name } => {
                    let activity = mh_client::fetch_agent_activity(link.endpoint(), &agent_id)?;
                    println!("{}", format_agent_activity(&name, &activity, now));
                }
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
