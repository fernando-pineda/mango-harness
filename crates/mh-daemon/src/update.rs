use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, bail};
use mh_core::Hub;
use mh_protocol::WorkspaceState;
use mh_protocol::agents::Status;
use mh_store::{Store, StoreError, Update};
use mh_update::{Manifest, PublicKey, Releases, Source, UpdateError};
use tokio::process::Command;
use tokio::time::{Instant, timeout, timeout_at};

use crate::hub::DaemonHub;

const DAEMON: &str = "bin/mango-harnessd";
const TRIAL_TIMEOUT: Duration = Duration::from_secs(30);
const BUSY_FILE_PAUSE: Duration = Duration::from_millis(10);
const LONGEST_HOLD: Duration = Duration::from_secs(12 * 60 * 60);

#[derive(Clone, Debug)]
pub struct UpdateConfig {
    pub feed: Source,
    pub key: PublicKey,
    pub every: Duration,
    pub trial: Duration,
    pub quiet: Duration,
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

    pub(crate) async fn run(&self, store: &Arc<Store>, hub: &DaemonHub) -> anyhow::Result<PathBuf> {
        if let Err(error) = self.finish_trial().await {
            tracing::warn!(%error, "cannot settle this release");
        }
        let mut refused = None;
        let mut ready = (0, Instant::now());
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
            if ready.0 != latest.release {
                ready = (latest.release, Instant::now());
            }
            let preserve_agents = self.mcpjungle_unchanged(&build).await;
            wait_until_idle(
                store,
                hub,
                self.config.quiet,
                ready.1 + LONGEST_HOLD,
                preserve_agents,
            )
            .await?;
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

    async fn mcpjungle_unchanged(&self, next_build: &str) -> bool {
        let running_dir = self.releases.dir(&self.running);
        let sidecar = running_dir.join("bin/mh-session");
        let current = running_dir.join("bin/mcpjungle");
        let next = self.releases.dir(next_build).join("bin/mcpjungle");
        tokio::task::spawn_blocking(move || {
            sidecar.is_file() && same_file_contents(&current, &next)
        })
        .await
        .unwrap_or(false)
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

fn same_file_contents(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    let (Ok(mut fa), Ok(mut fb)) = (std::fs::File::open(a), std::fs::File::open(b)) else {
        return false;
    };
    let (Ok(ma), Ok(mb)) = (fa.metadata(), fb.metadata()) else {
        return false;
    };
    if ma.len() != mb.len() {
        return false;
    }
    let mut ba = [0u8; 64 * 1024];
    let mut bb = [0u8; 64 * 1024];
    loop {
        let Ok(na) = fa.read(&mut ba) else {
            return false;
        };
        if na == 0 {
            return true;
        }
        if fb.read_exact(&mut bb[..na]).is_err() || ba[..na] != bb[..na] {
            return false;
        }
    }
}

async fn wait_until_idle(
    store: &Arc<Store>,
    hub: &DaemonHub,
    quiet: Duration,
    deadline: Instant,
    preserve_agents: bool,
) -> Result<(), StoreError> {
    let mut follower = store.follow(None)?;
    let mut state = store.snapshot();
    let mut commands = hub.commands();
    loop {
        let idle = if preserve_agents {
            state.learning.active_tasks.is_empty()
        } else {
            commands.borrow_and_update().is_empty() && is_idle(&state)
        };
        tokio::select! {
            biased;
            update = follower.next() => match update? {
                Update::Snapshot { state: fresh, .. } => state = *fresh,
                Update::Event(event) => state.apply(&event.1),
            },
            Ok(()) = commands.changed(), if !preserve_agents => {}
            _ = timeout_at(deadline, hub.until_unused_for(quiet)), if idle => return Ok(()),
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
    use std::pin::pin;

    use mh_core::{Hub, Presence};
    use mh_protocol::envelope::ClientKind;
    use mh_protocol::{Event, chat};
    use tokio::time::sleep;

    use super::*;
    use crate::hub::Seat;

    const QUIET: Duration = Duration::from_secs(60);
    const MOMENT: Duration = Duration::from_millis(10);

    struct Bench {
        store: Arc<Store>,
        hub: Arc<DaemonHub>,
    }

    impl Bench {
        fn new() -> Self {
            let store = Arc::new(Store::in_memory().unwrap());
            let hub = Arc::new(DaemonHub::new(store.clone()));
            Self { store, hub }
        }

        fn connect(&self, client_id: &str) -> Seat {
            self.hub.join(Presence {
                client_id: client_id.into(),
                client: ClientKind::Desktop,
                device: None,
                active: false,
            })
        }

        fn chief_is_busy(&self, busy: bool) {
            self.store.emit(Event::Chat(chat::Event::ChiefBusy(busy)));
        }

        async fn wait(&self) {
            self.wait_mode(false).await;
        }

        async fn wait_mode(&self, preserve_agents: bool) {
            let deadline = Instant::now() + LONGEST_HOLD;
            let idle = wait_until_idle(&self.store, &self.hub, QUIET, deadline, preserve_agents);
            idle.await.unwrap();
        }
    }

    async fn holds_for(waiting: &mut (impl Future<Output = ()> + Unpin), time: Duration) {
        assert!(timeout(time - MOMENT, &mut *waiting).await.is_err());
    }

    async fn ends_now(waiting: impl Future<Output = ()>) {
        assert!(timeout(MOMENT * 2, waiting).await.is_ok());
    }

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

    #[tokio::test(start_paused = true)]
    async fn an_update_waits_while_a_command_is_alive() {
        let bench = Bench::new();
        sleep(QUIET).await;
        bench.hub.keeps_a_command("nico", true);
        bench.hub.keeps_a_command("chief", true);
        let mut waiting = pin!(bench.wait());
        holds_for(&mut waiting, LONGEST_HOLD * 2).await;
        bench.hub.keeps_a_command("nico", false);
        holds_for(&mut waiting, QUIET).await;
        bench.hub.keeps_a_command("chief", false);
        ends_now(waiting).await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_update_waits_until_nobody_works() {
        let bench = Bench::new();
        sleep(QUIET).await;
        bench.chief_is_busy(true);
        let mut waiting = pin!(bench.wait());
        holds_for(&mut waiting, LONGEST_HOLD * 2).await;
        let removed = chat::Event::MessageRemoved { id: "x".into() };
        bench.store.emit(Event::Chat(removed));
        holds_for(&mut waiting, QUIET).await;
        bench.chief_is_busy(false);
        ends_now(waiting).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_sidecar_preserving_update_does_not_wait_for_working_agents() {
        let bench = Bench::new();
        sleep(QUIET).await;
        bench.chief_is_busy(true);
        bench.hub.keeps_a_command("nico", true);
        let waiting = pin!(bench.wait_mode(true));
        ends_now(waiting).await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_update_waits_until_the_owner_left_for_a_minute() {
        let bench = Bench::new();
        let desktop = bench.connect("mac");
        let phone = bench.connect("iphone");
        sleep(QUIET).await;
        desktop.set_active(true);
        let mut waiting = pin!(bench.wait());
        holds_for(&mut waiting, QUIET * 10).await;

        desktop.set_active(false);
        holds_for(&mut waiting, QUIET).await;
        phone.set_active(true);
        holds_for(&mut waiting, QUIET * 2).await;
        phone.set_active(false);
        desktop.set_active(false);
        holds_for(&mut waiting, QUIET).await;
        ends_now(waiting).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_client_that_was_in_use_counts_after_its_link_drops() {
        let bench = Bench::new();
        let dead = bench.connect("mac");
        dead.set_active(true);
        sleep(QUIET).await;
        let mut waiting = pin!(bench.wait());
        let back = bench.connect("mac");
        drop(dead);
        holds_for(&mut waiting, QUIET).await;
        ends_now(waiting).await;

        back.set_active(true);
        let mut waiting = pin!(bench.wait());
        holds_for(&mut waiting, QUIET * 2).await;
        drop(back);
        holds_for(&mut waiting, QUIET).await;
        ends_now(waiting).await;
    }

    #[tokio::test(start_paused = true)]
    async fn each_window_of_one_computer_holds_an_update() {
        let bench = Bench::new();
        let first = bench.connect("mac");
        let second = bench.connect("mac");
        second.set_active(true);
        first.set_active(true);
        second.set_active(false);
        let mut waiting = pin!(bench.wait());
        holds_for(&mut waiting, QUIET * 2).await;
        first.set_active(false);
        holds_for(&mut waiting, QUIET).await;
        ends_now(waiting).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_client_left_open_or_never_used_does_not_hold_an_update() {
        let bench = Bench::new();
        let _left_open = bench.connect("mac");
        let mut waiting = pin!(bench.wait());
        holds_for(&mut waiting, QUIET).await;
        ends_now(waiting).await;
        ends_now(bench.wait()).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_window_left_in_front_holds_an_update_for_twelve_hours() {
        let bench = Bench::new();
        let desktop = bench.connect("mac");
        desktop.set_active(true);
        let mut waiting = pin!(bench.wait());
        holds_for(&mut waiting, Duration::from_secs(12 * 60 * 60)).await;
        bench.chief_is_busy(true);
        holds_for(&mut waiting, QUIET).await;
        bench.chief_is_busy(false);
        ends_now(waiting).await;
    }
}
