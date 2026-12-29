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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCommand {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_hint: Option<String>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<ProviderCommand>,
    pub usage: Option<Usage>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RegistryEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub command: String,
    #[serde(default)]
    pub installed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_available: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub providers: Vec<Provider>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub registry: Vec<RegistryEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry_synced_at: Option<UnixMs>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Command {
    RefreshUsage,
    SyncRegistry,
    InstallRegistryProvider { id: String },
    UpdateRegistryProvider { id: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    ProviderUpserted(Provider),
    RegistrySynced {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<String>,
        synced_at: UnixMs,
        entries: Vec<RegistryEntry>,
    },
}

pub fn canonical_id(id: &str) -> &str {
    match id {
        "fireworks" => "opencode",
        other => other,
    }
}

fn normalize_provider(mut provider: Provider) -> Provider {
    let canonical = canonical_id(&provider.id);
    if canonical != provider.id {
        provider.id = canonical.to_owned();
        if provider.label.is_empty() || provider.label.eq_ignore_ascii_case("fireworks") {
            provider.label = "OpenCode".to_owned();
        }
    }
    provider
}

impl State {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::ProviderUpserted(p) => {
                let normalized = normalize_provider(p.clone());
                let mut replaced = false;
                let mut next = Vec::with_capacity(self.providers.len() + 1);
                for existing in self.providers.drain(..) {
                    if canonical_id(&existing.id) == normalized.id {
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
            Event::RegistrySynced {
                version,
                synced_at,
                entries,
            } => {
                self.registry_version = version.clone();
                self.registry_synced_at = Some(*synced_at);
                self.registry = entries.clone();
            }
        }
    }

    pub fn normalize(&mut self) {
        let mut out: Vec<(Provider, bool)> = Vec::with_capacity(self.providers.len());
        for raw in self.providers.drain(..) {
            let is_canonical = raw.id == canonical_id(&raw.id);
            let provider = normalize_provider(raw);
            if let Some((existing, existing_canonical)) =
                out.iter_mut().find(|(x, _)| x.id == provider.id)
            {
                if is_canonical && !*existing_canonical {
                    *existing = provider;
                    *existing_canonical = true;
                }
            } else {
                out.push((provider, is_canonical));
            }
        }
        self.providers = out.into_iter().map(|(p, _)| p).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(id: &str, label: &str, available: bool, models: &[&str]) -> Provider {
        Provider {
            id: id.into(),
            label: label.into(),
            available,
            models: models.iter().map(|m| (*m).into()).collect(),
            model_names: BTreeMap::new(),
            efforts: Vec::new(),
            commands: Vec::new(),
            usage: None,
        }
    }

    #[test]
    fn provider_from_before_commands_still_opens() {
        let legacy = serde_json::json!({
            "id": "anthropic",
            "label": "Anthropic",
            "available": true,
            "models": ["claude-sonnet"],
            "usage": null,
        });
        let opened: Provider = serde_json::from_value(legacy).unwrap();
        assert!(opened.commands.is_empty());

        let with_cmd = serde_json::json!({
            "id": "anthropic",
            "label": "Anthropic",
            "available": true,
            "models": [],
            "commands": [{ "name": "compact", "description": "Compact context", "input_hint": "[notes]" }],
            "usage": null,
        });
        let parsed: Provider = serde_json::from_value(with_cmd).unwrap();
        assert_eq!(
            parsed.commands,
            vec![ProviderCommand {
                name: "compact".into(),
                description: "Compact context".into(),
                input_hint: Some("[notes]".into()),
            }]
        );
    }

    #[test]
    fn normalize_merges_legacy_fireworks_into_opencode() {
        let mut state = State {
            providers: vec![
                provider("anthropic", "Anthropic", true, &["claude-sonnet"]),
                provider("fireworks", "Fireworks", false, &[]),
                provider("opencode", "OpenCode", true, &["openai/gpt-5"]),
            ],
            ..State::default()
        };
        state.normalize();
        assert_eq!(state.providers.len(), 2);
        assert_eq!(state.providers[1].id, "opencode");
        assert_eq!(state.providers[1].label, "OpenCode");
        assert!(state.providers[1].available);
        assert_eq!(state.providers[1].models, vec!["openai/gpt-5"]);
    }

    #[test]
    fn normalize_renames_solo_legacy_fireworks() {
        let mut state = State {
            providers: vec![provider("fireworks", "Fireworks", true, &["m1"])],
            ..State::default()
        };
        state.normalize();
        assert_eq!(state.providers.len(), 1);
        assert_eq!(state.providers[0].id, "opencode");
        assert_eq!(state.providers[0].label, "OpenCode");
    }

    #[test]
    fn apply_replaces_legacy_fireworks_when_opencode_arrives() {
        let mut state = State {
            providers: vec![provider("fireworks", "Fireworks", false, &[])],
            ..State::default()
        };
        state.apply(&Event::ProviderUpserted(provider(
            "opencode",
            "OpenCode",
            true,
            &["openai/gpt-5"],
        )));
        assert_eq!(state.providers.len(), 1);
        assert_eq!(state.providers[0].id, "opencode");
        assert!(state.providers[0].available);
    }
}
