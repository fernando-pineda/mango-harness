use serde::{Deserialize, Serialize};

use crate::{ProjectId, UnixMs};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub theme: Theme,
    pub auto_update: bool,
    pub unified_sync: bool,
    pub language: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Avatar {
    pub expression: String,
    pub shape: String,
    pub color: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SelfLearning {
    pub enabled: bool,
    pub provider: String,
    pub model: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chief {
    pub name: String,
    pub avatar: Avatar,
    pub provider: String,
    pub effort: String,
    pub instructions: String,
    pub self_learning: SelfLearning,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentProfile {
    pub id: String,
    pub name: String,
    pub avatar: Avatar,
    pub provider: String,
    pub model: String,
    pub effort: String,
    pub instructions: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_project: Option<ProjectId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub id: ProjectId,
    pub name: String,
    pub path: String,
    pub instructions: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub text: String,
    pub skill_path: String,
    pub skill_enabled: bool,
    pub auto_compact: bool,
    pub compact_threshold_pct: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderConfig {
    pub id: String,
    pub enabled: bool,
    pub command: String,
    pub default_model: String,
    pub default_effort: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserSettings {
    pub shared_profile: bool,
    pub home_url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shortcut {
    pub action: String,
    pub keys: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub paired_at: UnixMs,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub general: General,
    pub chief: Chief,
    #[serde(default)]
    pub agents: Vec<AgentProfile>,
    pub projects: Vec<Project>,
    pub rules: Rules,
    pub providers: Vec<ProviderConfig>,
    pub browser: BrowserSettings,
    pub shortcuts: Vec<Shortcut>,
    pub devices: Vec<Device>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Command {
    SetGeneral(General),
    SetChief(Chief),
    UpsertAgent(AgentProfile),
    RemoveAgent { id: String },
    UpsertProject(Project),
    RemoveProject { id: ProjectId },
    SetRules(Rules),
    SetProvider(ProviderConfig),
    SetBrowser(BrowserSettings),
    RevokeDevice { id: String },
}

impl Command {
    pub fn event(&self) -> Event {
        match self.clone() {
            Self::SetGeneral(general) => Event::General(general),
            Self::SetChief(chief) => Event::Chief(chief),
            Self::UpsertAgent(agent) => Event::AgentUpserted(Box::new(agent)),
            Self::RemoveAgent { id } => Event::AgentRemoved { id },
            Self::UpsertProject(project) => Event::ProjectUpserted(project),
            Self::RemoveProject { id } => Event::ProjectRemoved { id },
            Self::SetRules(rules) => Event::Rules(rules),
            Self::SetProvider(provider) => Event::Provider(provider),
            Self::SetBrowser(browser) => Event::Browser(browser),
            Self::RevokeDevice { id } => Event::DeviceRevoked { id },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    General(General),
    Chief(Chief),
    AgentUpserted(Box<AgentProfile>),
    AgentRemoved { id: String },
    ProjectUpserted(Project),
    ProjectRemoved { id: ProjectId },
    Rules(Rules),
    Provider(ProviderConfig),
    Browser(BrowserSettings),
    DevicePaired(Device),
    DeviceRevoked { id: String },
}

impl State {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::General(g) => self.general = g.clone(),
            Event::Chief(c) => self.chief = c.clone(),
            Event::AgentUpserted(a) => match self.agents.iter_mut().find(|x| x.id == a.id) {
                Some(x) => *x = (**a).clone(),
                None => self.agents.push((**a).clone()),
            },
            Event::AgentRemoved { id } => self.agents.retain(|a| &a.id != id),
            Event::ProjectUpserted(p) => match self.projects.iter_mut().find(|x| x.id == p.id) {
                Some(x) => *x = p.clone(),
                None => self.projects.push(p.clone()),
            },
            Event::ProjectRemoved { id } => self.projects.retain(|p| &p.id != id),
            Event::Rules(r) => self.rules = r.clone(),
            Event::Provider(p) => match self.providers.iter_mut().find(|x| x.id == p.id) {
                Some(x) => *x = p.clone(),
                None => self.providers.push(p.clone()),
            },
            Event::Browser(b) => self.browser = b.clone(),
            Event::DevicePaired(d) => match self.devices.iter_mut().find(|x| x.id == d.id) {
                Some(x) => *x = d.clone(),
                None => self.devices.push(d.clone()),
            },
            Event::DeviceRevoked { id } => self.devices.retain(|d| &d.id != id),
        }
    }
}
