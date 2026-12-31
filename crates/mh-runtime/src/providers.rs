use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mh_i18n::Lang;
use mh_protocol::providers::{
    Event, Provider, ProviderCommand, UnavailableCode, UnavailableReason, Usage, normalize_efforts,
};
use mh_protocol::settings::Event as SettingsEvent;
use mh_protocol::{Event as AnyEvent, UnixMs};
use serde_json::Value;
use tokio::sync::Notify;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{Instant, MissedTickBehavior, interval};

use crate::error::ProviderError;
use crate::host::{KINDS, canonical_provider, kind};
use crate::oneshot::OneShots;
use crate::session::{Session, Wish};
use crate::{Runtime, lock, usage};

#[derive(Default)]
pub(crate) struct Providers {
    hears: Mutex<HashMap<String, bool>>,
    resets: Mutex<HashMap<String, Option<UnixMs>>>,
    wake: Notify,
}

impl Providers {
    pub(crate) fn refresh(&self) {
        self.wake.notify_one();
    }

    fn reset_between(&self, read: UnixMs, now: UnixMs) -> bool {
        let resets = lock(&self.resets);
        let mut known = resets.values().flatten();
        known.any(|reset| read < *reset && *reset <= now)
    }
}

const COMMANDS_WAIT: Duration = Duration::from_millis(750);
const PER_MODEL_EFFORT_TIMEOUT: Duration = Duration::from_secs(2);
const TOTAL_EFFORT_PROBE_BUDGET: Duration = Duration::from_secs(8);

struct Reading {
    models: Vec<String>,
    model_names: BTreeMap<String, String>,
    efforts: Vec<String>,
    model_efforts: BTreeMap<String, Vec<String>>,
    commands: Vec<ProviderCommand>,
    usage: Option<Usage>,
}

impl Runtime {
    fn shown_provider(&self, id: &str) -> Option<Provider> {
        let state = self.host.ctx.hub.snapshot().providers;
        state.providers.into_iter().find(|p| p.id == id)
    }

    fn show_provider(&self, provider: Provider) {
        let reset = provider.usage.as_ref().and_then(|usage| usage.resets_at);
        lock(&self.providers.resets).insert(provider.id.clone(), reset);
        if self.shown_provider(&provider.id).as_ref() != Some(&provider) {
            let event = Event::ProviderUpserted(Box::new(provider));
            self.host.ctx.hub.emit(AnyEvent::Providers(event));
        }
    }

    pub(crate) fn observe_quota(&self, id: &str, status: &Value) {
        if let (Some(shown), Some(usage)) = (self.shown_provider(id), usage::from_quota(status)) {
            self.show_provider(Provider {
                usage: Some(usage),
                ..shown
            });
        }
    }

    pub(crate) fn observe_model_efforts(&self, provider_id: &str, model: &str, efforts: &[String]) {
        let provider_id = canonical_provider(provider_id);
        let model = model.trim();
        if model.is_empty() {
            return;
        }
        let Some(mut shown) = self.shown_provider(provider_id) else {
            return;
        };
        let normalized = normalize_efforts(efforts);
        if shown.model_efforts.get(model) == Some(&normalized) {
            return;
        }
        shown.model_efforts.insert(model.to_owned(), normalized);
        self.show_provider(shown);
    }

