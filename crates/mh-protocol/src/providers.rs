use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::UnixMs;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageWindow {
    pub label: String,
    pub used_pct: u8,
    pub window: String,
    pub resets_at: Option<UnixMs>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub used_pct: u8,
    pub window: String,
    pub resets_at: Option<UnixMs>,
    #[serde(default)]
    pub windows: Vec<UsageWindow>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Provider {
    pub id: String,
    pub label: String,
    pub available: bool,
    pub models: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_names: BTreeMap<String, String>,
    #[serde(default)]
    pub efforts: Vec<String>,
    pub usage: Option<Usage>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub providers: Vec<Provider>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Command {
    RefreshUsage,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    ProviderUpserted(Provider),
}

impl State {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::ProviderUpserted(p) => match self.providers.iter_mut().find(|x| x.id == p.id) {
                Some(x) => *x = p.clone(),
                None => self.providers.push(p.clone()),
            },
        }
    }
}
