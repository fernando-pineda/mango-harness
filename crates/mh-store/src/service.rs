use mh_core::{BoxFuture, Ctx, Domain, DomainError};
use mh_i18n::Lang;
use mh_protocol::{Event, settings};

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
        match command {
            Command::SetGeneral(general) => {
                ensure(
                    Lang::ALL.iter().any(|x| x.code() == general.language),
                    "el idioma debe ser en o es",
                )?;
                ensure(
                    general.auto_update,
                    "las actualizaciones automáticas siempre están activas",
                )?;
                ensure(
                    general.unified_sync,
                    "la sincronización entre dispositivos siempre está activa",
                )
            }
            Command::SetChief(chief) => {
                required("el nombre", &chief.name)?;
                required("el proveedor", &chief.provider)?;
                required("la expresión del avatar", &chief.avatar.expression)?;
                required("la forma del avatar", &chief.avatar.shape)?;
                required("el color del avatar", &chief.avatar.color)?;
                if chief.self_learning.enabled {
                    required(
                        "el proveedor del autoaprendizaje",
                        &chief.self_learning.provider,
                    )?;
                    required("el modelo del autoaprendizaje", &chief.self_learning.model)?;
                }
                Ok(())
            }
            Command::UpsertProject(project) => {
                ensure(
                    is_folder_tag(&project.id),
                    "la etiqueta del proyecto solo admite letras sin acento, números, guiones y puntos",
                )?;
                required("el nombre del proyecto", &project.name)?;
                ensure(
                    project.path.starts_with('/') || project.path.starts_with("~/"),
                    "la ruta del proyecto debe ser absoluta o empezar con ~/",
                )
            }
            Command::RemoveProject { id } => {
                let projects = self.ctx.hub.snapshot().settings.projects;
                exists(projects.iter().any(|p| &p.id == id), "ese proyecto")
            }
            Command::RevokeDevice { id } => {
                let devices = self.ctx.hub.snapshot().settings.devices;
                exists(devices.iter().any(|d| &d.id == id), "ese dispositivo")
            }
            Command::SetRules(rules) => {
                if rules.skill_enabled {
                    required("la ruta de la skill", &rules.skill_path)?;
                }
                ensure(
                    COMPACT_THRESHOLD.contains(&rules.compact_threshold_pct),
                    "el umbral para compactar debe estar entre 70 y 90 %",
                )
            }
            Command::SetProvider(provider) => required("el proveedor", &provider.id),
            Command::SetBrowser(browser) => {
                let url = &browser.home_url;
                ensure(
                    url.is_empty() || url.starts_with("https://") || url.starts_with("http://"),
                    "la página de inicio debe ser una dirección http o https",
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

fn ensure(valid: bool, message: &str) -> Result<(), DomainError> {
    if valid {
        Ok(())
    } else {
        Err(DomainError::Invalid(message.into()))
    }
}

fn exists(found: bool, what: &str) -> Result<(), DomainError> {
    if found {
        Ok(())
    } else {
        Err(DomainError::NotFound(what.into()))
    }
}

fn required(what: &str, value: &str) -> Result<(), DomainError> {
    ensure(!value.trim().is_empty(), &format!("falta {what}"))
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
            path: "~/code/kinal/kinal-web".into(),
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
        assert!(matches!(
            service.handle(remove).await,
            Err(DomainError::NotFound(_))
        ));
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
}