    fn priority_models_for(
        &self,
        id: &str,
        reported_models: &[String],
        cached: &BTreeMap<String, Vec<String>>,
    ) -> Vec<String> {
        let id = canonical_provider(id);
        let snapshot = self.host.ctx.hub.snapshot();
        let mut out = Vec::new();
        let mut push = |model: &str| {
            let trimmed = model.trim();
            if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
                out.push(trimmed.to_owned());
            }
        };
        let default_model = snapshot
            .settings
            .providers
            .iter()
            .find(|p| canonical_provider(&p.id) == id)
            .map(|p| p.default_model.as_str())
            .unwrap_or("");
        push(default_model);
        for agent in &snapshot.agents.agents {
            if canonical_provider(&agent.provider) == id
                && let Some(model) = agent.model.as_deref()
            {
                push(model);
            }
        }
        for watcher in &snapshot.connectors.watchers {
            if canonical_provider(&watcher.provider) == id {
                push(&watcher.model);
            }
        }
        for model in reported_models {
            if !cached.contains_key(model) {
                push(model);
            }
        }
        out
    }

    fn provider_ids(&self) -> Vec<String> {
        let mut ids: Vec<_> = KINDS.iter().map(|kind| kind.id.to_owned()).collect();
        for config in self.host.settings().providers {
            let id = canonical_provider(&config.id).to_owned();
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    }

    pub(crate) async fn listeners(&self) -> Vec<String> {
        let hears = lock(&self.providers.hears).clone();
        let chief = self.host.default_provider();
        let mut ids = Vec::new();
        for id in self.provider_ids() {
            if hears.get(&id) != Some(&false) && self.host.command(&id).await.is_ok() {
                ids.push(id);
            }
        }
        ids.sort_by_key(|id| (hears.get(id) != Some(&true), *id != chief));
        ids
    }

    pub(crate) async fn knows_a_listener(&self) -> bool {
        let best = self.listeners().await.into_iter().next();
        best.is_some_and(|id| lock(&self.providers.hears).get(&id) == Some(&true))
    }

    pub(crate) fn hears(&self, id: &str, session: &Session) -> bool {
        lock(&self.providers.hears).insert(id.to_owned(), session.audio);
        session.audio
    }

    pub(crate) fn forget_hearing(&self, id: &str) {
        lock(&self.providers.hears).remove(id);
    }

    async fn read_provider(
        &self,
        id: &str,
        command: &[String],
        cached_efforts: &BTreeMap<String, Vec<String>>,
    ) -> Result<Reading, ProviderError> {
        let mut probe = OneShots::on(self.host.clone())
            .open(id, Wish::Model(""))
            .await?;
        probe.session_mut().wait_commands(COMMANDS_WAIT).await;
        let (models, model_names, efforts, commands, has_quota) = {
            let session = probe.session();
            self.hears(id, session);
            (
                session.models.clone(),
                session.model_names.clone(),
                session.efforts.clone(),
                session.commands.clone(),
                session.quota,
            )
        };
        let env = self.host.env().await;
        let program = command.first().map_or("", String::as_str);
        let read = if program.rsplit('/').next() == Some("agy") {
            usage::antigravity(program, env).await
        } else if id == "anthropic" {
            let from_acp = if has_quota {
                probe
                    .session()
                    .quota()
                    .await
                    .map(|status| usage::from_quota(&status))
                    .ok()
                    .flatten()
            } else {
                None
            };
            if from_acp.as_ref().is_some_and(|u| u.windows.len() >= 2) {
                Ok(from_acp)
            } else {
                match usage::claude(env).await {
                    Ok(Some(cli)) => Ok(Some(cli)),
                    Ok(None) => Ok(from_acp),
                    Err(error) => {
                        if from_acp.is_some() {
                            Ok(from_acp)
                        } else {
                            Err(error)
                        }
                    }
                }
            }
        } else if id == "zcode" {
            probe
                .session()
                .account_usage_stats()
                .await
                .map(|stats| usage::from_zcode(&stats))
                .map_err(|error| error.to_string())
        } else if has_quota {
            probe
                .session()
                .quota()
                .await
                .map(|status| usage::from_quota(&status))
                .map_err(|error| error.to_string())
        } else {
            Ok(None)
        };
        let usage = read.unwrap_or_else(|error| {
            tracing::warn!(%error, provider = id, "cannot read the usage of a provider");
            None
        });
        let priority_models = self.priority_models_for(id, &models, cached_efforts);
        let model_efforts = probe
            .session_mut()
            .probe_model_efforts(
                &priority_models,
                PER_MODEL_EFFORT_TIMEOUT,
                TOTAL_EFFORT_PROBE_BUDGET,
            )
            .await;
        probe.close().await;
        Ok(Reading {
            models,
            model_names,
            efforts,
            model_efforts,
            commands,
            usage,
        })
    }

    async fn check_provider(&self, id: &str) {
        let id = canonical_provider(id);
        let shown = self.shown_provider(id);
        let cached_efforts = shown
            .as_ref()
            .map(|p| p.model_efforts.clone())
            .unwrap_or_default();
        let command = self.host.command(id).await;
        let mut provider = Provider {
            id: id.to_owned(),
            label: kind(id).map_or(id, |kind| kind.label).to_owned(),
            available: command.is_ok(),
            unavailable_reason: None,
            models: shown.as_ref().map(|p| p.models.clone()).unwrap_or_default(),
            model_names: shown
                .as_ref()
                .map(|p| p.model_names.clone())
                .unwrap_or_default(),
            efforts: shown
                .as_ref()
                .map(|p| p.efforts.clone())
                .unwrap_or_default(),
            model_efforts: cached_efforts.clone(),
            commands: shown
                .as_ref()
                .map(|p| p.commands.clone())
                .unwrap_or_default(),
            usage: shown.and_then(|p| p.usage),
        };
        let command = match command {
            Ok(command) => command,
            Err(error) => {
                let reason = unavailable_reason(&error);
                if matches!(error, ProviderError::Disabled(_)) {
                    tracing::info!(
                        %error,
                        provider = id,
                        code = ?reason.code,
                        "provider is disabled"
                    );
                } else {
                    tracing::warn!(
                        %error,
                        provider = id,
                        code = ?reason.code,
                        "provider is unavailable"
                    );
                }
                self.forget_hearing(id);
                provider.unavailable_reason = Some(Box::new(reason));
                provider.usage = None;
                self.show_provider(provider);
                return;
            }
        };
        self.show_provider(provider.clone());
        match self.read_provider(id, &command, &cached_efforts).await {
            Ok(reading) => {
                provider.available = true;
                provider.unavailable_reason = None;
                let mut merged_efforts: BTreeMap<String, Vec<String>> = provider
                    .model_efforts
                    .into_iter()
                    .filter(|(model, _)| reading.models.iter().any(|m| m == model))
                    .collect();
                for (model, levels) in reading.model_efforts {
                    merged_efforts.insert(model, levels);
                }
                provider.models = reading.models;
                provider.model_names = reading.model_names;
                provider.efforts = reading.efforts;
                provider.model_efforts = merged_efforts;
                provider.commands = reading.commands;
                provider.usage = reading.usage;
            }
            Err(error) => {
                let reason = unavailable_reason(&error);
                tracing::warn!(
                    %error,
                    provider = id,
                    code = ?reason.code,
                    "a provider does not answer"
                );
                self.forget_hearing(id);
                provider.available = false;
                provider.unavailable_reason = Some(Box::new(reason));
                provider.usage = None;
            }
        }
        self.show_provider(provider);
    }

    pub(crate) async fn sync_registry(&self) -> Result<(), String> {
        const REGISTRY_URL: &str =
            "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())?;
        let resp = client
            .get(REGISTRY_URL)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("registry returned HTTP {}", resp.status()));
        }
        let body: Value = resp.json().await.map_err(|e| e.to_string())?;
        let version = body
            .get("version")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let available_ids: std::collections::HashSet<String> = self
            .host
            .ctx
            .hub
            .snapshot()
            .providers
            .providers
            .into_iter()
            .filter(|p| p.available)
            .map(|p| p.id)
            .collect();
        let mut entries = Vec::new();
        if let Some(items) = body.get("agents").and_then(Value::as_array) {
            for item in items {
                let Some(id) = item.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let name = item
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(id)
                    .to_owned();
                let ver = item
                    .get("version")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let description = item
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let installed = available_ids.contains(id)
                    || (id.contains("claude") && available_ids.contains("anthropic"))
                    || (id.contains("codex") && available_ids.contains("openai"))
                    || ((id.contains("gemini") || id.contains("antigravity"))
                        && available_ids.contains("google"));
                entries.push(mh_protocol::providers::RegistryEntry {
                    id: id.to_owned(),
                    name,
                    version: ver,
                    description,
                    command: format!("acpx run {id}"),
                    installed,
                    update_available: None,
                });
            }
        }
        self.host.ctx.hub.emit(AnyEvent::Providers(
            mh_protocol::providers::Event::RegistrySynced {
                version,
                synced_at: crate::now_ms(),
                entries,
            },
        ));
        Ok(())
    }

    pub(crate) async fn manage_registry_provider(
        &self,
        id: &str,
        update: bool,
    ) -> Result<(), String> {
        let id = id.trim();
        if !is_valid_registry_id(id) {
            return Err(format!("invalid provider registry id: {id}"));
        }
        let sub = if update { "update" } else { "install" };
        let output = tokio::process::Command::new("acpx")
            .args([sub, id])
            .output()
            .await
            .map_err(|e| format!("failed to run provider {sub} for {id}: {e}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("provider {sub} for {id} failed: {}", stderr.trim()));
        }
        let _ = self.sync_registry().await;
        self.providers.refresh();
        Ok(())
    }

    async fn check_providers(&self) {
        for id in self.provider_ids() {
            self.check_provider(&id).await;
        }
    }

    fn owner_is_active(&self) -> bool {
        let presence = self.host.ctx.hub.presence();
        presence.iter().any(|client| client.active)
    }

    pub(crate) async fn watch_providers(
        self: Arc<Self>,
        mut events: Receiver<Arc<(u64, AnyEvent)>>,
    ) {
        let every = self.host.options.usage_every;
        let clock = self.host.options.clock;
        let mut read: Option<(Instant, UnixMs)> = None;
        let mut look = interval(self.host.options.presence_every);
        look.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            let changed = tokio::select! {
                () = self.providers.wake.notified() => None,
                _ = look.tick(), if every.is_some() => {
                    let fresh = read.is_some_and(|(at, time)| {
                        Some(at.elapsed()) < every && !self.providers.reset_between(time, clock())
                    });
                    if !self.owner_is_active() || fresh {
                        continue;
                    }
                    None
                }
                event = events.recv() => match event {
                    Ok(event) => match &event.1 {
                        AnyEvent::Settings(SettingsEvent::Provider(config)) => Some(config.id.clone()),
                        _ => continue,
                    },
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => return,
                },
            };
            match changed {
                Some(id) => self.check_provider(&id).await,
                None => {
                    read = Some((Instant::now(), clock()));
                    self.check_providers().await;
                }
            }
        }
    }
}

