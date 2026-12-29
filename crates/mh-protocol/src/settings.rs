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

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub text: String,
    pub skill_path: String,
    pub skill_enabled: bool,
    pub auto_compact: bool,
    pub compact_threshold_pct: u8,
    #[serde(default = "default_true")]
    pub override_local_setup: bool,
    #[serde(default = "default_true")]
    pub auto_update_providers: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            text: String::new(),
            skill_path: String::new(),
            skill_enabled: false,
            auto_compact: false,
            compact_threshold_pct: 0,
            override_local_setup: true,
            auto_update_providers: true,
        }
    }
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

fn normalize_provider_id(id: &mut String) {
    let canonical = crate::providers::canonical_id(id);
    if canonical != id {
        *id = canonical.to_owned();
    }
}

fn normalize_provider_config(mut config: ProviderConfig) -> ProviderConfig {
    normalize_provider_id(&mut config.id);
    config
}

fn merge_provider_config(target: &mut ProviderConfig, fallback: &ProviderConfig) {
    if target.command.is_empty() && !fallback.command.is_empty() {
        target.command = fallback.command.clone();
    }
    if target.default_model.is_empty() && !fallback.default_model.is_empty() {
        target.default_model = fallback.default_model.clone();
    }
    if target.default_effort.is_empty() && !fallback.default_effort.is_empty() {
        target.default_effort = fallback.default_effort.clone();
    }
}

impl State {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::General(g) => self.general = g.clone(),
            Event::Chief(c) => {
                let mut chief = c.clone();
                normalize_provider_id(&mut chief.provider);
                normalize_provider_id(&mut chief.self_learning.provider);
                self.chief = chief;
            }
            Event::AgentUpserted(a) => {
                let mut agent = (**a).clone();
                normalize_provider_id(&mut agent.provider);
                match self.agents.iter_mut().find(|x| x.id == agent.id) {
                    Some(x) => *x = agent,
                    None => self.agents.push(agent),
                }
            }
            Event::AgentRemoved { id } => self.agents.retain(|a| &a.id != id),
            Event::ProjectUpserted(p) => match self.projects.iter_mut().find(|x| x.id == p.id) {
                Some(x) => *x = p.clone(),
                None => self.projects.push(p.clone()),
            },
            Event::ProjectRemoved { id } => self.projects.retain(|p| &p.id != id),
            Event::Rules(r) => self.rules = r.clone(),
            Event::Provider(p) => {
                let normalized = normalize_provider_config(p.clone());
                let mut replaced = false;
                let mut next = Vec::with_capacity(self.providers.len() + 1);
                for existing in self.providers.drain(..) {
                    if crate::providers::canonical_id(&existing.id) == normalized.id {
                        if !replaced {
                            next.push(normalized.clone());
                            replaced = true;
                        }
                    } else {
                        next.push(existing);
                    }
                }
                if !replaced {
                    next.push(normalized);
                }
                self.providers = next;
            }
            Event::Browser(b) => self.browser = b.clone(),
            Event::DevicePaired(d) => match self.devices.iter_mut().find(|x| x.id == d.id) {
                Some(x) => *x = d.clone(),
                None => self.devices.push(d.clone()),
            },
            Event::DeviceRevoked { id } => self.devices.retain(|d| &d.id != id),
        }
    }

    pub fn normalize(&mut self) {
        normalize_provider_id(&mut self.chief.provider);
        normalize_provider_id(&mut self.chief.self_learning.provider);
        for agent in &mut self.agents {
            normalize_provider_id(&mut agent.provider);
        }
        let mut out: Vec<(ProviderConfig, bool)> = Vec::with_capacity(self.providers.len());
        for raw in self.providers.drain(..) {
            let is_canonical = raw.id == crate::providers::canonical_id(&raw.id);
            let config = normalize_provider_config(raw);
            if let Some((existing, existing_canonical)) =
                out.iter_mut().find(|(x, _)| x.id == config.id)
            {
                if is_canonical && !*existing_canonical {
                    let mut merged = config;
                    merge_provider_config(&mut merged, existing);
                    *existing = merged;
                    *existing_canonical = true;
                } else {
                    merge_provider_config(existing, &config);
                }
            } else {
                out.push((config, is_canonical));
            }
        }
        self.providers = out.into_iter().map(|(p, _)| p).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_deduplicates_fireworks_and_opencode_configs() {
        let mut state = State {
            chief: Chief {
                provider: "fireworks".into(),
                self_learning: SelfLearning {
                    enabled: true,
                    provider: "fireworks".into(),
                    model: "m1".into(),
                },
                ..Chief::default()
            },
            agents: vec![AgentProfile {
                id: "builder".into(),
                provider: "fireworks".into(),
                ..AgentProfile::default()
            }],
            providers: vec![
                ProviderConfig {
                    id: "fireworks".into(),
                    enabled: true,
                    command: "opencode acp".into(),
                    default_model: "legacy-model".into(),
                    default_effort: "medium".into(),
                },
                ProviderConfig {
                    id: "opencode".into(),
                    enabled: true,
                    command: String::new(),
                    default_model: "new-model".into(),
                    default_effort: String::new(),
                },
            ],
            ..State::default()
        };
        state.normalize();
        assert_eq!(state.chief.provider, "opencode");
        assert_eq!(state.chief.self_learning.provider, "opencode");
        assert_eq!(state.agents[0].provider, "opencode");
        assert_eq!(state.providers.len(), 1);
        assert_eq!(state.providers[0].id, "opencode");
        assert_eq!(state.providers[0].command, "opencode acp");
        assert_eq!(state.providers[0].default_model, "new-model");
        assert_eq!(state.providers[0].default_effort, "medium");
    }

    #[test]
    fn rules_preserve_legacy_skill_fields_and_default_when_omitted() {
        let minimal: Rules = serde_json::from_str(
            r#"{"text":"Work cleanly","auto_compact":true,"compact_threshold_pct":80}"#,
        )
        .unwrap();
        assert_eq!(minimal.text, "Work cleanly");
        assert_eq!(minimal.skill_path, "");
        assert!(!minimal.skill_enabled);
        assert!(minimal.auto_compact);
        assert_eq!(minimal.compact_threshold_pct, 80);
        assert!(minimal.override_local_setup);
        assert!(minimal.auto_update_providers);

        let legacy_json = r#"{"text":"Work cleanly","skill_path":"~/skills/chief/SKILL.md","skill_enabled":true,"auto_compact":true,"compact_threshold_pct":85,"override_local_setup":false}"#;
        let legacy: Rules = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(legacy.skill_path, "~/skills/chief/SKILL.md");
        assert!(legacy.skill_enabled);
        assert!(!legacy.override_local_setup);
        let roundtrip: Rules =
            serde_json::from_str(&serde_json::to_string(&legacy).unwrap()).unwrap();
        assert_eq!(roundtrip, legacy);
    }
}
