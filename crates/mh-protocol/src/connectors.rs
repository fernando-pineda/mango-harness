use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    Remote,
    Stdio,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub endpoint: String,
    pub transport: Transport,
    pub connected: bool,
    pub exposed: bool,
    pub summary: String,
    pub tools: Vec<Tool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GatewayStatus {
    #[default]
    Starting,
    Ready,
    Down,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub gateway_url: String,
    pub status: GatewayStatus,
    pub servers: Vec<Server>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Command {
    Connect {
        server: String,
    },
    Disconnect {
        server: String,
    },
    AddServer {
        name: Option<String>,
        target: String,
    },
    SetExposed {
        server: String,
        exposed: bool,
    },
    SetToolEnabled {
        server: String,
        tool: String,
        enabled: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    Gateway { url: String, status: GatewayStatus },
    ServerUpserted(Server),
    ServerRemoved { id: String },
}

impl State {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::Gateway { url, status } => {
                self.gateway_url = url.clone();
                self.status = *status;
            }
            Event::ServerUpserted(s) => match self.servers.iter_mut().find(|x| x.id == s.id) {
                Some(x) => *x = s.clone(),
                None => self.servers.push(s.clone()),
            },
            Event::ServerRemoved { id } => self.servers.retain(|s| &s.id != id),
        }
    }
}