pub(crate) fn unavailable_reason(error: &ProviderError) -> UnavailableReason {
    match error {
        ProviderError::Disabled(_) => UnavailableReason::new(UnavailableCode::Disabled),
        ProviderError::Off(_) => UnavailableReason::new(UnavailableCode::NotSupported),
        ProviderError::NotInstalled(_) => UnavailableReason::new(UnavailableCode::NotInstalled),
        ProviderError::OpenQuote(_) => UnavailableReason::new(UnavailableCode::InvalidCommand),
        ProviderError::CustomCommand(_) => UnavailableReason::new(UnavailableCode::CustomCommand),
        ProviderError::OldCli {
            reported, needed, ..
        } => UnavailableReason::old_cli(reported.clone(), needed.clone()),
        ProviderError::SignIn => UnavailableReason::new(UnavailableCode::SignInRequired),
        ProviderError::SlowToOpen(_) => UnavailableReason::new(UnavailableCode::TimedOut),
        ProviderError::NoModels(_) => UnavailableReason::new(UnavailableCode::NoModels),
        ProviderError::Spawn(_) => UnavailableReason::new(UnavailableCode::StartFailed),
        ProviderError::NoRules => UnavailableReason::new(UnavailableCode::RulesFailed),
        ProviderError::Refused { message, .. } => {
            UnavailableReason::with_message(UnavailableCode::Refused, message.clone())
        }
        ProviderError::Unknown => UnavailableReason::new(UnavailableCode::Unknown),
        other => UnavailableReason::with_message(UnavailableCode::Failed, other.say(Lang::En)),
    }
}

