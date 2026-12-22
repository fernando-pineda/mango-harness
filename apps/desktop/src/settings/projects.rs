use mh_i18n::Text;
use mh_protocol::settings::{Command, Project};
use rune::{Align, El, HasPopup, Side, Tx, col, row, text};

use super::drafts::{self, Field};
use super::parts::{
    area, code, confirmation, field, head, help, input, line, page, primary, secondary, section,
    two_columns,
};
use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{
    POPOVER_GAP, POPOVERS, attach, body_2_regular, body_regular, dismissable, icons, rail_row,
};

const ADD: &str = "project-add";
const NAME: &str = "project-name";
const REMOVE: &str = "project-remove";
const CANCEL: &str = "project-remove-cancel";

pub fn view(s: &AppState, t: &Tokens) -> El {
    let selected = drafts::project(s);
    let mut body = row().items_start().gap(28.0).child(folders(
        s,
        t,
        selected.as_ref().map(|p| p.id.as_str()),
    ));
    if s.settings.adding_project {
        body = body.child(form(s, t));
    } else if let Some(project) = &selected {
        body = body.child(editor(s, t, project));
    }
    let add = (!s.settings.adding_project)
        .then(|| primary(t, ADD, texts::ADD_PROJECT.get(t.lang)).on_press(open_form));
    let head = head(
        t,
        texts::PROJECTS.get(t.lang),
        texts::PROJECTS_ABOUT.get(t.lang),
        add,
    );
    page("settings-projects", head, body)
}

fn open_form(s: &mut AppState, tx: &mut Tx) {
    if drafts::try_commit(s, drafts::PROJECT, tx) {
        s.settings.adding_project = true;
    }
}

pub fn close_form(s: &mut AppState) -> bool {
    let was_open = std::mem::take(&mut s.settings.adding_project);
    if was_open {
        drafts::discard(s, drafts::PROJECT);
    }
    was_open
}

pub fn reopen_form(s: &mut AppState, rejected: &Project) -> bool {
    let mut projects = s.client.state().settings.projects.iter();
    let is_known = projects.any(|p| p.id == rejected.id);
    let mut fields = drafts::PROJECT.iter();
    let is_free = fields.all(|field| !s.settings.drafts.contains_key(field));
    let chosen = s.settings.project.as_ref();
    let is_welcome = chosen.is_some_and(|id| is_free || *id == rejected.id);
    let reopens = !s.settings.adding_project && !is_known && is_welcome;
    if reopens {
        s.settings.adding_project = true;
        s.settings.project = None;
    }
    reopens
}

pub fn cancel(s: &mut AppState, tx: &mut Tx) {
    close_form(s);
    tx.focus_when_shown(ADD, tx.by_keys());
}

fn create(s: &mut AppState, tx: &mut Tx) {
    if let Some(problem) = drafts::problem(s, drafts::PROJECT) {
        return s.notify(problem.get(s.lang()), tx);
    }
    let path = drafts::typed(s, Field::ProjectPath);
    let project = Project {
        id: free_tag(&s.client.state().settings.projects, &path),
        name: drafts::typed(s, Field::ProjectName),
        instructions: drafts::typed(s, Field::ProjectInstructions),
        path,
    };
    close_form(s);
    s.settings.project = Some(project.id.clone());
    tx.focus_when_shown(row_key(&project.id), tx.by_keys());
    drafts::send(s, Command::UpsertProject(project));
}

fn free_tag(projects: &[Project], path: &str) -> String {
    let folder = path.trim_end_matches('/').rsplit('/').next();
    let folder = folder.filter(|f| is_tag(f)).unwrap_or("project");
    let numbered = (2..).map(|n| format!("{folder}-{n}"));
    std::iter::once(folder.to_owned())
        .chain(numbered)
        .find(|id| projects.iter().all(|p| p.id != *id))
        .unwrap_or_default()
}

