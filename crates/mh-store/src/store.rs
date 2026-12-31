use std::collections::VecDeque;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use mh_core::{Hub, now_ms};
use mh_i18n::Lang;
use mh_protocol::agents::{AgentMessage, GroupMessage, Inspector};
use mh_protocol::history::{
    AgentDiffResponse, HistoryPage, agent_message_bytes, chat_message_bytes, group_message_bytes,
    page_slice,
};
use mh_protocol::{Event, UnixMs, WorkspaceState, chat, settings};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use tokio::sync::broadcast::{
    self,
    error::{RecvError, TryRecvError},
};
use tokio::sync::watch;

use crate::texts;

const DATABASE: &str = "workspace.sqlite3";
const SNAPSHOT_EVERY: u64 = 500;
const RETAINED_EVENTS: u64 = 10_000;
const REPLAY_LIMIT: u64 = 1_000;
const LIVE_CAPACITY: usize = 1_024;
const RESTART_GAP: u64 = 1_000_000;
const COMMAND_MEMORY_MS: UnixMs = 30 * 24 * 60 * 60 * 1_000;

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS events (
        seq INTEGER PRIMARY KEY,
        at INTEGER NOT NULL,
        event TEXT NOT NULL
    ) STRICT;
    CREATE TABLE IF NOT EXISTS snapshot (
        id INTEGER PRIMARY KEY CHECK (id = 0),
        seq INTEGER NOT NULL,
        at INTEGER NOT NULL,
        state TEXT NOT NULL
    ) STRICT;
    CREATE TABLE IF NOT EXISTS commands (
        client TEXT NOT NULL,
        id INTEGER NOT NULL,
        at INTEGER NOT NULL,
        settled INTEGER NOT NULL DEFAULT 0,
        error TEXT,
        PRIMARY KEY (client, id)
    ) STRICT, WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS device_tokens (
        hash TEXT PRIMARY KEY,
        device TEXT NOT NULL
    ) STRICT, WITHOUT ROWID;
