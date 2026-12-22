use std::error::Error;
use std::process::ExitCode;

use mh_push_relay::{Apns, Key, router, serve};
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("mh-push-relay: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn Error>> {
    let path = setting("APNS_KEY_PATH")?;
    let key = Key {
        pem: std::fs::read_to_string(&path).map_err(|error| format!("{path}: {error}"))?,
        id: setting("APNS_KEY_ID")?,
        team: setting("APNS_TEAM_ID")?,
    };
    let topic = setting("APNS_TOPIC")?;
    let router = router(Apns::new(key, topic.clone())?, &setting("RELAY_TOKEN")?);
    let listener = TcpListener::bind(setting("RELAY_LISTEN")?).await?;
    eprintln!("listening on {} for {topic}", listener.local_addr()?);
    let mut terminate = signal(SignalKind::terminate())?;
    serve(listener, router, async move {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
    })
    .await;
    Ok(())
}

fn setting(name: &str) -> Result<String, String> {
    match std::env::var(name) {
        Ok(value) if !value.trim().is_empty() => Ok(value.trim().to_owned()),
        _ => Err(format!("{name} is not set")),
    }
}
