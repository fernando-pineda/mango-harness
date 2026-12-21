use mh_core::DomainError;
use mh_protocol::agents::find_project;
use mh_protocol::settings::Project;

pub(crate) fn resolve<'a>(
    projects: &'a [Project],
    folder: &str,
) -> Result<&'a Project, DomainError> {
    let folder = folder.trim();
    if folder.starts_with('@') {
        return Err(DomainError::Invalid(format!(
            "las carpetas se escriben con #, por ejemplo #{}",
            folder.trim_start_matches('@')
        )));
    }
    find_project(projects, folder).ok_or_else(|| {
        let known: Vec<_> = projects.iter().map(|p| format!("#{}", p.id)).collect();
        DomainError::NotFound(format!(
            "la carpeta #{}; las carpetas son {}",
            folder.trim_start_matches('#'),
            known.join(", ")
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn projects() -> Vec<Project> {
        [
            ("kinal-web", "Kinal", "~/code/kinal/kinal-web"),
            ("p2", "Shield", "/code/shield/"),
            ("shield-ui", "Shield UI", "/code/shield-ui"),
        ]
        .map(|(id, name, path)| Project {
            id: id.to_owned(),
            name: name.to_owned(),
            path: path.to_owned(),
            instructions: String::new(),
        })
        .to_vec()
    }

    #[test]
    fn a_folder_resolves_by_id_directory_or_name() {
        let projects = projects();
        for (folder, id) in [
            ("#kinal-web", "kinal-web"),
            ("Kinal-Web", "kinal-web"),
            ("#shield", "p2"),
            ("shield ui", "shield-ui"),
        ] {
            assert_eq!(resolve(&projects, folder).unwrap().id, id, "{folder}");
        }
    }

    #[test]
    fn an_at_sign_or_an_unknown_folder_is_refused_with_the_way_out() {
        let projects = projects();
        let reason = |folder: &str| resolve(&projects, folder).unwrap_err().to_string();
        assert!(reason("@kinal-web").contains("#kinal-web"));
        assert!(reason("#other").contains("#kinal-web, #p2, #shield-ui"));
    }
}
