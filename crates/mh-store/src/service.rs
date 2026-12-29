use mh_core::{BoxFuture, Ctx, Domain, DomainError, under_home};
use mh_i18n::{Lang, Text};
use mh_protocol::{Event, settings};

use crate::texts;

const COMPACT_THRESHOLD: std::ops::RangeInclusive<u8> = 70..=90;

pub struct Service {
    ctx: Ctx,
}

impl Service {
    pub fn new(ctx: Ctx) -> Self {
        Self { ctx }
    }

    fn check(&self, command: &settings::Command) -> Result<(), DomainError> {
        use settings::Command;
        let lang = self.ctx.hub.lang();
        let ensure = |valid: bool, problem: Text| {
            valid
                .then_some(())
                .ok_or_else(|| DomainError::Invalid(problem.get(lang).into()))
        };
        let required = |value: &str, missing| ensure(!value.trim().is_empty(), missing);
        match command {
            Command::SetGeneral(general) => {
                let is_known = Lang::ALL.iter().any(|x| x.code() == general.language);
                ensure(is_known, texts::LANGUAGE)?;
                ensure(general.auto_update, texts::AUTO_UPDATE)?;
                ensure(general.unified_sync, texts::UNIFIED_SYNC)
            }
            Command::SetChief(chief) => {
                required(&chief.name, texts::NO_NAME)?;
                required(&chief.provider, texts::NO_PROVIDER)?;
                required(&chief.avatar.expression, texts::NO_EXPRESSION)?;
                required(&chief.avatar.shape, texts::NO_SHAPE)?;
                required(&chief.avatar.color, texts::NO_COLOR)?;
                if chief.self_learning.enabled {
                    required(&chief.self_learning.provider, texts::NO_LEARNING_PROVIDER)?;
                    required(&chief.self_learning.model, texts::NO_LEARNING_MODEL)?;
                }
                Ok(())
            }
            Command::UpsertAgent(agent) => {
                ensure(is_folder_tag(&agent.id), texts::AGENT_ID)?;
                required(&agent.name, texts::NO_NAME)?;
                required(&agent.provider, texts::NO_PROVIDER)?;
                required(&agent.avatar.shape, texts::NO_SHAPE)?;
                required(&agent.avatar.color, texts::NO_COLOR)
            }
            Command::RemoveAgent { id } => {
                let agents = self.ctx.hub.snapshot().settings.agents;
                ensure(agents.iter().any(|a| &a.id == id), texts::NO_AGENT)
            }
            Command::UpsertProject(project) => {
                ensure(is_folder_tag(&project.id), texts::PROJECT_TAG)?;
                required(&project.name, texts::NO_PROJECT_NAME)?;
                ensure(
                    project.path.starts_with('/') || project.path.starts_with("~/"),
                    texts::PROJECT_PATH,
                )?;
                let folder = under_home(&project.path);
                let projects = self.ctx.hub.snapshot().settings.projects;
                let is_saved = projects
                    .iter()
                    .any(|p| p.id == project.id && under_home(&p.path) == folder);
                ensure(is_saved || folder.is_dir(), texts::NO_FOLDER)
            }
            Command::RemoveProject { id } => {
                let projects = self.ctx.hub.snapshot().settings.projects;
                ensure(projects.iter().any(|p| &p.id == id), texts::NO_PROJECT)
            }
            Command::RevokeDevice { id } => {
                let devices = self.ctx.hub.snapshot().settings.devices;
                ensure(devices.iter().any(|d| &d.id == id), texts::NO_DEVICE)
            }
            Command::SetRules(rules) => ensure(
                COMPACT_THRESHOLD.contains(&rules.compact_threshold_pct),
                texts::COMPACT_THRESHOLD,
            ),
            Command::SetProvider(provider) => required(&provider.id, texts::NO_PROVIDER),
            Command::SetBrowser(browser) => {
                let url = &browser.home_url;
                ensure(
                    url.is_empty() || url.starts_with("https://") || url.starts_with("http://"),
                    texts::HOME_URL,
                )
            }
        }
    }
}

impl Domain for Service {
    type Command = settings::Command;

    fn handle(&self, command: Self::Command) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            self.check(&command)?;
            self.ctx.hub.emit(Event::Settings(command.event()));
            Ok(())
        })
    }
}

