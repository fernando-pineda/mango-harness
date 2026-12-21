use std::path::PathBuf;

use anyhow::bail;
use mh_daemon::{Config, Daemon};
use tokio::signal::unix::{SignalKind, signal};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info"))
        .add_directive("tungstenite=info".parse()?);
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    let daemon = Daemon::start(Config::load(config_path()?.as_deref())?).await?;
    for addr in daemon.addrs() {
        tracing::info!(%addr, "listening");
    }

    let stop = daemon.stopper();
    let mut terminate = signal(SignalKind::terminate())?;
    tokio::spawn(async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
        stop.cancel();
    });
    daemon.wait().await
}

fn config_path() -> anyhow::Result<Option<PathBuf>> {
    let mut args = std::env::args_os().skip(1);
    match (args.next(), args.next()) {
        (None, _) => Ok(None),
        (Some(flag), Some(path)) if flag == "--config" => Ok(Some(path.into())),
        _ => bail!("usage: mango-harnessd [--config <file>]"),
    }
}
