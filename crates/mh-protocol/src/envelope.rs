use serde::{Deserialize, Serialize};

use crate::{
    UnixMs, agents, browser, chat, connectors, journeys, learning, providers, push, settings,
    state::WorkspaceState,
};

pub const MAX_MESSAGE_BYTES: usize = 64 << 20;

pub const BUILD: &str = match option_env!("MH_BUILD") {
    Some(build) => build,
    None => concat!(env!("CARGO_PKG_VERSION"), "-dev"),
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "domain", content = "command", rename_all = "snake_case")]
pub enum Command {
    Chat(chat::Command),
    Agents(agents::Command),
    Providers(providers::Command),
    Learning(learning::Command),
    Connectors(connectors::Command),
    Browser(browser::Command),
    Settings(settings::Command),
    Journeys(journeys::Command),
    Push(push::Command),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "domain", content = "event", rename_all = "snake_case")]
pub enum Event {
    Chat(chat::Event),
    Agents(agents::Event),
    Providers(providers::Event),
    Learning(learning::Event),
    Connectors(connectors::Event),
    Browser(browser::Event),
    Settings(settings::Event),
    Journeys(journeys::Event),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientKind {
    Desktop,
    Mobile,
    Cli,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMsg {
    Hello {
        protocol: u32,
        build: String,
        client: ClientKind,
        client_id: String,
        last_seq: Option<u64>,
    },
    Command {
        id: u64,
        command: Command,
    },
    RequestPairing {
        id: u64,
    },
    SetActive {
        active: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMsg {
    Welcome {
        protocol: u32,
        build: String,
    },
    UpdateRequired {
        build: String,
    },
    Snapshot {
        seq: u64,
        state: Box<WorkspaceState>,
    },
    Event {
        seq: u64,
        event: Event,
    },
    Reply {
        id: u64,
        error: Option<String>,
    },
    PairingLink {
        id: u64,
        link: String,
        expires_at: UnixMs,
    },
}
