use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use mh_core::{Hub, Presence};
use mh_i18n::Lang;
use mh_protocol::{AgentId, Event, WorkspaceState};
use mh_store::Store;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use tokio::sync::{broadcast, watch};
use tokio::time::{Instant, timeout_at};

use crate::auth::{self, Caller};
use crate::sockets::CallerSockets;

pub struct DaemonHub {
    pub sockets: CallerSockets,
    store: Arc<Store>,
    seats: Mutex<Seats>,
    unused_since: watch::Sender<Option<Instant>>,
    grants: Mutex<Grants>,
    loaded_grants: Mutex<HashSet<AgentId>>,
    grants_file: Option<PathBuf>,
    commands: watch::Sender<HashSet<AgentId>>,
}

#[derive(Default, Serialize, Deserialize)]
struct Grants {
    next: u64,
    held: HashMap<AgentId, Grant>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Grant {
    token: String,
    number: u64,
}

#[derive(Default)]
struct Seats {
    next: u64,
    taken: HashMap<u64, Presence>,
    in_use: HashSet<u64>,
}

pub struct Seat {
    hub: Arc<DaemonHub>,
    number: u64,
}

impl DaemonHub {
    #[cfg(test)]
    pub fn new(store: Arc<Store>) -> Self {
        Self::create(store, None)
    }

    pub fn with_grants_file(store: Arc<Store>, path: PathBuf) -> Self {
        Self::create(store, Some(path))
    }

    fn create(store: Arc<Store>, grants_file: Option<PathBuf>) -> Self {
        let mut grants = grants_file
            .as_deref()
            .and_then(load_grants)
            .unwrap_or_default();
        let before = grants.held.len();
        grants
            .held
            .retain(|id, _| !id.starts_with("oneshot-") && !id.starts_with("watcher-"));
        if grants.held.len() != before
            && let Some(path) = &grants_file
            && let Err(error) = save_grants(path, &grants)
        {
            tracing::warn!(%error, "cannot persist pruned agent grants");
        }
        let loaded_grants: HashSet<AgentId> = grants.held.keys().cloned().collect();
        Self {
            sockets: CallerSockets::default(),
            store,
            seats: Mutex::default(),
            unused_since: watch::Sender::new(Some(Instant::now())),
            grants: Mutex::new(grants),
            loaded_grants: Mutex::new(loaded_grants),
            grants_file,
            commands: watch::Sender::default(),
        }
    }

    pub fn prune_orphaned_grants(&self, keep: &HashSet<AgentId>) {
        let loaded = std::mem::take(&mut *self.loaded_grants.lock().expect("loaded grants"));
        if loaded.is_empty() {
            return;
        }
        let removed: Vec<(AgentId, u64)> = {
            let mut grants = self.grants();
            let dead: Vec<(AgentId, u64)> = grants
                .held
                .iter()
                .filter(|(id, _)| {
                    loaded.contains(*id) && id.as_str() != mh_runtime::CHIEF && !keep.contains(*id)
                })
                .map(|(id, grant)| (id.clone(), grant.number))
                .collect();
            if dead.is_empty() {
                return;
            }
            for (id, _) in &dead {
                grants.held.remove(id);
            }
            if let Some(path) = &self.grants_file
                && let Err(error) = save_grants(path, &grants)
            {
                tracing::warn!(%error, "cannot persist pruned agent grants");
            }
            dead
        };
        for (id, grant) in removed {
            self.sockets.cut(&Caller::Agent { id, grant });
        }
    }

    pub fn clear_grants(&self) {
        let removed: Vec<(AgentId, u64)> = {
            let mut grants = self.grants();
            let dead = grants
                .held
                .drain()
                .map(|(id, grant)| (id, grant.number))
                .collect();
            if let Some(path) = &self.grants_file {
                let _ = fs::remove_file(path);
            }
            dead
        };
        for (id, grant) in removed {
            self.sockets.cut(&Caller::Agent { id, grant });
        }
    }

    pub fn commands(&self) -> watch::Receiver<HashSet<AgentId>> {
        self.commands.subscribe()
    }

    pub fn join(self: &Arc<Self>, presence: Presence) -> Seat {
        let mut seats = self.seats();
        let number = seats.next;
        seats.next += 1;
        seats
            .taken
            .retain(|_, taken| taken.client_id != presence.client_id);
        seats.taken.insert(number, presence);
        Seat {
            hub: self.clone(),
            number,
        }
    }

    pub async fn until_unused_for(&self, quiet: Duration) {
        let mut unused = self.unused_since.subscribe();
        loop {
            let since = *unused.borrow_and_update();
            let changed = unused.changed();
            let changed = match since {
                Some(since) => timeout_at(since + quiet, changed).await,
                None => Ok(changed.await),
            };
            match changed {
                Ok(changed) => changed.expect("the hub outlives its waiters"),
                Err(_) => return,
            }
        }
    }

