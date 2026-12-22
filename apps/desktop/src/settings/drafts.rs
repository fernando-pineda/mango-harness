use std::collections::BTreeMap;

use mh_i18n::Text;
use mh_protocol::Command;
use mh_protocol::settings::{self, Project};
use rune::{TextEdit, Tx};

use super::{projects, texts};
use crate::app::AppState;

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
    fn typed(self, text: &str) -> &str {
        match self {
            Self::ProjectPath => text.trim(),
            _ => text,
        }
    }

    fn problem(self, text: &str) -> Option<Text> {
        let text = self.typed(text);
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
    refused: Option<String>,
}

impl Draft {
    fn new(base: String) -> Self {
        Self {
            edit: TextEdit::new(base.clone()),
            base,
            refused: None,
        }
    }

    fn changed(&self) -> bool {
        self.edit.text != self.base
    }

    fn was_refused(&self) -> bool {
        self.refused.as_ref() == Some(&self.edit.text)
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

pub fn set_field(s: &mut AppState, field: Field, value: String) {
    let edit = edit_mut(field)(s);
    edit.replace_text_recorded(&value);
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
        _ if s.settings.adding_project => None,
        Some(id) => projects.iter().find(|p| p.id == *id).cloned(),
        None => projects.first().cloned(),
    }
}

pub fn typed(s: &AppState, field: Field) -> String {
    field.typed(&edit(s, field).text).into()
}

pub fn problem(s: &AppState, fields: &[Field]) -> Option<Text> {
    let mut fields = fields.iter();
    fields.find_map(|field| field.problem(&edit(s, *field).text))
}

pub fn discard(s: &mut AppState, fields: &[Field]) {
    s.settings.drafts.retain(|field, _| !fields.contains(field));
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
    commit_except(s, |_| false);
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
    commit_except(s, Draft::was_refused);
}

fn commit_except(s: &mut AppState, waits: fn(&Draft) -> bool) {
    let is_adding = s.settings.adding_project;
    let (kept, ready): (Drafts, Drafts) = std::mem::take(&mut s.settings.drafts)
        .into_iter()
        .filter(|(_, d)| d.changed())
        .partition(|(field, d)| {
            let is_new = is_adding && PROJECT.contains(field);
            is_new || waits(d) || field.problem(&d.edit.text).is_some()
        });
    s.settings.drafts = kept;
    let merge = |field: Field, value: &mut String| {
        if let Some(draft) = ready.get(&field) {
            field.typed(&draft.edit.text).clone_into(value);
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
            send(s, settings::Command::UpsertProject(after));
        }
    }
}

pub fn restore(s: &mut AppState, rejected: &settings::Command) {
    use settings::Command::{SetChief, SetRules, UpsertProject};
    s.settings.drafts.retain(|_, draft| draft.changed());
    let texts = match rejected.clone() {
        SetChief(chief) => vec![
            (Field::ChiefName, chief.name),
            (Field::ChiefInstructions, chief.instructions),
        ],
        SetRules(rules) => vec![
            (Field::RulesText, rules.text),
            (Field::SkillPath, rules.skill_path),
        ],
        UpsertProject(rejected)
            if projects::reopen_form(s, &rejected)
                || project(s).is_some_and(|p| p.id == rejected.id) =>
        {
            vec![
                (Field::ProjectName, rejected.name),
                (Field::ProjectPath, rejected.path),
                (Field::ProjectInstructions, rejected.instructions),
            ]
        }
        _ => Vec::new(),
    };
    for (field, text) in texts {
        let base = stored(s, field);
        if text != base {
            let edit = TextEdit::new(text.clone());
            let refused = Some(text);
            let draft = Draft {
                edit,
                base,
                refused,
            };
            s.settings.drafts.entry(field).or_insert(draft);
        }
    }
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
        Field::ProjectInstructions if s.settings.adding_project => {
            texts::PROJECT_TEMPLATE.get(s.lang()).into()
        }
        Field::ProjectInstructions => project().instructions,
    }
}