";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("cannot lock {path}: {source}")]
    Locked {
        path: PathBuf,
        source: std::fs::TryLockError,
    },
    #[error("cannot create {path}: {source}")]
    Create {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error("snapshot {seq} does not match this build: {source}")]
    Snapshot { seq: u64, source: serde_json::Error },
    #[error("event {seq} does not match this build: {source}")]
    Event { seq: u64, source: serde_json::Error },
    #[error("cannot encode workspace data: {0}")]
    Encode(serde_json::Error),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    Snapshot {
        seq: u64,
        state: Box<WorkspaceState>,
    },
    Event(Arc<(u64, Event)>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Claim {
    New,
    Running,
    Settled(Option<String>),
}

pub struct Follower {
    store: Arc<Store>,
    live: broadcast::Receiver<Arc<(u64, Event)>>,
    seq: Option<u64>,
    backlog: VecDeque<Update>,
}

pub struct Store {
    log: Mutex<Log>,
    live: broadcast::Sender<Arc<(u64, Event)>>,
    failure: watch::Sender<Option<String>>,
    _folder_lock: Option<FolderLock>,
}

struct FolderLock(File);

impl FolderLock {
    fn take(folder: &Path) -> Result<Self, StoreError> {
        let path = folder.join("daemon.lock");
        let file = File::create(&path).map_err(|source| StoreError::Create {
            path: path.clone(),
            source,
        })?;
        file.try_lock()
            .map_err(|source| StoreError::Locked { path, source })?;
        Ok(Self(file))
    }
}

impl Drop for FolderLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

struct Log {
    db: Connection,
    state: WorkspaceState,
    seq: u64,
    next: u64,
    since_snapshot: u64,
}

impl Store {
    pub fn open(data_dir: &Path) -> Result<Self, StoreError> {
        let lock = FolderLock::take(data_dir)?;
        let db = Connection::open(data_dir.join(DATABASE))?;
        Self::new(db, Some(lock))
    }

    pub fn check(data_dir: &Path) -> Result<(), StoreError> {
        let path = data_dir.join(DATABASE);
        if path.exists() {
            let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            read_state(&db)?;
        }
        Ok(())
    }

    pub fn in_memory() -> Result<Self, StoreError> {
        Self::new(Connection::open_in_memory()?, None)
    }

    fn new(db: Connection, lock: Option<FolderLock>) -> Result<Self, StoreError> {
        Ok(Self {
            log: Mutex::new(Log::load(db)?),
            live: broadcast::Sender::new(LIVE_CAPACITY),
            failure: watch::Sender::new(None),
            _folder_lock: lock,
        })
    }

    pub fn follow(self: &Arc<Self>, last_seq: Option<u64>) -> Result<Follower, StoreError> {
        let mut follower = Follower {
            store: self.clone(),
            live: self.live.subscribe(),
            seq: last_seq,
            backlog: VecDeque::new(),
        };
        follower.catch_up()?;
        Ok(follower)
    }

    pub fn claim(&self, client: &str, id: u64) -> Result<Claim, StoreError> {
        let log = self.log();
        let inserted = log
            .db
            .prepare_cached("INSERT OR IGNORE INTO commands (client, id, at) VALUES (?1, ?2, ?3)")?
            .execute(params![client, id, now_ms()])?;
        if inserted == 1 {
            return Ok(Claim::New);
        }
        let (settled, error) = log
            .db
            .prepare_cached("SELECT settled, error FROM commands WHERE client = ?1 AND id = ?2")?
            .query_row(params![client, id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(if settled {
            Claim::Settled(error)
        } else {
            Claim::Running
        })
    }

    pub fn settle(&self, client: &str, id: u64, error: Option<&str>) -> Result<(), StoreError> {
        self.log()
            .db
            .prepare_cached(
                "UPDATE commands SET settled = 1, error = ?3 WHERE client = ?1 AND id = ?2",
            )?
            .execute(params![client, id, error])?;
        Ok(())
    }

    pub fn add_device_token(&self, hash: &str, device: &str) -> Result<(), StoreError> {
        self.log().db.execute(
            "INSERT INTO device_tokens (hash, device) VALUES (?1, ?2)",
            params![hash, device],
        )?;
        Ok(())
    }

    pub fn device_with_token(&self, hash: &str) -> Result<Option<String>, StoreError> {
        let log = self.log();
        let mut statement = log
            .db
            .prepare_cached("SELECT device FROM device_tokens WHERE hash = ?1")?;
        Ok(statement
            .query_row(params![hash], |row| row.get(0))
            .optional()?)
    }

    pub fn is_paired(&self, device: &str) -> Result<bool, StoreError> {
        let log = self.log();
        let mut statement = log
            .db
            .prepare_cached("SELECT 1 FROM device_tokens WHERE device = ?1")?;
        Ok(statement.exists(params![device])?)
    }

    pub fn checkpoint(&self) -> Result<(), StoreError> {
        self.log().checkpoint()
    }

    pub fn chat_history_page(
        &self,
        before: Option<&str>,
        limit: usize,
    ) -> HistoryPage<chat::Message> {
        let log = self.log();
        page_slice(
            &log.state.chat.messages,
            before,
            limit,
            |m| m.id.as_str(),
            chat_message_bytes,
        )
    }

    pub fn agent_history_page(
        &self,
        agent_id: &str,
        before: Option<&str>,
        limit: usize,
    ) -> Option<HistoryPage<AgentMessage>> {
        let log = self.log();
        let agent = log.state.agents.agents.iter().find(|a| a.id == agent_id)?;
        Some(page_slice(
            &agent.messages,
            before,
            limit,
            |m| m.id.as_str(),
            agent_message_bytes,
        ))
    }

    pub fn group_history_page(
        &self,
        group_id: &str,
        before: Option<&str>,
        limit: usize,
    ) -> Option<HistoryPage<GroupMessage>> {
        let log = self.log();
        let group = log.state.agents.groups.iter().find(|g| g.id == group_id)?;
        Some(page_slice(
            &group.messages,
            before,
            limit,
            |m| m.id.as_str(),
            group_message_bytes,
        ))
    }

    pub fn agent_diff(&self, agent_id: &str) -> Option<AgentDiffResponse> {
        let log = self.log();
        let agent = log.state.agents.agents.iter().find(|a| a.id == agent_id)?;
        match agent.inspector.as_ref()? {
            Inspector::Pr(pr) => Some(AgentDiffResponse {
                kind: "pr".into(),
                files: pr.files.clone(),
                truncated: pr.diff_omitted,
            }),
            Inspector::Visual(visual) => {
                let pr = visual.pr.as_ref()?;
                Some(AgentDiffResponse {
                    kind: "visual".into(),
                    files: pr.files.clone(),
                    truncated: pr.diff_omitted,
                })
            }
            Inspector::Gate(gate) => Some(AgentDiffResponse {
                kind: "gate".into(),
                files: gate.files.clone(),
                truncated: gate.diff_omitted,
            }),
            Inspector::Task { .. } => None,
        }
    }

    pub fn failure(&self) -> Option<String> {
        self.failure.borrow().clone()
    }

    pub async fn failed(&self) -> String {
        let mut failure = self.failure.subscribe();
        let reason = failure
            .wait_for(Option::is_some)
            .await
            .expect("the store owns the sender");
        reason.clone().expect("waited for a reason")
    }

    fn log(&self) -> MutexGuard<'_, Log> {
        self.log.lock().expect("a reducer panicked")
    }
}

impl Follower {
    pub async fn next(&mut self) -> Result<Update, StoreError> {
        loop {
            if let Some(update) = self.try_next()? {
                return Ok(update);
            }
            match self.live.recv().await {
                Ok(event) => return Ok(self.advance(Update::Event(event))),
                Err(RecvError::Lagged(_)) => self.catch_up()?,
                Err(RecvError::Closed) => unreachable!("a follower keeps its store open"),
            }
        }
    }

    pub fn try_next(&mut self) -> Result<Option<Update>, StoreError> {
        loop {
            if let Some(update) = self.backlog.pop_front() {
                return Ok(Some(self.advance(update)));
            }
            match self.live.try_recv() {
                Ok(event) => return Ok(Some(self.advance(Update::Event(event)))),
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Lagged(_)) => self.catch_up()?,
                Err(TryRecvError::Closed) => unreachable!("a follower keeps its store open"),
            }
        }
    }

    fn advance(&mut self, update: Update) -> Update {
        self.seq = Some(match &update {
            Update::Snapshot { seq, .. } => *seq,
            Update::Event(event) => event.0,
        });
        update
    }

    fn catch_up(&mut self) -> Result<(), StoreError> {
        let log = self.store.log();
        let missed = match self.seq {
            Some(seq) => log.replay_after(seq)?,
            None => None,
        };
        self.backlog = match missed {
            Some(events) => events
                .into_iter()
                .map(|event| Update::Event(Arc::new(event)))
                .collect(),
            None => VecDeque::from([Update::Snapshot {
                seq: log.seq,
                state: Box::new(log.state.clone()),
            }]),
        };
        self.live = self.store.live.subscribe();
        Ok(())
    }
}

impl Hub for Store {
    fn emit(&self, event: Event) {
        let mut log = self.log();
        if self.failure.borrow().is_some() {
            return;
        }
        let result = log.append(&event).and_then(|seq| {
            let _ = self.live.send(Arc::new((seq, event)));
            log.checkpoint_if_due()
        });
        if let Err(error) = result {
            self.failure.send_replace(Some(error.to_string()));
        }
    }

    fn snapshot(&self) -> WorkspaceState {
        self.log().state.clone()
    }

    fn lang(&self) -> Lang {
        Lang::from_code(&self.log().state.settings.general.language)
    }

    fn subscribe(&self) -> broadcast::Receiver<Arc<(u64, Event)>> {
        self.live.subscribe()
    }
}

impl Log {
    fn load(db: Connection) -> Result<Self, StoreError> {
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.execute_batch(SCHEMA)?;
        db.execute(
            "DELETE FROM commands WHERE at < ?1",
            params![now_ms() - COMMAND_MEMORY_MS],
        )?;

        let now = now_ms() as u64;
        let Some(stored) = read_state(&db)? else {
            let mut log = Self {
                db,
                state: WorkspaceState {
                    settings: crate::default_settings(),
                    ..WorkspaceState::default()
                },
                seq: now,
                next: now + 1,
                since_snapshot: 0,
            };
            log.checkpoint()?;
            return Ok(log);
        };
        let lang = Lang::from_code(&stored.state.settings.general.language);
        db.execute(
            "UPDATE commands SET settled = 1, error = ?1 WHERE settled = 0",
            params![texts::INTERRUPTED.get(lang)],
        )?;
        Ok(Self {
            db,
            state: stored.state,
            seq: stored.seq,
            next: now.max(stored.seq + RESTART_GAP),
            since_snapshot: stored.since_snapshot,
        })
    }

    fn append(&mut self, event: &Event) -> Result<u64, StoreError> {
        let seq = self.next;
        let json = serde_json::to_string(event).map_err(StoreError::Encode)?;
        self.db
            .prepare_cached("INSERT INTO events (seq, at, event) VALUES (?1, ?2, ?3)")?
            .execute(params![seq, now_ms(), json])?;
        if let Event::Settings(settings::Event::DeviceRevoked { id }) = event {
            self.forget_device(id)?;
        }
        self.state.apply(event);
        self.seq = seq;
        self.next = seq + 1;
        self.since_snapshot += 1;
        Ok(seq)
    }

    fn forget_device(&self, id: &str) -> Result<(), StoreError> {
        self.db.pragma_update(None, "synchronous", "FULL")?;
        self.db
            .execute("DELETE FROM device_tokens WHERE device = ?1", params![id])?;
        self.db.pragma_update(None, "synchronous", "NORMAL")?;
        Ok(())
    }

    fn checkpoint_if_due(&mut self) -> Result<(), StoreError> {
        if self.since_snapshot >= SNAPSHOT_EVERY {
            self.checkpoint()?;
        }
        Ok(())
    }

    fn checkpoint(&mut self) -> Result<(), StoreError> {
        let state = serde_json::to_string(&self.state).map_err(StoreError::Encode)?;
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO snapshot (id, seq, at, state) VALUES (0, ?1, ?2, ?3)",
            params![self.seq, now_ms(), state],
        )?;
        tx.execute(
            "DELETE FROM events WHERE seq <=
                (SELECT seq FROM events ORDER BY seq DESC LIMIT 1 OFFSET ?1)",
            params![RETAINED_EVENTS],
        )?;
        tx.commit()?;
        self.since_snapshot = 0;
        Ok(())
    }

    fn replay_after(&self, seq: u64) -> Result<Option<Vec<(u64, Event)>>, StoreError> {
        if seq == self.seq {
            return Ok(Some(Vec::new()));
        }
        let known = self
            .db
            .prepare_cached(
                "SELECT 1 FROM events WHERE seq = ?1
                 UNION ALL SELECT 1 FROM snapshot WHERE seq = ?1",
            )?
            .exists(params![seq])?;
        if !known {
            return Ok(None);
        }
        let missed: u64 = self
            .db
            .prepare_cached("SELECT COUNT(*) FROM events WHERE seq > ?1")?
            .query_row(params![seq], |row| row.get(0))?;
        if missed > REPLAY_LIMIT {
            return Ok(None);
        }
        events_after(&self.db, seq).map(|batch| Some(batch.events))
    }
}

