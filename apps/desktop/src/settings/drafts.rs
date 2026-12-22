use std::collections::BTreeMap;

use mh_i18n::Text;
use mh_protocol::Command;
use mh_protocol::settings::{self, Project};
use rune::{TextEdit, Tx};

use super::texts;
use crate::app::AppState;

pub const NEW_PROJECT: &str = "new-project-";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Field {
    ChiefName,
    ChiefInstructions,
    RulesText,
    SkillPath,
    ProjectName,
    ProjectPath,
    ProjectInstructions,
}

impl Field {
    fn problem(self, text: &str) -> Option<Text> {
        let blank = text.trim().is_empty();
        match self {
            Self::ChiefName | Self::ProjectName if blank => Some(texts::NEEDS_NAME),
            Self::SkillPath if blank => Some(texts::NEEDS_SKILL_PATH),
            Self::ProjectPath if !text.starts_with('/') && !text.starts_with("~/") => {
                Some(texts::NEEDS_FULL_PATH)
            }
            _ => None,
        }
    }
}

pub const CHIEF: &[Field] = &[Field::ChiefName, Field::ChiefInstructions];
pub const RULES: &[Field] = &[Field::RulesText, Field::SkillPath];
pub const PROJECT: &[Field] = &[
    Field::ProjectName,
    Field::ProjectPath,
    Field::ProjectInstructions,
];

pub type Drafts = BTreeMap<Field, Draft>;

pub struct Draft {
    pub edit: TextEdit,
    base: String,
}

impl Draft {
    fn new(base: String) -> Self {
        Self {
            edit: TextEdit::new(base.clone()),
            base,
        }
    }

    fn changed(&self) -> bool {
        self.edit.text != self.base
    }

    fn holds(&self, stored: &str) -> bool {
        self.changed() || self.base == stored
    }
}

pub fn edit(s: &AppState, field: Field) -> TextEdit {
    let stored = stored(s, field);
    match s.settings.drafts.get(&field) {
        Some(draft) if draft.holds(&stored) => draft.edit.clone(),
        _ => TextEdit::new(stored),
    }
}

pub fn edit_mut(field: Field) -> impl for<'a> Fn(&'a mut AppState) -> &'a mut TextEdit + 'static {
    move |s| {
        let stored = stored(s, field);
        if PROJECT.contains(&field) && s.settings.project.is_none() {
            s.settings.project = project(s).map(|p| p.id);
        }
        let draft = s
            .settings
            .drafts
            .entry(field)
            .or_insert_with(|| Draft::new(stored.clone()));
        if !draft.holds(&stored) {
            *draft = Draft::new(stored);
        }
        &mut draft.edit
    }
}

pub fn shown(s: &AppState, field: Field, fallback: &str) -> String {
    let draft = edit(s, field);
    match field.problem(&draft.text) {
        Some(_) => fallback.into(),
        None => draft.text.clone(),
    }
}

pub fn project(s: &AppState) -> Option<Project> {
    let projects = &s.client.state().settings.projects;
    match &s.settings.project {
        Some(id) => projects.iter().find(|p| p.id == *id).cloned(),
        None => projects.first().cloned(),
    }
}

pub fn try_commit(s: &mut AppState, fields: &[Field], tx: &mut Tx) -> bool {
    let problem = fields.iter().find_map(|field| {
        let draft = s.settings.drafts.get(field).filter(|d| d.changed())?;
        field.problem(&draft.edit.text)
    });
    if let Some(problem) = problem {
        s.notify(problem.get(s.lang()), tx);
        return false;
    }
    commit(s);
    true
}

pub fn save(s: &mut AppState, fields: &[Field], done: Text, tx: &mut Tx) {
    if try_commit(s, fields, tx) {
        s.notify(done.get(s.lang()), tx);
    }
}

pub fn send(s: &mut AppState, command: settings::Command) {
    s.client.send(Command::Settings(command));
}

pub fn commit(s: &mut AppState) {
    let (kept, ready): (Drafts, Drafts) = std::mem::take(&mut s.settings.drafts)
        .into_iter()
        .filter(|(_, d)| d.changed())
        .partition(|(field, d)| field.problem(&d.edit.text).is_some());
    s.settings.drafts = kept;
    let merge = |field: Field, value: &mut String| {
        if let Some(draft) = ready.get(&field) {
            value.clone_from(&draft.edit.text);
        }
    };
    let current = s.client.state().settings.clone();

    let mut chief = current.chief.clone();
    merge(Field::ChiefName, &mut chief.name);
    merge(Field::ChiefInstructions, &mut chief.instructions);
    if chief != current.chief {
        send(s, settings::Command::SetChief(chief));
    }

    let mut rules = current.rules.clone();
    merge(Field::RulesText, &mut rules.text);
    merge(Field::SkillPath, &mut rules.skill_path);
    if rules != current.rules {
        send(s, settings::Command::SetRules(rules));
    }

    if let Some(before) = project(s) {
        let mut after = before.clone();
        merge(Field::ProjectName, &mut after.name);
        merge(Field::ProjectPath, &mut after.path);
        merge(Field::ProjectInstructions, &mut after.instructions);
        if after != before {
            save_project(s, &current.projects, before, after);
        }
    }
}

pub fn restore(s: &mut AppState, rejected: &settings::Command) {
    use settings::Command::{SetChief, SetRules, UpsertProject};
    let texts = match rejected.clone() {
        SetChief(chief) => vec![
            (Field::ChiefName, chief.name),
            (Field::ChiefInstructions, chief.instructions),
        ],
        SetRules(rules) => vec![
            (Field::RulesText, rules.text),
            (Field::SkillPath, rules.skill_path),
        ],
        UpsertProject(rejected) if project(s).is_some_and(|p| p.id == rejected.id) => vec![
            (Field::ProjectName, rejected.name),
            (Field::ProjectPath, rejected.path),
            (Field::ProjectInstructions, rejected.instructions),
        ],
        _ => Vec::new(),
    };
    for (field, text) in texts {
        let base = stored(s, field);
        if text != base {
            let edit = TextEdit::new(text);
            let draft = Draft { edit, base };
            s.settings.drafts.entry(field).or_insert(draft);
        }
    }
}

fn save_project(s: &mut AppState, projects: &[Project], before: Project, mut after: Project) {
    let folder = after.path.trim_end_matches('/').rsplit('/').next();
    let folder = folder
        .filter(|_| before.id.starts_with(NEW_PROJECT))
        .filter(|f| is_folder_tag(f) && !projects.iter().any(|p| p.id == *f))
        .map(str::to_owned);
    let Some(folder) = folder else {
        return send(s, settings::Command::UpsertProject(after));
    };
    s.settings.project = Some(folder.clone());
    after.id = folder;
    send(s, settings::Command::UpsertProject(after));
    send(s, settings::Command::RemoveProject { id: before.id });
}

fn is_folder_tag(folder: &str) -> bool {
    folder.starts_with(|c: char| c.is_ascii_alphanumeric())
        && folder
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn stored(s: &AppState, field: Field) -> String {
    let settings = &s.client.state().settings;
    let project = || project(s).unwrap_or_default();
    match field {
        Field::ChiefName => settings.chief.name.clone(),
        Field::ChiefInstructions => settings.chief.instructions.clone(),
        Field::RulesText => settings.rules.text.clone(),
        Field::SkillPath => settings.rules.skill_path.clone(),
        Field::ProjectName => project().name,
        Field::ProjectPath => project().path,
        Field::ProjectInstructions => project().instructions,
    }
}