    fn note_use(&self, seat: u64, in_use: bool) {
        let mut seats = self.seats();
        if let Some(presence) = seats.taken.get_mut(&seat) {
            presence.active = in_use;
        }
        if in_use {
            seats.in_use.insert(seat);
        } else {
            seats.in_use.remove(&seat);
        }
        let is_unused = seats.in_use.is_empty();
        self.unused_since.send_if_modified(|since| {
            let changed = is_unused != since.is_some();
            if changed {
                *since = is_unused.then(Instant::now);
            }
            changed
        });
    }

    pub fn agent_with_token(&self, given: &str) -> Option<Caller> {
        let grants = self.grants();
        let matches = |grant: &Grant| grant.token.as_bytes().ct_eq(given.as_bytes()).into();
        let mut found = grants.held.iter().filter(|(_, grant)| matches(grant));
        found.next().map(|(id, grant)| Caller::Agent {
            id: id.clone(),
            grant: grant.number,
        })
    }

    pub fn is_granted(&self, agent: &str, number: u64) -> bool {
        let grants = self.grants();
        let held = grants.held.get(agent);
        held.is_some_and(|grant| grant.number == number)
    }

    fn grants(&self) -> MutexGuard<'_, Grants> {
        self.grants.lock().expect("no code panics with the grants")
    }

    fn seats(&self) -> MutexGuard<'_, Seats> {
        self.seats.lock().expect("no code panics with the seats")
    }
}

impl Seat {
    pub fn set_active(&self, active: bool) {
        self.hub.note_use(self.number, active);
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        self.hub.note_use(self.number, false);
        self.hub.seats().taken.remove(&self.number);
    }
}

impl Hub for DaemonHub {
    fn emit(&self, event: Event) {
        self.store.emit(event);
    }

    fn snapshot(&self) -> WorkspaceState {
        self.store.snapshot()
    }

    fn subscribe(&self) -> broadcast::Receiver<Arc<(u64, Event)>> {
        self.store.subscribe()
    }

    fn lang(&self) -> Lang {
        self.store.lang()
    }

    fn presence(&self) -> Vec<Presence> {
        self.seats().taken.values().cloned().collect()
    }

    fn owner_is_here(&self) -> bool {
        !self.seats().in_use.is_empty()
    }

    fn issue_agent_token(&self, agent: &str) -> Option<String> {
        let mut grants = self.grants();
        if let Some(grant) = grants.held.get(agent) {
            return Some(grant.token.clone());
        }
        let token = auth::random_hex::<32>()
            .inspect_err(|error| tracing::error!(%error, "cannot issue an agent token"))
            .ok()?;
        let grant = Grant {
            token: token.clone(),
            number: grants.next,
        };
        grants.next += 1;
        grants.held.insert(agent.into(), grant);
        if let Some(path) = &self.grants_file
            && let Err(error) = save_grants(path, &grants)
        {
            tracing::warn!(%error, "cannot persist agent grants");
        }
        Some(token)
    }

    fn revoke_agent_token(&self, agent: &str) {
        let Some(revoked) = ({
            let mut grants = self.grants();
            let removed = grants.held.remove(agent);
            if removed.is_some()
                && let Some(path) = &self.grants_file
                && let Err(error) = save_grants(path, &grants)
            {
                tracing::warn!(%error, "cannot persist agent grants");
            }
            removed
        }) else {
            return;
        };
        self.sockets.cut(&Caller::Agent {
            id: agent.into(),
            grant: revoked.number,
        });
    }

    fn keeps_a_command(&self, agent: &str, alive: bool) {
        self.commands.send_if_modified(|commands| match alive {
            true => commands.insert(agent.into()),
            false => commands.remove(agent),
        });
    }
}

fn load_grants(path: &std::path::Path) -> Option<Grants> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "cannot read agent grants");
            return None;
        }
    };
    serde_json::from_slice(&bytes)
        .inspect_err(|error| tracing::warn!(%error, path = %path.display(), "invalid agent grants"))
        .ok()
}