struct StoredState {
    state: WorkspaceState,
    seq: u64,
    since_snapshot: u64,
}

struct EventBatch {
    events: Vec<(u64, Event)>,
    last_seq: Option<u64>,
    seen_rows: u64,
}

fn is_retired_legacy_event(raw: &str) -> bool {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return false;
    };
    val.get("domain").and_then(|v| v.as_str()) == Some("agents")
        && val
            .get("event")
            .and_then(|e| e.get("type"))
            .and_then(|t| t.as_str())
            == Some("agent_tool_call_upserted")
}

fn read_state(db: &Connection) -> Result<Option<StoredState>, StoreError> {
    let snapshot = db
        .query_row("SELECT seq, state FROM snapshot", [], |row| {
            Ok((row.get::<_, u64>(0)?, row.get::<_, String>(1)?))
        })
        .optional()?;
    let Some((seq, state)) = snapshot else {
        return Ok(None);
    };
    let mut state: WorkspaceState =
        serde_json::from_str(&state).map_err(|source| StoreError::Snapshot { seq, source })?;
    let pending = events_after(db, seq)?;
    for (_, event) in &pending.events {
        state.apply(event);
    }
    state.normalize();
    Ok(Some(StoredState {
        state,
        seq: pending.last_seq.unwrap_or(seq),
        since_snapshot: pending.seen_rows,
    }))
}