fn is_valid_registry_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

#[cfg(test)]
mod registry_id_tests {
    use super::is_valid_registry_id;

    #[test]
    fn rejects_flags_and_shell_metachars_and_accepts_catalog_ids() {
        assert!(is_valid_registry_id("claude-code"));
        assert!(is_valid_registry_id("codex_v2.1"));
        assert!(!is_valid_registry_id(""));
        assert!(!is_valid_registry_id("--help"));
        assert!(!is_valid_registry_id("-f"));
        assert!(!is_valid_registry_id("foo bar"));
        assert!(!is_valid_registry_id("../etc/passwd"));
    }
}

#[cfg(test)]
mod unavailable_reason_tests {
    use mh_i18n::Lang;
    use mh_protocol::providers::{UnavailableCode, UnavailableReason};

    use super::unavailable_reason;
    use crate::error::{Early, ProviderError};

    fn assert_no_acp(reason: &UnavailableReason) {
        assert!(
            reason
                .message
                .as_deref()
                .is_none_or(|message| !message.to_ascii_lowercase().contains("acp")),
            "message leaked internal wording: {:?}",
            reason.message
        );
        let summary = reason.cli_summary();
        assert!(
            !summary.to_ascii_lowercase().contains("acp"),
            "cli_summary leaked internal wording: {summary}"
        );
    }

