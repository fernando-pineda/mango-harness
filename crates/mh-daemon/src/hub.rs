use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use mh_core::{Hub, Presence};
use mh_i18n::Lang;
use mh_protocol::{AgentId, Event, WorkspaceState};
use mh_store::Store;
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
    commands: watch::Sender<HashSet<AgentId>>,
}

#[derive(Default)]
struct Grants {
    next: u64,
    held: HashMap<AgentId, Grant>,
}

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
    pub fn new(store: Arc<Store>) -> Self {
        Self {
            sockets: CallerSockets::default(),
            store,
            seats: Mutex::default(),
            unused_since: watch::Sender::new(Some(Instant::now())),
            grants: Mutex::default(),
            commands: watch::Sender::default(),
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
        Some(token)
    }

    fn revoke_agent_token(&self, agent: &str) {
        let Some(revoked) = self.grants().held.remove(agent) else {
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
}
