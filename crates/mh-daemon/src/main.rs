use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, bail};
use mh_daemon::{Config, Daemon, Exit, Updater};
use mh_store::Store;
use tokio::signal::unix::{SignalKind, signal};
use tracing_subscriber::EnvFilter;

const USAGE: &str = "usage: mango-harnessd [check | install] [--config <file>]

  check     reads the config and the data, prints the build and exits
  install   installs the newest release of the update feed and prints its path";

enum Mode {
    Run,
    Check,
    Install,
}

fn main() -> anyhow::Result<()> {
    let runtime = tokio::runtime::Runtime::new()?;
    let next = runtime.block_on(start());
    runtime.shutdown_background();
    let Some(exe) = next? else { return Ok(()) };
    let error = Command::new(&exe).args(std::env::args_os().skip(1)).exec();
    Err(error).with_context(|| format!("cannot start {}", exe.display()))
}

async fn start() -> anyhow::Result<Option<PathBuf>> {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info"))
        .add_directive("tungstenite=info".parse()?);
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    let (mode, config_path) = parse_args()?;
    let config = Config::load(config_path.as_deref())?;
    match mode {
        Mode::Run => run(config).await,
        Mode::Check => {
            Store::check(&config.data_dir)?;
            println!("{}", config.build);
            Ok(None)
        }
        Mode::Install => {
            let update = config.update.context("the config has no [update] feed")?;
            let updater = Updater::new(update, &config.data_dir, &config.build);
            println!("{}", updater.install().await?.display());
            Ok(None)
        }
    }
}

async fn run(config: Config) -> anyhow::Result<Option<PathBuf>> {
    if let Some(update) = &config.update {
        let updater = Updater::new(update.clone(), &config.data_dir, &config.build);
        match updater.leave_broken_release().await {
            Ok(None) => {}
            Ok(previous) => return Ok(previous),
            Err(error) => tracing::error!(%error, "cannot leave this release"),
        }
    }
    let daemon = Daemon::start(config).await?;
    for addr in daemon.addrs() {
        tracing::info!(%addr, build = mh_protocol::envelope::BUILD, "listening");
    }

    let stop = daemon.stopper();
    let detach = daemon.detacher();
    let asked_to_stop = Arc::new(AtomicBool::new(false));
    let asked = asked_to_stop.clone();
    let mut terminate = signal(SignalKind::terminate())?;
    tokio::spawn(async move {
        tokio::select! {
            _ = terminate.recv() => {
                asked.store(true, Ordering::Relaxed);
                detach.cancel();
            }
            _ = tokio::signal::ctrl_c() => {
                asked.store(true, Ordering::Relaxed);
                stop.cancel();
            }
        }
    });
    Ok(match daemon.wait().await? {
        Exit::Restart(exe) if !asked_to_stop.load(Ordering::Relaxed) => Some(exe),
        _ => None,
    })
}

fn parse_args() -> anyhow::Result<(Mode, Option<PathBuf>)> {
    let mut args = std::env::args_os().skip(1).peekable();
    let mode = if args.next_if(|arg| arg == "check").is_some() {
        Mode::Check
    } else if args.next_if(|arg| arg == "install").is_some() {
        Mode::Install
    } else {
        Mode::Run
    };
    match (args.next(), args.next(), args.next()) {
        (None, ..) => Ok((mode, None)),
        (Some(flag), Some(path), None) if flag == "--config" => Ok((mode, Some(path.into()))),
        _ => bail!(USAGE),
    }
}
