use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use mh_core::{Hub, Presence};
use mh_protocol::{Event, WorkspaceState};
use mh_store::Store;
use tokio::sync::broadcast;

pub struct DaemonHub {
    store: Arc<Store>,
    seats: Mutex<Seats>,
}

#[derive(Default)]
struct Seats {
    next: u64,
    taken: HashMap<u64, Presence>,
}

pub struct Seat {
    hub: Arc<DaemonHub>,
    number: u64,
}

impl DaemonHub {
    pub fn new(store: Arc<Store>) -> Self {
        Self {
            store,
            seats: Mutex::default(),
        }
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

    fn seats(&self) -> MutexGuard<'_, Seats> {
        self.seats.lock().expect("no code panics with the seats")
    }
}

impl Seat {
    pub fn set_active(&self, active: bool) {
        if let Some(presence) = self.hub.seats().taken.get_mut(&self.number) {
            presence.active = active;
        }
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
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

    fn presence(&self) -> Vec<Presence> {
        self.seats().taken.values().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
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
