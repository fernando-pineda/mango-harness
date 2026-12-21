use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, bail};
use mh_protocol::WorkspaceState;
use mh_protocol::agents::Status;
use mh_store::{Store, StoreError, Update};
use mh_update::{Manifest, PublicKey, Releases, Source, UpdateError};
use tokio::process::Command;
use tokio::time::timeout;

const DAEMON: &str = "bin/mango-harnessd";
const TRIAL_TIMEOUT: Duration = Duration::from_secs(30);
const BUSY_FILE_PAUSE: Duration = Duration::from_millis(10);

#[derive(Clone, Debug)]
pub struct UpdateConfig {
    pub feed: Source,
    pub key: PublicKey,
    pub every: Duration,
    pub trial: Duration,
    pub check_args: Vec<OsString>,
}

pub struct Updater {
    config: UpdateConfig,
    releases: Releases,
    running: String,
}

impl Updater {
    pub fn new(config: UpdateConfig, data_dir: &Path, running: &str) -> Self {
        Self {
            config,
            releases: Releases::new(data_dir.into()),
            running: running.into(),
        }
    }

    pub async fn leave_broken_release(&self) -> anyhow::Result<Option<PathBuf>> {
        let running = self.running.clone();
        let counted = self.with_releases(move |releases| releases.count_start(&running));
        let Some(previous) = counted.await? else {
            return Ok(None);
        };
        if let Some(reason) = self.try_out(&previous).await? {
            bail!("cannot go back to build {previous}: {reason}");
        }
        let key = self.config.key.clone();
        let to = previous.clone();
        self.with_releases(move |releases| {
            let broken = releases.current(&key)?;
            let release = broken.map_or(0, |signed| signed.manifest().release);
            releases.roll_back(&to, release)
        })
        .await?;
        tracing::error!(
            build = self.running,
            previous,
            "this build keeps failing, going back"
        );
        Ok(Some(self.current_exe()))
    }

    pub async fn run(&self, store: &Arc<Store>) -> anyhow::Result<PathBuf> {
        if let Err(error) = self.finish_trial().await {
            tracing::warn!(%error, "cannot settle this release");
        }
        let mut refused = None;
        let mut checks = tokio::time::interval(self.config.every);
        loop {
            checks.tick().await;
            let latest = match self.download().await {
                Ok(Some(latest)) if refused != Some(latest.release) => latest,
                Ok(_) => continue,
                Err(error) => {
                    tracing::warn!(%error, "update check failed");
                    continue;
                }
            };
            let build = latest.build;
            match self.try_out(&build).await {
                Ok(None) => {}
                Ok(Some(reason)) => {
                    tracing::error!(build, reason, "refused an update");
                    refused = Some(latest.release);
                    continue;
                }
                Err(error) => {
                    tracing::warn!(build, %error, "cannot try out an update yet");
                    continue;
                }
            }
            wait_until_idle(store).await?;
            match self.activate(&build).await {
                Ok(exe) => return Ok(exe),
                Err(error) => tracing::warn!(build, %error, "cannot switch to an update yet"),
            }
        }
    }

    pub async fn install(&self) -> anyhow::Result<PathBuf> {
        let Some(Manifest { build, .. }) = self.download().await? else {
            tracing::info!("already up to date");
            return Ok(self.current_exe());
        };
        if let Some(reason) = self.try_out(&build).await? {
            bail!("refused build {build}: {reason}");
        }
        self.activate(&build).await
    }

    async fn download(&self) -> anyhow::Result<Option<Manifest>> {
        let UpdateConfig { feed, key, .. } = self.config.clone();
        let running = self.running.clone();
        self.with_releases(move |releases| {
            let latest = feed.manifest(&key)?;
            let current = match releases.current(&key) {
                Ok(Some(signed)) => Current::Known(signed.manifest().clone()),
                Ok(None) => Current::Missing,
                Err(error) => {
                    tracing::warn!(%error, "cannot read the installed release");
                    Current::Unreadable(releases.current_build())
                }
            };
            let refused = releases.refused()?;
            if latest.manifest().release <= refused
                || !is_news(&running, &current, latest.manifest())
            {
                return Ok(None);
            }
            releases.install(&feed, &latest)?;
            Ok(Some(latest.manifest().clone()))
        })
        .await
    }

