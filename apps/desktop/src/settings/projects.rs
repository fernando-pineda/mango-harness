use mh_protocol::settings::{Command, Project};
use rune::{Color, Cursor, El, Tx, col, icon, row};

use super::drafts::{self, Field, NEW_PROJECT};
use super::parts::{area, code, field, head, help, input, line, primary, two_columns};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{icons, mono, sans};

const TEMPLATE: &str = "\
# Nuevo proyecto

- Describe aquí las convenciones de PR, pruebas y comunicación.
- Slack: solo borradores.";

pub fn view(s: &AppState, t: &Tokens) -> El {
    let add = primary(t, "project-add", "+ Añadir proyecto").on_press(add);
    let selected = drafts::project(s);
    let mut body = row().mt(14.0).items_start().gap(28.0).child(folders(
        s,
        t,
        selected.as_ref().map(|p| p.id.as_str()),
    ));
    if let Some(project) = &selected {
        body = body.child(editor(s, t, &project.id));
    }
    col()
        .child(head(
            t,
            "Proyectos",
            "Carpetas registradas e instrucciones en texto plano para cada equipo.",
            Some(add),
        ))
        .child(body)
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
    drafts::send(
        s,
        Command::UpsertProject(Project {
            name: "Nuevo proyecto".into(),
            path: format!("~/code/{id}"),
            instructions: TEMPLATE.into(),
            id,
        }),
    );
    tx.focus("project-name", true);
}

fn save(s: &mut AppState, tx: &mut Tx) {
    drafts::save(s, drafts::PROJECT, "Instrucciones guardadas", tx);
}

fn folders(s: &AppState, t: &Tokens, selected: Option<&str>) -> El {
    let settings = &s.client.state().settings;
    let mut list = col()
        .role("listbox")
        .label("Proyectos registrados")
        .gap(1.0);
    for project in &settings.projects {
        list = list.child(folder(s, t, project, selected == Some(&project.id)));
    }
    col()
        .w(276.0)
        .child(
            row()
                .px(6.0)
                .pb(8.0)
                .center_y()
                .justify_between()
                .child(line(
                    "CARPETAS REGISTRADAS",
                    sans(10.0, 600.0, 14.5, 0.085),
                    t.muted,
                ))
                .child(line(
                    format!("{} carpetas", settings.projects.len()),
                    mono(9.5, 400.0, 13.8, -0.02),
                    t.muted,
                )),
        )
        .child(list)
}

fn folder(s: &AppState, t: &Tokens, project: &Project, active: bool) -> El {
    let (fill, ink) = if active {
        (t.selected, t.text)
    } else {
        (Color::TRANSPARENT, t.text_2)
    };
    let name = if active {
        drafts::shown(s, Field::ProjectName, &project.id)
    } else {
        project.name.clone()
    };
    let id = project.id.clone();
    row()
        .key(format!("project-{id}"))
        .role("option")
        .label(format!("{id}, {name}"))
        .checked(active)
        .h(33.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .fill(fill)
        .hover(t.hover)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, t.blue)
        .child(icon(&icons::FOLDER, 14.0).color(t.muted).a11y_hidden())
        .child(
            line(&id, mono(10.5, 400.0, 15.2, -0.025), ink)
                .group_color(t.text)
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .a11y_hidden(),
        )
        .child(line(name, sans(10.5, 400.0, 15.2, 0.0), t.muted).a11y_hidden())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if !active && drafts::try_commit(s, drafts::PROJECT, tx) {
                s.settings.project = Some(id.clone());
            }
        })
}

fn editor(s: &AppState, t: &Tokens, id: &str) -> El {
    let name = input(s, t, Field::ProjectName, "project-name", "Nombre", false);
    let path = input(s, t, Field::ProjectPath, "project-path", "Ruta", true);
    let instructions = area(
        s,
        t,
        Field::ProjectInstructions,
        "project-instructions",
        "Instrucciones del proyecto",
        code(),
        329.6,
    );
    col()
        .key(format!("project-editor-{id}"))
        .role("group")
        .label("Editar proyecto")
        .grow(1.0)
        .min_w(0.0)
        .gap(12.0)
        .child(two_columns(
            field(t, "Nombre", name),
            field(t, "Ruta", path),
            190.0,
            12.0,
        ))
        .child(
            field(t, "Instrucciones del proyecto", instructions).child(help(
                "Texto plano · se aplica a todos los agentes del proyecto.",
                t,
            )),
        )
        .child(
            row()
                .center_y()
                .justify_between()
                .gap(14.0)
                .child(help(
                    "Los cambios se guardan directo en la carpeta del proyecto.",
                    t,
                ))
                .child(primary(t, "project-save", "Guardar instrucciones").on_press(save)),
        )
}