fn is_tag(folder: &str) -> bool {
    folder.starts_with(|c: char| c.is_ascii_alphanumeric())
        && folder
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn row_key(id: &str) -> String {
    format!("project-row-{id}")
}

fn save(s: &mut AppState, tx: &mut Tx) {
    drafts::save(s, drafts::PROJECT, texts::INSTRUCTIONS_SAVED, tx);
}

fn keep(s: &mut AppState, _: &mut Tx) {
    s.settings.removing_project = None;
}

fn remove(s: &mut AppState, id: &str, tx: &mut Tx) {
    s.settings.removing_project = None;
    s.settings.project = None;
    drafts::discard(s, drafts::PROJECT);
    drafts::send(s, Command::RemoveProject { id: id.into() });
    tx.focus_when_shown(ADD, tx.by_keys());
}

fn folders(s: &AppState, t: &Tokens, selected: Option<&str>) -> El {
    let settings = &s.client.state().settings;
    let mut list = col()
        .role("listbox")
        .label(texts::PROJECT_LIST.get(t.lang))
        .gap(4.0);
    for project in &settings.projects {
        list = list.child(folder(s, t, project, selected == Some(&project.id)));
    }
    col()
        .w(276.0)
        .child(
            row()
                .px(8.0)
                .pb(6.0)
                .center_y()
                .justify_between()
                .child(section(t, texts::FOLDERS.get(t.lang)))
                .child(help(texts::folders(t.lang, settings.projects.len()), t)),
        )
        .child(list)
}

fn folder(s: &AppState, t: &Tokens, project: &Project, active: bool) -> El {
    let b = t.board;
    let name = if active {
        drafts::shown(s, Field::ProjectName, &project.id)
    } else {
        project.name.clone()
    };
    let id = project.id.clone();
    rail_row(
        t,
        row_key(&id),
        format!("{id}, {name}"),
        &icons::FOLDER,
        active,
    )
    .role("option")
    .child(
        text(id.clone())
            .font(body_regular())
            .color(b.text_primary)
            .grow(1.0)
            .min_w(0.0)
            .truncate()
            .a11y_hidden(),
    )
    .child(line(name, body_2_regular(), b.text_secondary).a11y_hidden())
    .on_press(move |s: &mut AppState, tx: &mut Tx| {
        if !active && (close_form(s) || drafts::try_commit(s, drafts::PROJECT, tx)) {
            s.settings.project = Some(id.clone());
        }
    })
}

fn form(s: &AppState, t: &Tokens) -> El {
    let name = name(s, t).on_submit(create);
    let path = path(s, t).on_submit(create);
    let actions = [
        secondary(t, "project-cancel", texts::CANCEL.get(t.lang)).on_press(cancel),
        primary(t, "project-create", texts::ADD.get(t.lang)).on_press(create),
    ];
    sheet(s, t, [name, path], texts::FOLDER_ABOUT, actions)
        .key("project-form")
        .role("form")
        .label(texts::NEW_PROJECT.get(t.lang))
        .on_mount(|_: &mut AppState, tx: &mut Tx| tx.focus_when_shown(NAME, true))
}

fn editor(s: &AppState, t: &Tokens, project: &Project) -> El {
    let actions = [
        removal(s, t, project),
        primary(t, "project-save", texts::SAVE_INSTRUCTIONS.get(t.lang)).on_press(save),
    ];
    sheet(
        s,
        t,
        [name(s, t), path(s, t)],
        texts::PROJECT_SAVE_ABOUT,
        actions,
    )
    .key(format!("project-editor-{}", project.id))
    .role("group")
    .label(texts::EDIT_PROJECT.get(t.lang))
}

fn removal(s: &AppState, t: &Tokens, project: &Project) -> El {
    let is_open = s.settings.removing_project.as_ref() == Some(&project.id);
    let asked = project.id.clone();
    let button = secondary(t, REMOVE, texts::REMOVE_PROJECT.get(t.lang))
        .has_popup(HasPopup::Dialog)
        .expanded(is_open)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.settings.removing_project = (!is_open).then(|| asked.clone());
            if !is_open {
                tx.focus_when_shown(CANCEL, tx.by_keys());
            }
        });
    if !is_open {
        return button;
    }
    let mut agents = s.client.state().agents.agents.iter();
    let mut outcome = texts::REMOVES_PROJECT.get(t.lang).to_owned();
    if agents.any(|agent| agent.folder == project.id) {
        outcome = format!("{outcome} {}", texts::AGENTS_STAY.get(t.lang));
    }
    let removed = project.id.clone();
    let ask = confirmation(
        t,
        "project-removes",
        texts::removes(t.lang, &project.name),
        outcome,
        secondary(t, CANCEL, texts::CANCEL.get(t.lang)).on_press(keep),
        ("project-remove-confirm", texts::REMOVE_PROJECT),
        move |s, tx| remove(s, &removed, tx),
    );
    let ask = dismissable(ask, REMOVE, keep);
    button.portal(
        POPOVERS,
        attach(ask, REMOVE, Side::Top, Align::End, POPOVER_GAP),
    )
}

fn name(s: &AppState, t: &Tokens) -> El {
    let label = texts::NAME.get(t.lang);
    input(s, t, Field::ProjectName, NAME, label, false)
}

fn path(s: &AppState, t: &Tokens) -> El {
    let label = texts::PATH.get(t.lang);
    input(s, t, Field::ProjectPath, "project-path", label, true)
}

fn sheet(s: &AppState, t: &Tokens, [name, path]: [El; 2], about: Text, actions: [El; 2]) -> El {
    let instructions = area(
        s,
        t,
        Field::ProjectInstructions,
        "project-instructions",
        texts::PROJECT_INSTRUCTIONS.get(t.lang),
        code(),
        329.6,
    );
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(12.0)
        .child(two_columns(
            field(t, texts::NAME.get(t.lang), name),
            field(t, texts::PATH.get(t.lang), path),
            190.0,
            12.0,
        ))
        .child(
            field(t, texts::PROJECT_INSTRUCTIONS.get(t.lang), instructions)
                .child(help(texts::PROJECT_INSTRUCTIONS_ABOUT.get(t.lang), t)),
        )
        .child(
            row()
                .center_y()
                .justify_between()
                .gap(14.0)
                .child(help(about.get(t.lang), t).grow(1.0).min_w(0.0))
                .child(row().shrink().gap(8.0).children(actions)),
        )
}