    async fn try_out(&self, build: &str) -> anyhow::Result<Option<String>> {
        let output = timeout(TRIAL_TIMEOUT, self.check_new_daemon(build))
            .await
            .context("the new daemon did not answer")??;
        let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_string();
        Ok(if !output.status.success() {
            Some(format!("its check failed: {}", said(&output.stderr)))
        } else if said(&output.stdout) != build {
            Some(format!("it says it is build {:?}", said(&output.stdout)))
        } else {
            None
        })
    }

    async fn check_new_daemon(&self, build: &str) -> io::Result<Output> {
        let mut check = Command::new(self.releases.dir(build).join(DAEMON));
        check
            .arg("check")
            .args(&self.config.check_args)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        loop {
            match check.output().await {
                Err(error) if error.kind() == ErrorKind::ExecutableFileBusy => {
                    tokio::time::sleep(BUSY_FILE_PAUSE).await;
                }
                result => return result,
            }
        }
    }

    async fn activate(&self, build: &str) -> anyhow::Result<PathBuf> {
        let next = build.to_string();
        self.with_releases(move |releases| releases.activate(&next))
            .await?;
        tracing::info!(build, "switched to an update");
        Ok(self.current_exe())
    }

    async fn finish_trial(&self) -> anyhow::Result<()> {
        if self.releases.is_on_trial(&self.running) {
            tokio::time::sleep(self.config.trial).await;
            self.releases.trust(&self.running)?;
        }
        let running = self.running.clone();
        self.with_releases(move |releases| releases.prune(&running))
            .await
    }

    fn current_exe(&self) -> PathBuf {
        self.releases.current_dir().join(DAEMON)
    }

    async fn with_releases<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Releases) -> Result<T, UpdateError> + Send + 'static,
    ) -> anyhow::Result<T> {
        let releases = self.releases.clone();
        Ok(tokio::task::spawn_blocking(move || work(&releases)).await??)
    }
}

enum Current {
    Missing,
    Unreadable(Option<String>),
    Known(Manifest),
}

fn is_news(running: &str, current: &Current, latest: &Manifest) -> bool {
    match current {
        Current::Missing => true,
        Current::Unreadable(build) => build.as_ref() != Some(&latest.build),
        Current::Known(current) if current.build == latest.build => running != latest.build,
        Current::Known(current) => latest.release > current.release,
    }
}

async fn wait_until_idle(store: &Arc<Store>) -> Result<(), StoreError> {
    let mut follower = store.follow(None)?;
    let mut state = WorkspaceState::default();
    loop {
        match follower.next().await? {
            Update::Snapshot { state: fresh, .. } => state = *fresh,
            Update::Event(event) => state.apply(&event.1),
        }
        if is_idle(&state) {
            return Ok(());
        }
    }
}

fn is_idle(state: &WorkspaceState) -> bool {
    let working = |status| matches!(status, Status::Planning | Status::Running);
    !state.chat.chief_busy
        && state.learning.active_tasks.is_empty()
        && !state.agents.agents.iter().any(|a| working(a.status))
}

#[cfg(test)]
mod tests {
    use futures_util::poll;
    use mh_core::Hub;
    use mh_protocol::{Event, chat};

    use super::*;

    fn manifest(build: &str, release: u64) -> Manifest {
        Manifest {
            release,
            build: build.into(),
            files: Vec::new(),
        }
    }

    #[test]
    fn only_a_newer_release_is_news() {
        let known = Current::Known(manifest("b2", 2));
        let unreadable = Current::Unreadable(Some("b2".into()));
        for (running, current, latest, news) in [
            ("b2", &known, manifest("b3", 3), true),
            ("b2", &known, manifest("b2", 2), false),
            ("b2", &known, manifest("b1", 1), false),
            ("b2", &known, manifest("other", 2), false),
            ("dev", &known, manifest("b2", 2), true),
            ("dev", &Current::Missing, manifest("b1", 1), true),
            ("b2", &unreadable, manifest("b2", 2), false),
            ("b2", &unreadable, manifest("b3", 3), true),
        ] {
            assert_eq!(is_news(running, current, &latest), news, "{latest:?}");
        }
    }

    #[tokio::test]
    async fn an_update_waits_until_nobody_works() {
        let store = Arc::new(Store::in_memory().unwrap());
        let busy = |busy| Event::Chat(chat::Event::ChiefBusy(busy));
        store.emit(busy(true));
        let waiting = wait_until_idle(&store);
        tokio::pin!(waiting);
        assert!(poll!(&mut waiting).is_pending());
        store.emit(Event::Chat(chat::Event::MessageRemoved { id: "x".into() }));
        assert!(poll!(&mut waiting).is_pending());
        store.emit(busy(false));
        waiting.await.unwrap();
    }
}