fn is_folder_tag(id: &str) -> bool {
    id.starts_with(|c: char| c.is_ascii_alphanumeric())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use mh_core::Hub;
    use settings::Command;

    use super::*;
    use crate::{Store, default_settings};

    fn service() -> (Arc<Store>, Service) {
        let store = Arc::new(Store::in_memory().unwrap());
        let ctx = Ctx {
            data_dir: PathBuf::new(),
            hub: store.clone(),
        };
        (store, Service::new(ctx))
    }

    fn project() -> settings::Project {
        settings::Project {
            id: "kinal-web".into(),
            name: "Kinal web".into(),
            path: "~/".into(),
            instructions: "# Kinal web".into(),
        }
    }

    #[tokio::test]
    async fn projects_are_added_edited_and_removed() {
        let (store, service) = service();
        service
            .handle(Command::UpsertProject(project()))
            .await
            .unwrap();
        let renamed = settings::Project {
            name: "Kinal".into(),
            ..project()
        };
        service
            .handle(Command::UpsertProject(renamed.clone()))
            .await
            .unwrap();
        assert_eq!(store.snapshot().settings.projects, vec![renamed]);
        let remove = Command::RemoveProject {
            id: "kinal-web".into(),
        };
        service.handle(remove.clone()).await.unwrap();
        assert!(store.snapshot().settings.projects.is_empty());
        let error = service.handle(remove).await.unwrap_err();
        assert_eq!(error.to_string(), texts::NO_PROJECT.get(Lang::En));
    }

    #[tokio::test]
    async fn a_project_needs_a_folder_that_exists() {
        let (store, service) = service();
        let home = tempfile::tempdir().unwrap();
        let at = |path: &std::path::Path| settings::Project {
            path: path.display().to_string(),
            ..project()
        };
        let file = home.path().join("file");
        std::fs::write(&file, "").unwrap();
        for missing in [home.path().join("missing"), file] {
            let add = Command::UpsertProject(at(&missing));
            let error = service.handle(add).await.unwrap_err();
            assert_eq!(error.to_string(), texts::NO_FOLDER.get(Lang::En));
        }
        assert!(store.snapshot().settings.projects.is_empty());
        let add = Command::UpsertProject(at(home.path()));
        service.handle(add).await.unwrap();
    }

    #[tokio::test]
    async fn a_project_whose_folder_is_gone_can_still_be_edited() {
        let (store, service) = service();
        let old = settings::Project {
            path: "~/mango-harness-test/gone".into(),
            ..project()
        };
        store.emit(Event::Settings(settings::Event::ProjectUpserted(
            old.clone(),
        )));
        let same = under_home(&old.path).display().to_string();
        for path in [old.path.clone(), same] {
            let edited = settings::Project {
                name: format!("Now at {path}"),
                path,
                ..old.clone()
            };
            let edit = Command::UpsertProject(edited.clone());
            service.handle(edit).await.unwrap();
            assert_eq!(store.snapshot().settings.projects, vec![edited]);
        }
        let moved = Command::UpsertProject(settings::Project {
            path: "~/mango-harness-test/gone-too".into(),
            ..old
        });
        let error = service.handle(moved).await.unwrap_err();
        assert_eq!(error.to_string(), texts::NO_FOLDER.get(Lang::En));
    }

    #[tokio::test]
    async fn a_refusal_speaks_the_language_of_the_settings() {
        let (_, service) = service();
        let missing = Command::RemoveProject { id: "ghost".into() };
        let mut spanish = default_settings().general;
        spanish.language = "es".into();
        let mut unknown = spanish.clone();
        unknown.language = "fr".into();
        for (not_found, invalid) in [
            (
                "that project does not exist",
                "the language must be en or es",
            ),
            ("no existe ese proyecto", "el idioma debe ser en o es"),
        ] {
            let error = service.handle(missing.clone()).await.unwrap_err();
            assert_eq!(error.to_string(), not_found);
            let set = Command::SetGeneral(unknown.clone());
            let error = service.handle(set).await.unwrap_err();
            assert_eq!(error.to_string(), invalid);
            let set = Command::SetGeneral(spanish.clone());
            service.handle(set).await.unwrap();
        }
    }

    #[tokio::test]
    async fn valid_sections_replace_the_stored_ones() {
        let (store, service) = service();
        let mut want = default_settings();
        want.general.theme = settings::Theme::Light;
        want.general.language = "es".into();
        want.chief.name = "Mango".into();
        want.chief.self_learning.enabled = false;
        want.rules.compact_threshold_pct = 90;
        want.providers[0].default_model = "opus".into();
        want.browser.home_url = "https://app.kinal.mx".into();
        for command in [
            Command::SetGeneral(want.general.clone()),
            Command::SetChief(want.chief.clone()),
            Command::SetRules(want.rules.clone()),
            Command::SetProvider(want.providers[0].clone()),
            Command::SetBrowser(want.browser.clone()),
        ] {
            service.handle(command).await.unwrap();
        }
        assert_eq!(store.snapshot().settings, want);
    }

    #[tokio::test]
    async fn invalid_commands_change_nothing() {
        let (store, service) = service();
        let base = default_settings();
        let mut general = base.general.clone();
        general.auto_update = false;
        let mut language = base.general.clone();
        language.language = "fr".into();
        let mut chief = base.chief.clone();
        chief.self_learning.model = " ".into();
        let mut rules = base.rules.clone();
        rules.compact_threshold_pct = 95;
        let mut browser = base.browser.clone();
        browser.home_url = "file:///etc/passwd".into();
        for command in [
            Command::SetGeneral(general),
            Command::SetGeneral(language),
            Command::SetChief(chief),
            Command::SetRules(rules),
            Command::SetBrowser(browser),
            Command::SetProvider(settings::ProviderConfig::default()),
            Command::UpsertProject(settings::Project {
                id: "../etc".into(),
                ..project()
            }),
            Command::UpsertProject(settings::Project {
                path: "code/kinal".into(),
                ..project()
            }),
        ] {
            assert!(matches!(
                service.handle(command).await,
                Err(DomainError::Invalid(_))
            ));
        }
        assert_eq!(store.snapshot().settings, base);
    }

    #[tokio::test]
    async fn set_rules_accepts_legacy_skill_fields_even_when_path_is_blank() {
        let (store, service) = service();
        let mut rules = default_settings().rules;
        rules.text = "Keep answers concise.".into();
        rules.override_local_setup = false;
        rules.auto_compact = false;
        rules.compact_threshold_pct = 85;
        rules.skill_enabled = true;
        rules.skill_path = String::new();
        service
            .handle(Command::SetRules(rules.clone()))
            .await
            .unwrap();
        assert_eq!(store.snapshot().settings.rules, rules);
    }
}