fn events_after(db: &Connection, seq: u64) -> Result<EventBatch, StoreError> {
    let mut statement =
        db.prepare_cached("SELECT seq, event FROM events WHERE seq > ?1 ORDER BY seq")?;
    let mut rows = statement.query(params![seq])?;
    let mut events = Vec::new();
    let mut last_seq = None;
    let mut seen_rows = 0u64;
    while let Some(row) = rows.next()? {
        let seq = row.get(0)?;
        let raw = row.get_ref(1)?.as_str().map_err(rusqlite::Error::from)?;
        last_seq = Some(seq);
        seen_rows += 1;
        match serde_json::from_str::<Event>(raw) {
            Ok(event) => events.push((seq, event)),
            Err(_) if is_retired_legacy_event(raw) => continue,
            Err(source) => return Err(StoreError::Event { seq, source }),
        }
    }
    Ok(EventBatch {
        events,
        last_seq,
        seen_rows,
    })
}

#[cfg(test)]
mod tests {
    use mh_protocol::chat;

    use super::*;

    fn busy(on: bool) -> Event {
        Event::Chat(chat::Event::ChiefBusy(on))
    }

    fn message(id: usize) -> Event {
        Event::Chat(chat::Event::MessageUpserted(chat::Message {
            id: format!("m{id}"),
            role: chat::Role::Owner,
            text: format!("mensaje {id}"),
            at: 0,
            routed: Vec::new(),
            reply_to: None,
            audio: None,
            error: None,
            attachments: Vec::new(),
        }))
    }