    #[test]
    fn maps_every_provider_error_variant_without_internal_wording() {
        const LABEL: &str = "OpenAI";

        let exact = [
            (ProviderError::Disabled(LABEL), UnavailableCode::Disabled),
            (ProviderError::Off(LABEL), UnavailableCode::NotSupported),
            (
                ProviderError::NotInstalled(LABEL),
                UnavailableCode::NotInstalled,
            ),
            (
                ProviderError::OpenQuote(LABEL),
                UnavailableCode::InvalidCommand,
            ),
            (
                ProviderError::CustomCommand(LABEL),
                UnavailableCode::CustomCommand,
            ),
            (ProviderError::SignIn, UnavailableCode::SignInRequired),
            (ProviderError::SlowToOpen(LABEL), UnavailableCode::TimedOut),
            (ProviderError::NoModels(LABEL), UnavailableCode::NoModels),
            (ProviderError::Spawn(LABEL), UnavailableCode::StartFailed),
            (ProviderError::NoRules, UnavailableCode::RulesFailed),
            (ProviderError::Unknown, UnavailableCode::Unknown),
        ];
        for (error, expected_code) in exact {
            let reason = unavailable_reason(&error);
            assert_eq!(reason.code, expected_code, "for {error:?}");
            assert_eq!(reason.message, None, "for {error:?}");
            assert_eq!(reason.reported, None, "for {error:?}");
            assert_eq!(reason.needed, None, "for {error:?}");
            assert_no_acp(&reason);
        }

        let old_cli = unavailable_reason(&ProviderError::OldCli {
            label: LABEL,
            reported: "0.170.0".to_owned(),
            needed: "0.180.0".to_owned(),
        });
        assert_eq!(old_cli.code, UnavailableCode::OldCli);
        assert_eq!(old_cli.message, None);
        assert_eq!(old_cli.reported.as_deref(), Some("0.170.0"));
        assert_eq!(old_cli.needed.as_deref(), Some("0.180.0"));
        assert_no_acp(&old_cli);

        let refused = unavailable_reason(&ProviderError::Refused {
            code: -32000,
            message: "rate limited".to_owned(),
        });
        assert_eq!(refused.code, UnavailableCode::Refused);
        assert_eq!(refused.message.as_deref(), Some("rate limited"));
        assert_no_acp(&refused);

        for leaked in ["ACP session failed", "acpx binary missing", ""] {
            let reason = unavailable_reason(&ProviderError::Refused {
                code: -32001,
                message: leaked.to_owned(),
            });
            assert_eq!(reason.code, UnavailableCode::Refused);
            assert_no_acp(&reason);
        }

        let fallback = [
            ProviderError::NoToken,
            ProviderError::Stopped,
            ProviderError::EndedEarly(Early::Silent),
            ProviderError::EndedEarly(Early::Background),
            ProviderError::EndedEarly(Early::Refused),
            ProviderError::EndedEarly(Early::Requests),
            ProviderError::EndedEarly(Early::Cancelled),
            ProviderError::Rejected("slack_send_message".to_owned()),
            ProviderError::Rejected("acp_internal_tool".to_owned()),
            ProviderError::NoAnswer,
            ProviderError::NotSaved,
            ProviderError::NoRepository,
            ProviderError::NoWorktree,
            ProviderError::NoMessage,
            ProviderError::NoTranscript,
            ProviderError::UnclearVoice,
            ProviderError::LongVoice,
            ProviderError::NoListener,
        ];
        for error in fallback {
            let reason = unavailable_reason(&error);
            assert_eq!(reason.code, UnavailableCode::Failed, "for {error:?}");
            assert_eq!(
                reason.message.as_deref(),
                Some(error.say(Lang::En).as_str()),
                "for {error:?}"
            );
            assert_no_acp(&reason);
        }
    }
}
