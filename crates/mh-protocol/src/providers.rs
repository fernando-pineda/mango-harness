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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnavailableCode {
    Disabled,
    NotSupported,
    NotInstalled,
    InvalidCommand,
    CustomCommand,
    OldCli,
    SignInRequired,
    TimedOut,
    NoModels,
    StartFailed,
    RulesFailed,
    Refused,
    Failed,
    #[default]
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UnavailableReason {
    pub code: UnavailableCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reported: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needed: Option<String>,
}

fn contains_internal_jargon(text: &str) -> bool {
    text.as_bytes()
        .windows(3)
        .any(|window| window.eq_ignore_ascii_case(b"acp"))
}

fn trim_opt(value: Option<String>) -> Option<String> {
    let trimmed = value?.trim().to_owned();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn sanitize_message(value: Option<String>) -> Option<String> {
    let trimmed = trim_opt(value)?;
    (!contains_internal_jargon(&trimmed)).then_some(trimmed)
}

impl UnavailableReason {
    pub fn new(code: UnavailableCode) -> Self {
        Self {
            code,
            message: None,
            reported: None,
            needed: None,
        }
    }

    pub fn old_cli(reported: impl Into<String>, needed: impl Into<String>) -> Self {
        Self {
            code: UnavailableCode::OldCli,
            message: None,
            reported: trim_opt(Some(reported.into())),
            needed: trim_opt(Some(needed.into())),
        }
    }

    pub fn with_message(code: UnavailableCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: sanitize_message(Some(message.into())),
            reported: None,
            needed: None,
        }
    }

    pub fn sanitize(mut self) -> Self {
        self.message = sanitize_message(self.message);
        self.reported = trim_opt(self.reported);
        self.needed = trim_opt(self.needed);
        self
    }

    pub fn safe_message(&self) -> Option<&str> {
        let trimmed = self.message.as_deref()?.trim();
        if trimmed.is_empty() || contains_internal_jargon(trimmed) {
            None
        } else {
            Some(trimmed)
        }
    }

    pub fn cli_summary(&self) -> String {
        match self.code {
            UnavailableCode::Disabled => "turned off in Settings".into(),
            UnavailableCode::NotSupported => {
                "not yet supported (CLI cannot take session rules yet)".into()
            }
            UnavailableCode::NotInstalled => "CLI not installed".into(),
            UnavailableCode::InvalidCommand => "command has an unclosed quote".into(),
            UnavailableCode::CustomCommand => "only starts with its default command".into(),
            UnavailableCode::OldCli => match (
                self.reported
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
                self.needed
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
            ) {
                (Some(r), Some(n)) => format!("CLI v{r} is too old (needs v{n}+)"),
                _ => "CLI version is too old".into(),
            },
            UnavailableCode::SignInRequired => "sign in with its CLI".into(),
            UnavailableCode::TimedOut => "did not respond in time; check CLI sign-in".into(),
            UnavailableCode::NoModels => "no models available; check CLI key".into(),
            UnavailableCode::StartFailed => "CLI failed to start".into(),
            UnavailableCode::RulesFailed => "session rules could not be applied".into(),
            UnavailableCode::Refused => {
                if let Some(msg) = self.safe_message() {
                    format!("provider refused request: {msg}")
                } else {
                    "provider refused the request".into()
                }
            }
            UnavailableCode::Failed => self
                .safe_message()
                .map(str::to_owned)
                .unwrap_or_else(|| "failed to respond".into()),
            UnavailableCode::Unknown => self
                .safe_message()
                .map(str::to_owned)
                .unwrap_or_else(|| "unavailable".into()),
        }
    }
}

pub const CANONICAL_EFFORT_ORDER: &[&str] = &[
    "none",
    "minimal",
    "low",
    "medium",
    "high",
    "xhigh",
    "max",
    "ultra",
    "persistent",
];

pub const DEFAULT_EFFORTS: &[&str] = &["low", "medium", "high", "xhigh"];

const EFFORT_SUFFIXES: &[&str] = &[
    "minimal",
    "low",
    "medium",
    "high",
    "xhigh",
    "max",
    "ultra",
    "persistent",
];

pub fn canonical_effort_rank(level: &str) -> usize {
    CANONICAL_EFFORT_ORDER
        .iter()
        .position(|known| known.eq_ignore_ascii_case(level))
        .unwrap_or(CANONICAL_EFFORT_ORDER.len())
}

pub fn normalize_efforts<I, S>(raw: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut deduped: Vec<String> = Vec::new();
    for item in raw {
        let trimmed = item.as_ref().trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("default") {
            continue;
        }
        if !deduped
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(trimmed))
        {
            deduped.push(trimmed.to_owned());
        }
    }
    deduped.sort_by_key(|level| canonical_effort_rank(level));
    deduped
}

