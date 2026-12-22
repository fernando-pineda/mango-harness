use mh_protocol::settings::{Command, Project};
use rune::{El, Tx, col, row, text};

use super::drafts::{self, Field, NEW_PROJECT};
use super::parts::{
    area, code, field, head, help, input, line, page, primary, section, two_columns,
};
use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{body_2_regular, body_regular, icons, rail_row};

pub fn view(s: &AppState, t: &Tokens) -> El {
    let add = primary(t, "project-add", texts::ADD_PROJECT.get(t.lang)).on_press(add);
    let selected = drafts::project(s);
    let mut body = row().items_start().gap(28.0).child(folders(
        s,
        t,
        selected.as_ref().map(|p| p.id.as_str()),
    ));
    if let Some(project) = &selected {
        body = body.child(editor(s, t, &project.id));
    }
    let head = head(
        t,
        texts::PROJECTS.get(t.lang),
        texts::PROJECTS_ABOUT.get(t.lang),
        Some(add),
    );
    page("settings-projects", head, body)
}

fn add(s: &mut AppState, tx: &mut Tx) {
    if !drafts::try_commit(s, drafts::PROJECT, tx) {
        return;
    }
    let id = {
        let projects = &s.client.state().settings.projects;
        (projects.len() + 1..)
            .map(|n| format!("{NEW_PROJECT}{n}"))
            .find(|id| projects.iter().all(|p| p.id != *id))
            .unwrap_or_default()
    };
    s.settings.project = Some(id.clone());
    let lang = s.lang();
    drafts::send(
        s,
        Command::UpsertProject(Project {
            name: texts::NEW_PROJECT.get(lang).into(),
            path: format!("~/code/{id}"),
            instructions: texts::PROJECT_TEMPLATE.get(lang).into(),
            id,
        }),
    );
    tx.focus("project-name", true);
}

fn save(s: &mut AppState, tx: &mut Tx) {
    drafts::save(s, drafts::PROJECT, texts::INSTRUCTIONS_SAVED, tx);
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
        format!("project-{id}"),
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
        if !active && drafts::try_commit(s, drafts::PROJECT, tx) {
            s.settings.project = Some(id.clone());
        }
    })
}

fn editor(s: &AppState, t: &Tokens, id: &str) -> El {
    let name = input(
        s,
        t,
        Field::ProjectName,
        "project-name",
        texts::NAME.get(t.lang),
        false,
    );
    let path = input(
        s,
        t,
        Field::ProjectPath,
        "project-path",
        texts::PATH.get(t.lang),
        true,
    );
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
        .key(format!("project-editor-{id}"))
        .role("group")
        .label(texts::EDIT_PROJECT.get(t.lang))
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
                .child(
                    help(texts::PROJECT_SAVE_ABOUT.get(t.lang), t)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    primary(t, "project-save", texts::SAVE_INSTRUCTIONS.get(t.lang)).on_press(save),
                ),
        )
}