    fn open(dir: &tempfile::TempDir) -> Arc<Store> {
        Arc::new(Store::open(dir.path()).unwrap())
    }

    fn memory() -> Arc<Store> {
        Arc::new(Store::in_memory().unwrap())
    }

    fn drain(follower: &mut Follower) -> Vec<Update> {
        std::iter::from_fn(|| follower.try_next().unwrap()).collect()
    }

    fn snapshot_seq(store: &Arc<Store>) -> u64 {
        match &drain(&mut store.follow(None).unwrap())[..] {
            [Update::Snapshot { seq, .. }] => *seq,
            other => panic!("a new client needs a snapshot, got {other:?}"),
        }
    }

    fn replayed(store: &Arc<Store>, from: u64) -> Option<Vec<Event>> {
        drain(&mut store.follow(Some(from)).unwrap())
            .into_iter()
            .map(|update| match update {
                Update::Snapshot { .. } => None,
                Update::Event(event) => Some(event.1.clone()),
            })
            .collect()
    }

    #[test]
    fn first_run_seeds_settings_and_no_projects() {
        let state = memory().snapshot();
        assert_eq!(state.settings, crate::default_settings());
        assert!(state.settings.projects.is_empty());
        assert!(state.chat.messages.is_empty());
    }

    #[test]
    fn emit_applies_and_broadcasts_in_order() {
        let store = memory();
        let mut live = store.subscribe();
        store.emit(message(1));
        store.emit(busy(true));
        let first = live.try_recv().unwrap();
        let second = live.try_recv().unwrap();
        assert_eq!(first.1, message(1));
        assert_eq!(second.1, busy(true));
        assert!(second.0 > first.0);
        assert!(store.snapshot().chat.chief_busy);
    }