pub fn split_effort_suffix(id: &str) -> Option<(&str, &'static str)> {
    if let Some(without_end) = id.strip_suffix(']')
        && let Some((base, suffix)) = without_end.rsplit_once('[')
        && !base.is_empty()
        && let Some(level) = EFFORT_SUFFIXES
            .iter()
            .copied()
            .find(|level| level.eq_ignore_ascii_case(suffix.trim()))
    {
        return Some((base, level));
    }
    let (base, suffix) = id.rsplit_once('-')?;
    if base.is_empty() {
        return None;
    }
    let level = EFFORT_SUFFIXES
        .iter()
        .copied()
        .find(|level| level.eq_ignore_ascii_case(suffix))?;
    Some((base, level))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelEfforts<'a> {
    /// Model was explicitly reported/probed; an empty slice means the model exposes no effort option.
    Known(&'a [String]),
    /// Model has no per-model entry; fall back to provider-wide efforts (empty means unprobed/unknown).
    Fallback(&'a [String]),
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
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_efforts: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<ProviderCommand>,
    pub usage: Option<Usage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<Box<UnavailableReason>>,
}

impl Provider {
    pub fn efforts_for_model(&self, model: &str) -> ModelEfforts<'_> {
        let trimmed = model.trim();
        if !trimmed.is_empty() && !self.model_efforts.is_empty() {
            if let Some(levels) = self.model_efforts.get(trimmed) {
                return ModelEfforts::Known(levels.as_slice());
            }
            if let Some((base, _)) = split_effort_suffix(trimmed)
                && let Some(levels) = self.model_efforts.get(base)
            {
                return ModelEfforts::Known(levels.as_slice());
            }
            if !trimmed.contains('/') && !trimmed.contains('\\') {
                let needle = split_effort_suffix(trimmed).map_or(trimmed, |(base, _)| base);
                let mut matched: Option<&[String]> = None;
                let mut ambiguous = false;
                for (key, levels) in &self.model_efforts {
                    let short = key.rsplit(['/', '\\']).next().unwrap_or(key);
                    let short_base = split_effort_suffix(short).map_or(short, |(base, _)| base);
                    if short == trimmed || short == needle || short_base == needle {
                        if matched.is_some() {
                            ambiguous = true;
                            break;
                        }
                        matched = Some(levels.as_slice());
                    }
                }
                if !ambiguous && let Some(levels) = matched {
                    return ModelEfforts::Known(levels);
                }
            }
        }
        if trimmed.is_empty() && !self.model_efforts.is_empty() {
            return ModelEfforts::Known(self.efforts.as_slice());
        }
        ModelEfforts::Fallback(self.efforts.as_slice())
    }

    pub fn resolved_efforts(&self, model: &str) -> Vec<String> {
        match self.efforts_for_model(model) {
            ModelEfforts::Known(levels) => normalize_efforts(levels),
            ModelEfforts::Fallback(levels) if !levels.is_empty() => normalize_efforts(levels),
            ModelEfforts::Fallback(_) => DEFAULT_EFFORTS.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    pub fn supports_effort(&self, model: &str, effort: &str) -> bool {
        let wanted = effort.trim();
        if wanted.is_empty() {
            return false;
        }
        self.resolved_efforts(model)
            .iter()
            .any(|level| level.eq_ignore_ascii_case(wanted))
    }

    pub fn reconcile_effort(&self, model: &str, effort: &str) -> Option<String> {
        let wanted = effort.trim();
        if wanted.is_empty() {
            return None;
        }
        match self.efforts_for_model(model) {
            ModelEfforts::Known(levels) => normalize_efforts(levels)
                .into_iter()
                .find(|level| level.eq_ignore_ascii_case(wanted)),
            ModelEfforts::Fallback(levels) if !levels.is_empty() => normalize_efforts(levels)
                .into_iter()
                .find(|level| level.eq_ignore_ascii_case(wanted)),
            ModelEfforts::Fallback(_) => Some(wanted.to_owned()),
        }
    }
}

pub fn resolved_efforts_for(provider: Option<&Provider>, model: &str) -> Vec<String> {
    match provider {
        Some(provider) => provider.resolved_efforts(model),
        None => DEFAULT_EFFORTS.iter().map(|s| (*s).to_owned()).collect(),
    }
}

pub fn reconcile_effort_for(
    provider: Option<&Provider>,
    model: &str,
    effort: &str,
) -> Option<String> {
    let wanted = effort.trim();
    if wanted.is_empty() {
        return None;
    }
    match provider {
        Some(provider) => provider.reconcile_effort(model, wanted),
        None => Some(wanted.to_owned()),
    }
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
    ProviderUpserted(Box<Provider>),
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
    provider.efforts = normalize_efforts(provider.efforts);
    for levels in provider.model_efforts.values_mut() {
        *levels = normalize_efforts(std::mem::take(levels));
    }
    if provider.available {
        provider.unavailable_reason = None;
    } else if let Some(reason) = provider.unavailable_reason {
        provider.unavailable_reason = Some(Box::new(reason.sanitize()));
    }
    provider
}

impl State {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::ProviderUpserted(p) => {
                let normalized = normalize_provider((**p).clone());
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
            model_efforts: BTreeMap::new(),
            commands: Vec::new(),
            usage: None,
            unavailable_reason: None,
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
        state.apply(&Event::ProviderUpserted(Box::new(provider(
            "opencode",
            "OpenCode",
            true,
            &["openai/gpt-5"],
        ))));
        assert_eq!(state.providers.len(), 1);
        assert_eq!(state.providers[0].id, "opencode");
        assert!(state.providers[0].available);
    }

    #[test]
    fn legacy_provider_without_unavailable_reason_decodes_as_none_and_omits_on_round_trip() {
        let legacy = serde_json::json!({
            "id": "anthropic",
            "label": "Anthropic",
            "available": true,
            "models": ["claude-sonnet"],
            "usage": null,
        });
        let parsed: Provider = serde_json::from_value(legacy).unwrap();
        assert_eq!(parsed.unavailable_reason, None);
        let encoded = serde_json::to_value(&parsed).unwrap();
        assert!(encoded.get("unavailable_reason").is_none());
    }

    #[test]
    fn unknown_unavailable_code_decodes_to_unknown() {
        let raw = serde_json::json!({
            "code": "future_code",
            "message": "rate limited",
        });
        let reason: UnavailableReason = serde_json::from_value(raw).unwrap();
        assert_eq!(reason.code, UnavailableCode::Unknown);
        assert_eq!(reason.safe_message(), Some("rate limited"));
        assert_eq!(reason.cli_summary(), "rate limited");
    }

    #[test]
    fn unavailable_reason_drops_internal_jargon_and_trims_versions() {
        for bad in ["ACP failed", "acp: connection reset", "acpx exited 1"] {
            let reason = UnavailableReason::with_message(UnavailableCode::Failed, bad);
            assert_eq!(reason.message, None, "expected drop for {bad}");
            assert_eq!(reason.safe_message(), None);
            assert_eq!(reason.cli_summary(), "failed to respond");
        }
        let clean = UnavailableReason::with_message(UnavailableCode::Refused, "  quota exceeded  ");
        assert_eq!(clean.message.as_deref(), Some("quota exceeded"));
        assert_eq!(
            clean.cli_summary(),
            "provider refused request: quota exceeded"
        );
        let old = UnavailableReason::old_cli(" 1.0.0 ", " 1.6.1 ");
        assert_eq!(old.reported.as_deref(), Some("1.0.0"));
        assert_eq!(old.needed.as_deref(), Some("1.6.1"));
        assert_eq!(old.cli_summary(), "CLI v1.0.0 is too old (needs v1.6.1+)");
        let blank_old = UnavailableReason::old_cli("  ", "");
        assert_eq!(blank_old.reported, None);
        assert_eq!(blank_old.needed, None);
        assert_eq!(blank_old.cli_summary(), "CLI version is too old");
    }

    #[test]
    fn available_provider_clears_unavailable_reason_on_apply_and_normalize() {
        let mut stale = provider("google", "Google", true, &["gemini-3-flash"]);
        stale.unavailable_reason = Some(Box::new(UnavailableReason::new(
            UnavailableCode::NotInstalled,
        )));

        let mut state = State::default();
        state.apply(&Event::ProviderUpserted(Box::new(stale.clone())));
        assert_eq!(state.providers[0].unavailable_reason, None);

        let mut dirty_state = State {
            providers: vec![stale],
            ..State::default()
        };
        dirty_state.normalize();
        assert_eq!(dirty_state.providers[0].unavailable_reason, None);

        let mut unavailable = provider("openai", "OpenAI", false, &[]);
        unavailable.unavailable_reason =
            Some(Box::new(UnavailableReason::new(UnavailableCode::Failed)));
        unavailable
            .unavailable_reason
            .as_deref_mut()
            .unwrap()
            .message = Some("acp: crash".into());
        let mut state2 = State {
            providers: vec![unavailable],
            ..State::default()
        };
        state2.normalize();
        assert_eq!(
            state2.providers[0].unavailable_reason.as_deref(),
            Some(&UnavailableReason::new(UnavailableCode::Failed))
        );
    }

    #[test]
    fn normalize_efforts_drops_default_dedupes_and_orders_none_first() {
        assert_eq!(
            normalize_efforts(["high", "default", "none", "HIGH", ""]),
            vec!["none", "high"]
        );
        assert_eq!(
            normalize_efforts(["max", "low", "default", "high"]),
            vec!["low", "high", "max"]
        );
        assert_eq!(
            normalize_efforts([
                "xhigh",
                "minimal",
                "none",
                "max",
                "medium",
                "low",
                "high",
                "persistent",
                "ultra",
            ]),
            vec![
                "none",
                "minimal",
                "low",
                "medium",
                "high",
                "xhigh",
                "max",
                "ultra",
                "persistent",
            ]
        );
    }

    #[test]
    fn legacy_provider_without_model_efforts_decodes_and_falls_back() {
        let legacy = serde_json::json!({
            "id": "anthropic",
            "label": "Anthropic",
            "available": true,
            "models": ["claude-sonnet-4.6"],
            "efforts": ["low", "medium", "high", "max"],
            "usage": null,
        });
        let parsed: Provider = serde_json::from_value(legacy).unwrap();
        assert!(parsed.model_efforts.is_empty());
        assert_eq!(
            parsed.efforts_for_model("claude-sonnet-4.6"),
            ModelEfforts::Fallback(&["low".into(), "medium".into(), "high".into(), "max".into()])
        );
        assert_eq!(
            parsed.resolved_efforts("claude-sonnet-4.6"),
            vec!["low", "medium", "high", "max"]
        );
        assert_eq!(
            parsed.reconcile_effort("claude-sonnet-4.6", "max"),
            Some("max".into())
        );
        assert_eq!(parsed.reconcile_effort("claude-sonnet-4.6", "none"), None);
        let encoded = serde_json::to_value(&parsed).unwrap();
        assert!(encoded.get("model_efforts").is_none());
    }

    #[test]
    fn per_model_efforts_distinguish_known_empty_from_unprobed_and_reconcile() {
        let mut opencode = provider(
            "opencode",
            "OpenCode",
            true,
            &[
                "opencode/hy4-flash-free",
                "opencode/deepseek-v4.1-flash-free",
                "opencode/crux-alpha-free",
                "opencode/muse-ember-1.1-free",
                "opencode/nemotron-3.5-super-vl-free",
                "opencode/big-pickle",
            ],
        );
        opencode.efforts = vec!["high".into(), "none".into()];
        opencode.model_efforts = BTreeMap::from([
            (
                "opencode/hy4-flash-free".into(),
                vec!["high".into(), "none".into(), "default".into()],
            ),
            (
                "opencode/deepseek-v4.1-flash-free".into(),
                vec!["max".into(), "low".into(), "high".into()],
            ),
            (
                "opencode/crux-alpha-free".into(),
                vec![
                    "max".into(),
                    "none".into(),
                    "low".into(),
                    "medium".into(),
                    "high".into(),
                    "xhigh".into(),
                ],
            ),
            (
                "opencode/muse-ember-1.1-free".into(),
                vec![
                    "minimal".into(),
                    "low".into(),
                    "medium".into(),
                    "high".into(),
                    "xhigh".into(),
                    "max".into(),
                ],
            ),
            (
                "opencode/nemotron-3.5-super-vl-free".into(),
                vec![
                    "none".into(),
                    "minimal".into(),
                    "low".into(),
                    "medium".into(),
                    "high".into(),
                    "xhigh".into(),
                ],
            ),
            ("opencode/big-pickle".into(), Vec::new()),
        ]);

        let mut state = State::default();
        state.apply(&Event::ProviderUpserted(Box::new(opencode)));
        let p = &state.providers[0];

        assert_eq!(p.efforts, vec!["none", "high"]);
        assert_eq!(
            p.resolved_efforts("opencode/hy4-flash-free"),
            vec!["none", "high"]
        );
        assert_eq!(
            p.resolved_efforts("opencode/deepseek-v4.1-flash-free"),
            vec!["low", "high", "max"]
        );
        assert_eq!(
            p.resolved_efforts("opencode/crux-alpha-free"),
            vec!["none", "low", "medium", "high", "xhigh", "max"]
        );
        assert_eq!(
            p.resolved_efforts("opencode/muse-ember-1.1-free"),
            vec!["minimal", "low", "medium", "high", "xhigh", "max"]
        );
        assert_eq!(
            p.resolved_efforts("opencode/nemotron-3.5-super-vl-free"),
            vec!["none", "minimal", "low", "medium", "high", "xhigh"]
        );
        assert_eq!(
            p.efforts_for_model("opencode/big-pickle"),
            ModelEfforts::Known(&[])
        );
        assert!(p.resolved_efforts("opencode/big-pickle").is_empty());

        // Switching from hy4 (none) to deepseek clears unsupported "none"
        assert_eq!(
            p.reconcile_effort("opencode/deepseek-v4.1-flash-free", "none"),
            None
        );
        // Switching from hy4 (high) to deepseek keeps "high"
        assert_eq!(
            p.reconcile_effort("opencode/deepseek-v4.1-flash-free", "HIGH"),
            Some("high".into())
        );
        // Switching to big-pickle clears any effort
        assert_eq!(p.reconcile_effort("opencode/big-pickle", "high"), None);

        // Unprobed provider with empty efforts + empty model_efforts falls back to DEFAULT_EFFORTS
        let unprobed = provider("custom", "Custom", true, &["m1"]);
        assert_eq!(
            unprobed.resolved_efforts("m1"),
            vec!["low", "medium", "high", "xhigh"]
        );
        assert_eq!(unprobed.reconcile_effort("m1", "max"), Some("max".into()));

        // Probed provider whose default model has no effort options hides effort for ""
        let mut default_empty = provider("opencode", "OpenCode", true, &["opencode/big-pickle"]);
        default_empty.model_efforts = BTreeMap::from([("opencode/big-pickle".into(), Vec::new())]);
        assert_eq!(
            default_empty.efforts_for_model(""),
            ModelEfforts::Known(&[])
        );
        assert!(default_empty.resolved_efforts("").is_empty());
        assert_eq!(default_empty.reconcile_effort("", "high"), None);
    }
}
