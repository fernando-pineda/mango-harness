use mh_protocol::{Command, Event, WorkspaceState};

pub struct Client {
    state: WorkspaceState,
    outbox: Vec<Command>,
}

impl Client {
    pub fn offline(state: WorkspaceState) -> Self {
        Self {
            state,
            outbox: Vec::new(),
        }
    }

    pub fn state(&self) -> &WorkspaceState {
        &self.state
    }

    pub fn send(&mut self, command: Command) {
        self.outbox.push(command);
    }

    pub fn poll(&mut self) -> Vec<Event> {
        Vec::new()
    }
}