fn save_grants(path: &std::path::Path, grants: &Grants) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec(grants).map_err(std::io::Error::other)?;
    let suffix = getrandom::u64().unwrap_or(0);
    let tmp = path.with_extension(format!("json.tmp.{suffix:016x}"));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use mh_core::Sender;
    use mh_protocol::envelope::ClientKind;

    use super::*;

    fn phone(client_id: &str) -> Presence {
        Presence {
            client_id: client_id.into(),
            client: ClientKind::Mobile,
            device: Some("iphone".into()),
            active: false,
        }
    }

    #[test]
    fn an_agent_has_one_token_until_it_is_revoked() {
        let hub = DaemonHub::new(Arc::new(Store::in_memory().unwrap()));
        let nico = hub.issue_agent_token("nico").unwrap();
        assert_eq!(nico.len(), 64);
        assert_eq!(hub.issue_agent_token("nico").unwrap(), nico);
        let chief = hub.issue_agent_token("chief").unwrap();
        assert_ne!(chief, nico);
        let caller = hub.agent_with_token(&nico).unwrap();
        assert_eq!(caller.sender(), Sender::Agent("nico".into()));
        let Caller::Agent { grant, .. } = caller else {
            panic!("expected an agent");
        };
        assert!(hub.is_granted("nico", grant));

        hub.revoke_agent_token("nico");
        assert_eq!(hub.agent_with_token(&nico), None);
        assert!(!hub.is_granted("nico", grant));
        assert!(hub.agent_with_token(&chief).is_some());
        assert_ne!(hub.issue_agent_token("nico").unwrap(), nico);
        assert_eq!(hub.agent_with_token(&nico), None);
        assert!(!hub.is_granted("nico", grant));
    }

    #[test]
    fn the_owner_is_here_in_any_window_of_a_client() {
        let hub = Arc::new(DaemonHub::new(Arc::new(Store::in_memory().unwrap())));
        let first = hub.join(phone("a"));
        let second = hub.join(phone("a"));
        assert!(!hub.owner_is_here());
        first.set_active(true);
        assert!(hub.owner_is_here());
        second.set_active(true);
        drop(first);
        assert!(hub.owner_is_here());
        drop(second);
        assert!(!hub.owner_is_here());
    }

    #[test]
    fn a_reconnected_client_leaves_its_dead_seat() {
        let hub = Arc::new(DaemonHub::new(Arc::new(Store::in_memory().unwrap())));
        let dead = hub.join(phone("a"));
        dead.set_active(true);
        let _other = hub.join(phone("b"));
        let alive = hub.join(phone("a"));
        assert_eq!(hub.presence().len(), 2);
        assert!(hub.presence().iter().all(|p| !p.active));
        dead.set_active(true);
        drop(dead);
        assert_eq!(hub.presence().len(), 2);
        assert!(hub.presence().iter().all(|p| !p.active));
        drop(alive);
        assert_eq!(hub.presence(), [phone("b")]);
    }

    #[test]
    fn persisted_agent_grants_survive_reload_and_prune_ephemeral_and_revoked() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("agent-grants.json");
        let store = Arc::new(Store::in_memory().unwrap());
        let hub = DaemonHub::with_grants_file(store.clone(), file.clone());

        let chief = hub.issue_agent_token("chief").unwrap();
        let nico = hub.issue_agent_token("nico").unwrap();
        let temp = hub.issue_agent_token("oneshot-123").unwrap();
        let watch = hub.issue_agent_token("watcher-456").unwrap();
        let Caller::Agent {
            grant: nico_grant, ..
        } = hub.agent_with_token(&nico).unwrap()
        else {
            panic!("expected agent caller");
        };

        let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        // Reloading preserves chief + nico with same tokens and prunes oneshot/watcher grants.
        let reloaded = DaemonHub::with_grants_file(store.clone(), file.clone());
        assert_eq!(reloaded.issue_agent_token("chief").unwrap(), chief);
        assert_eq!(reloaded.issue_agent_token("nico").unwrap(), nico);
        assert!(reloaded.is_granted("nico", nico_grant));
        assert_eq!(reloaded.agent_with_token(&temp), None);
        assert_eq!(reloaded.agent_with_token(&watch), None);

        // New grants get strictly higher numbers even across reload.
        let next = reloaded.issue_agent_token("sara").unwrap();
        let Caller::Agent {
            grant: sara_grant, ..
        } = reloaded.agent_with_token(&next).unwrap()
        else {
            panic!("expected agent caller");
        };
        assert!(sara_grant > nico_grant);

        // Revoking removes from disk so a later reload rejects the old token.
        reloaded.revoke_agent_token("nico");
        let after_revoke = DaemonHub::with_grants_file(store, file);
        assert_eq!(after_revoke.agent_with_token(&nico), None);
        assert!(!after_revoke.is_granted("nico", nico_grant));
        assert!(after_revoke.agent_with_token(&chief).is_some());
        assert!(after_revoke.agent_with_token(&next).is_some());

        // Pruning orphaned grants keeps chief and explicitly listed IDs only.
        after_revoke.prune_orphaned_grants(&HashSet::new());
        assert!(after_revoke.agent_with_token(&chief).is_some());
        assert_eq!(after_revoke.agent_with_token(&next), None);
    }
}