    #[test]
    fn state_survives_reopen_with_and_without_a_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(&dir);
        store.emit(message(1));
        store.checkpoint().unwrap();
        store.emit(message(2));
        let before = store.snapshot();
        drop(store);
        assert_eq!(open(&dir).snapshot(), before);
    }

    #[test]
    fn replay_returns_only_what_was_missed() {
        let store = memory();
        store.emit(message(1));
        let seen = snapshot_seq(&store);
        store.emit(message(2));
        store.emit(message(3));
        assert_eq!(replayed(&store, seen), Some(vec![message(2), message(3)]));
        assert_eq!(replayed(&store, snapshot_seq(&store)), Some(Vec::new()));
    }

    #[test]
    fn replay_crosses_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(&dir);
        store.emit(message(1));
        let seen = snapshot_seq(&store);
        store.emit(message(2));
        drop(store);
        let store = open(&dir);
        store.emit(message(3));
        assert_eq!(replayed(&store, seen), Some(vec![message(2), message(3)]));
    }

    #[test]
    fn a_position_from_another_log_gets_a_snapshot() {
        let store = memory();
        store.emit(message(1));
        assert_eq!(replayed(&store, 41), None);
        assert_eq!(replayed(&store, snapshot_seq(&store) + 1), None);
    }

    #[test]
    fn a_first_snapshot_is_a_known_position() {
        let store = memory();
        let seen = snapshot_seq(&store);
        store.emit(message(1));
        assert_eq!(replayed(&store, seen), Some(vec![message(1)]));
    }

    #[test]
    fn a_restart_never_reuses_a_position_lost_in_a_power_cut() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(&dir);
        store.emit(message(1));
        let ahead = snapshot_seq(&store);
        for n in 2..500 {
            store.emit(message(n));
        }
        let lost = snapshot_seq(&store);
        let log = store.log();
        log.db
            .execute("DELETE FROM events WHERE seq > ?1", params![ahead])
            .unwrap();
        drop(log);
        drop(store);
        let store = open(&dir);
        for n in 0..500 {
            store.emit(message(n));
        }
        assert_eq!(replayed(&store, lost), None);
    }

    #[test]
    fn a_check_reads_the_data_of_a_running_store() {
        let dir = tempfile::tempdir().unwrap();
        Store::check(dir.path()).unwrap();
        let store = open(&dir);
        store.emit(message(1));
        Store::check(dir.path()).unwrap();
        store
            .log()
            .db
            .execute("UPDATE events SET event = '{\"domain\":\"weather\"}'", [])
            .unwrap();
        assert!(matches!(
            Store::check(dir.path()),
            Err(StoreError::Event { .. })
        ));
    }

    #[test]
    fn one_store_owns_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(&dir);
        assert!(matches!(
            Store::open(dir.path()),
            Err(StoreError::Locked { .. })
        ));
        let copy_a_child_may_hold = store._folder_lock.as_ref().unwrap().0.try_clone().unwrap();
        drop(store);
        open(&dir);
        drop(copy_a_child_may_hold);
    }

    #[test]
    fn a_long_gap_gets_a_snapshot() {
        let store = memory();
        store.emit(message(0));
        let seen = snapshot_seq(&store);
        for i in 0..=REPLAY_LIMIT {
            store.emit(busy(i % 2 == 0));
        }
        assert_eq!(replayed(&store, seen), None);
        assert_eq!(
            replayed(&store, seen + 1).unwrap().len() as u64,
            REPLAY_LIMIT
        );
    }

    #[test]
    fn a_follower_that_falls_behind_still_ends_on_the_current_state() {
        for burst in [LIVE_CAPACITY / 2, LIVE_CAPACITY * 2] {
            let store = memory();
            let mut follower = store.follow(None).unwrap();
            let mut mirror = WorkspaceState::default();
            let mut position = 0;
            for round in 0..2 {
                for n in 0..burst {
                    store.emit(message(round * burst + n));
                }
                for update in drain(&mut follower) {
                    let seq = match update {
                        Update::Snapshot { seq, state } => {
                            mirror = *state;
                            seq
                        }
                        Update::Event(event) => {
                            mirror.apply(&event.1);
                            event.0
                        }
                    };
                    assert!(seq > position);
                    position = seq;
                }
                assert_eq!(mirror, store.snapshot());
            }
        }
    }

    #[tokio::test]
    async fn a_waiting_follower_gets_the_next_event() {
        let store = memory();
        let mut follower = store.follow(None).unwrap();
        drain(&mut follower);
        let (update, ()) = tokio::join!(follower.next(), async { store.emit(busy(true)) });
        assert!(matches!(update.unwrap(), Update::Event(event) if event.1 == busy(true)));
    }

    #[test]
    fn an_interrupted_command_is_told_in_the_language_of_the_settings() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = open(&dir);
        for (id, lang) in (1..).zip(Lang::ALL) {
            let mut general = store.snapshot().settings.general;
            general.language = lang.code().into();
            let changed = settings::Command::SetGeneral(general).event();
            store.emit(Event::Settings(changed));
            assert_eq!(store.claim("mac", id).unwrap(), Claim::New);
            drop(store);
            store = open(&dir);
            let reason = texts::INTERRUPTED.get(lang).into();
            assert_eq!(
                store.claim("mac", id).unwrap(),
                Claim::Settled(Some(reason))
            );
        }
    }

    #[test]
    fn a_command_is_claimed_once_and_keeps_its_outcome() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(&dir);
        assert_eq!(store.claim("mac", 1).unwrap(), Claim::New);
        assert_eq!(store.claim("mac", 1).unwrap(), Claim::Running);
        assert_eq!(store.claim("phone", 1).unwrap(), Claim::New);
        store.settle("mac", 1, None).unwrap();
        assert_eq!(store.claim("mac", 1).unwrap(), Claim::Settled(None));
        drop(store);
        let store = open(&dir);
        assert_eq!(store.claim("mac", 1).unwrap(), Claim::Settled(None));
        assert_eq!(
            store.claim("phone", 1).unwrap(),
            Claim::Settled(Some(texts::INTERRUPTED.get(Lang::En).into()))
        );
    }

    #[test]
    fn a_device_token_works_until_its_device_is_revoked() {
        let store = memory();
        store.add_device_token("hash", "phone").unwrap();
        store.add_device_token("other", "tablet").unwrap();
        assert_eq!(
            store.device_with_token("hash").unwrap().as_deref(),
            Some("phone")
        );
        assert!(store.is_paired("phone").unwrap());
        store.emit(Event::Settings(settings::Event::DeviceRevoked {
            id: "phone".into(),
        }));
        assert_eq!(store.device_with_token("hash").unwrap(), None);
        assert!(!store.is_paired("phone").unwrap());
        assert!(store.is_paired("tablet").unwrap());
    }

    #[test]
    fn checkpoints_trim_the_log() {
        let store = memory();
        {
            let mut log = store.log();
            let tx = log.db.transaction().unwrap();
            for seq in 0..RETAINED_EVENTS + 5 {
                tx.execute(
                    "INSERT INTO events (seq, at, event) VALUES (?1, 0, '{}')",
                    params![seq],
                )
                .unwrap();
            }
            tx.commit().unwrap();
        }
        store.checkpoint().unwrap();
        let kept: u64 = store
            .log()
            .db
            .query_row("SELECT COUNT(*) FROM events", [], |row| row.get(0))
            .unwrap();
        assert_eq!(kept, RETAINED_EVENTS);
    }

    #[tokio::test]
    async fn an_event_that_cannot_persist_is_never_seen() {
        let store = memory();
        let mut live = store.subscribe();
        store.log().db.execute_batch("DROP TABLE events").unwrap();
        store.emit(message(1));
        assert!(live.try_recv().is_err());
        assert!(store.snapshot().chat.messages.is_empty());
        assert!(store.failed().await.contains("events"));
    }

    #[test]
    fn loading_a_legacy_snapshot_deduplicates_fireworks_into_opencode() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(&dir);
        let mut legacy = store.snapshot();
        legacy
            .providers
            .providers
            .push(mh_protocol::providers::Provider {
                id: "fireworks".into(),
                label: "Fireworks".into(),
                available: false,
                models: Vec::new(),
                model_names: Default::default(),
                efforts: Vec::new(),
                model_efforts: Default::default(),
                commands: Vec::new(),
                usage: None,
                unavailable_reason: None,
            });
        legacy
            .providers
            .providers
            .push(mh_protocol::providers::Provider {
                id: "opencode".into(),
                label: "OpenCode".into(),
                available: true,
                models: vec!["openai/gpt-5".into()],
                model_names: Default::default(),
                efforts: Vec::new(),
                model_efforts: Default::default(),
                commands: Vec::new(),
                usage: None,
                unavailable_reason: None,
            });
        legacy.settings.providers.push(settings::ProviderConfig {
            id: "fireworks".into(),
            enabled: true,
            command: "opencode acp".into(),
            default_model: "legacy-model".into(),
            default_effort: "high".into(),
        });
        let encoded = serde_json::to_string(&legacy).unwrap();
        store
            .log()
            .db
            .execute(
                "UPDATE snapshot SET state = ?1 WHERE id = 0",
                params![encoded],
            )
            .unwrap();
        drop(store);

        let reopened = open(&dir).snapshot();
        let opencode_providers: Vec<_> = reopened
            .providers
            .providers
            .iter()
            .filter(|p| p.id == "opencode" || p.id == "fireworks")
            .collect();
        assert_eq!(opencode_providers.len(), 1);
        assert_eq!(opencode_providers[0].id, "opencode");
        assert!(opencode_providers[0].available);

        let opencode_configs: Vec<_> = reopened
            .settings
            .providers
            .iter()
            .filter(|p| p.id == "opencode" || p.id == "fireworks")
            .collect();
        assert_eq!(opencode_configs.len(), 1);
        assert_eq!(opencode_configs[0].id, "opencode");
    }

    #[test]
    fn legacy_tool_call_events_and_snapshots_load_and_paginate_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(&dir);
        for i in 0..8 {
            store.emit(message(i));
        }
        store.checkpoint().unwrap();

        let snap_seq: u64 = store
            .log()
            .db
            .query_row("SELECT seq FROM snapshot WHERE id = 0", [], |row| {
                row.get(0)
            })
            .unwrap();
        // Inject a retired legacy agent_tool_call_upserted event after the snapshot.
        let legacy_ev = r#"{"domain":"agents","event":{"type":"agent_tool_call_upserted","data":{"agent":"a1","tool_call":{"id":"tc-1","kind":"reading","title":"read_file","status":"done","started_at":1}}}}"#;
        store
            .log()
            .db
            .execute(
                "INSERT INTO events (seq, at, event) VALUES (?1, 0, ?2)",
                params![snap_seq + 1, legacy_ev],
            )
            .unwrap();
        drop(store);

        let reopened = open(&dir);
        assert_eq!(reopened.snapshot().chat.messages.len(), 8);
        let page1 = reopened.chat_history_page(None, 3);
        assert_eq!(page1.total, 8);
        assert!(page1.has_more);
        let ids1: Vec<&str> = page1.messages.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids1, ["m5", "m6", "m7"]);

        let page2 = reopened.chat_history_page(Some("m5"), 3);
        assert!(page2.has_more);
        let ids2: Vec<&str> = page2.messages.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids2, ["m2", "m3", "m4"]);

        let page3 = reopened.chat_history_page(Some("m2"), 3);
        assert!(!page3.has_more);
        let ids3: Vec<&str> = page3.messages.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids3, ["m0", "m1"]);
    }
}
