pub mod agents;
pub mod browser;
pub mod chat;
pub mod connectors;
pub mod envelope;
pub mod history;
pub mod journeys;
pub mod learning;
pub mod providers;
pub mod push;
pub mod settings;
pub mod state;

pub use envelope::{ClientMsg, Command, Event, ServerMsg};
pub use state::WorkspaceState;

pub const PROTOCOL_VERSION: u32 = 2;

pub type AgentId = String;
pub type GroupId = String;
pub type MessageId = String;
pub type ProjectId = String;
pub type UnixMs = i64;
