use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mh_i18n::Text;
use mh_protocol::settings::{Command, Project};
use rune::{
    Align, Color, Cursor, Cx, El, HasPopup, Side, TextEdit, Tx, Waker, col, el, icon, row, text,
};
use serde::Deserialize;

use super::drafts::{self, Field};
use super::parts::{
    area, code, confirmation, field, head, help, input, line, page, primary, secondary, section,
    two_columns,
};
use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{
    Button, ButtonKind, ButtonSize, CloseSize, POPOVER_GAP, POPOVERS, attach, body_2_regular,
    body_medium, body_regular, close_button, dismissable, icons, modal, modal_backdrop,
    modal_header, modal_title, rail_row,
};

const ADD: &str = "project-add";
const NAME: &str = "project-name";
const REMOVE: &str = "project-remove";
const CANCEL: &str = "project-remove-cancel";
const BROWSE: &str = "project-path-browse";
const FOLDER_MODAL: &str = "project-folder-modal";
const MAX_FS_BYTES: usize = 512 * 1024;

#[derive(Clone, Debug, Deserialize)]
struct FsListResponse {
    home: String,
    path: String,
    parent: Option<String>,
    folders: Vec<String>,
}

#[derive(Default)]
pub struct FolderBrowser {
    pub open: bool,
    waker: Option<Waker>,
    loading: bool,
    error: Option<String>,
    home: String,
    current: String,
    parent: Option<String>,
    folders: Vec<String>,
    query: TextEdit,
    pending: Option<Receiver<Result<FsListResponse, String>>>,
}

impl FolderBrowser {
    pub fn wake_with(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        match rx.try_recv() {
            Ok(Ok(list)) => {
                self.home = list.home;
                self.current = list.path;
                self.parent = list.parent;
                self.folders = list.folders;
                self.error = None;
                self.loading = false;
                self.pending = None;
                true
            }
            Ok(Err(error)) => {
                self.error = Some(error);
                self.loading = false;
                self.pending = None;
                true
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.loading = false;
                self.pending = None;
                true
            }
            Err(mpsc::TryRecvError::Empty) => false,
        }
    }

    pub fn close(&mut self) -> bool {
        let was = self.open;
        self.open = false;
        self.query = TextEdit::default();
        self.pending = None;
        self.loading = false;
        was
    }
}

fn local_fs_list(path: Option<&str>) -> Result<FsListResponse, String> {
    let home = std::env::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    let mut target = match path.map(str::trim).filter(|s| !s.is_empty()) {
        None | Some("~") => home.clone(),
        Some(p) if p.starts_with("~/") => home.join(&p[2..]),
        Some(p) => PathBuf::from(p),
    };
    let resolved = loop {
        if target.is_dir() {
            break std::fs::canonicalize(&target).unwrap_or(target);
        }
        if !target.pop() {
            break std::fs::canonicalize(&home).unwrap_or_else(|_| home.clone());
        }
    };
    let entries = std::fs::read_dir(&resolved).map_err(|e| e.to_string())?;
    let mut folders = Vec::new();
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let is_dir = ft.is_dir()
            || (ft.is_symlink() && std::fs::metadata(entry.path()).is_ok_and(|m| m.is_dir()));
        if !is_dir {
            continue;
        }
        if let Ok(name) = entry.file_name().into_string() {
            folders.push(name);
        }
    }
    folders.sort_by_key(|a| a.to_ascii_lowercase());
    let parent = resolved
        .parent()
        .map(|p| p.display().to_string())
        .filter(|p| p != &resolved.display().to_string());
    Ok(FsListResponse {
        home: home.display().to_string(),
        path: resolved.display().to_string(),
        parent,
        folders,
    })
}

pub fn open_folder_browser(s: &mut AppState) {
    let current = drafts::typed(s, Field::ProjectPath);
    let start = (!current.trim().is_empty()).then_some(current);
    browse_dir(s, start);
}

fn browse_dir(s: &mut AppState, path: Option<String>) {
    s.settings.folder_browser.open = true;
    s.settings.folder_browser.query = TextEdit::default();
    if s.client.endpoint().is_none() {
        match local_fs_list(path.as_deref()) {
            Ok(list) => {
                let fb = &mut s.settings.folder_browser;
                fb.home = list.home;
                fb.current = list.path;
                fb.parent = list.parent;
                fb.folders = list.folders;
                fb.error = None;
                fb.loading = false;
            }
            Err(err) => {
                s.settings.folder_browser.error = Some(err);
                s.settings.folder_browser.loading = false;
            }
        }
        return;
    }
    let query_url = match path.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(dir) => {
            let mut url = url::Url::parse("http://daemon/v1/fs/list").unwrap();
            url.query_pairs_mut().append_pair("path", dir);
            format!("/v1/fs/list?{}", url.query().unwrap_or(""))
        }
        None => "/v1/fs/list".to_owned(),
    };
    let fetch = s.client.fetcher(&query_url);
    let waker = s.settings.folder_browser.waker.clone();
    let (tx, rx) = mpsc::channel();
    s.settings.folder_browser.loading = true;
    s.settings.folder_browser.error = None;
    s.settings.folder_browser.pending = Some(rx);
    std::thread::spawn(move || {
        let result = fetch(MAX_FS_BYTES)
            .map_err(|e| e.to_string())
            .and_then(|bytes| {
                serde_json::from_slice::<FsListResponse>(&bytes).map_err(|e| e.to_string())
            });
        let _ = tx.send(result);
        if let Some(wake) = waker {
            wake();
        }
    });
}

fn with_tilde(path: &str, home: &str) -> String {
    if home.is_empty() {
        return path.to_owned();
    }
    let trimmed = home.trim_end_matches('/');
    if path == trimmed {
        "~".to_owned()
    } else if let Some(rest) = path.strip_prefix(trimmed).and_then(|r| r.strip_prefix('/')) {
        format!("~/{rest}")
    } else {
        path.to_owned()
    }
}

fn join_dir(base: &str, child: &str) -> String {
    if base == "/" {
        format!("/{child}")
    } else {
        format!("{}/{child}", base.trim_end_matches('/'))
    }
}

fn pick_current_folder(s: &mut AppState) {
    let chosen = s.settings.folder_browser.current.clone();
    let home = s.settings.folder_browser.home.clone();
    s.settings.folder_browser.close();
    if chosen.is_empty() {
        return;
    }
    let display = with_tilde(&chosen, &home);
    drafts::set_field(s, Field::ProjectPath, display);
    if drafts::typed(s, Field::ProjectName).trim().is_empty()
        && let Some(base) = chosen.trim_end_matches('/').rsplit('/').next()
        && !base.is_empty()
    {
        drafts::set_field(s, Field::ProjectName, base.to_owned());
    }
}

pub fn view(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> El {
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
    let mut view = page("settings-projects", head, body);
    if s.settings.folder_browser.open {
        view = view.portal(POPOVERS, folder_modal(s, cx, t));
    }
    view
}

fn folder_modal(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> El {
    let b = t.board;
    let fb = &s.settings.folder_browser;
    let (width, height) = cx.window_size();
    let modal_w = (width * 0.6).clamp(400.0, 540.0);
    let modal_h = (height * 0.65).clamp(360.0, 480.0);
    let query = fb.query.text.trim().to_ascii_lowercase();
    let shown_path = if fb.current.is_empty() {
        texts::LOADING.get(t.lang).to_owned()
    } else {
        with_tilde(&fb.current, &fb.home)
    };
    let parent_path = fb.parent.clone();
    let can_up = parent_path.is_some();

    let close_btn = close_button(
        t,
        "folder-modal-close",
        texts::CLOSE.get(t.lang),
        CloseSize::Sm,
    )
    .on_press(|s: &mut AppState| {
        s.settings.folder_browser.close();
    });

    let header = modal_header(
        modal_title(t, texts::CHOOSE_FOLDER.get(t.lang)),
        [close_btn],
    );

    let search_input = crate::ui::input(
        t,
        &fb.query,
        body_regular(),
        texts::SEARCH_FOLDERS.get(t.lang),
        texts::SEARCH_FOLDERS.get(t.lang),
    )
    .key("folder-modal-search")
    .w_full()
    .on_edit(|s: &mut AppState| &mut s.settings.folder_browser.query);

    let mut search_bar = row()
        .w_full()
        .h(34.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .fill(b.background_primary_default)
        .border(1.0, b.border_button_default)
        .child(
            icon(&icons::SEARCH, 15.0)
                .color(b.foreground_icon_tertiary)
                .a11y_hidden(),
        )
        .child(el().grow(1.0).min_w(0.0).child(search_input));
    if !query.is_empty() {
        search_bar = search_bar.child(
            el().key("folder-modal-search-clear")
                .role("button")
                .size(20.0, 20.0)
                .radius(6.0)
                .center()
                .cursor(Cursor::Pointer)
                .hover_fill(b.background_primary_hover)
                .child(
                    icon(&icons::CLOSE, 14.0)
                        .color(b.foreground_icon_tertiary)
                        .a11y_hidden(),
                )
                .on_press(|s: &mut AppState| s.settings.folder_browser.query = TextEdit::default()),
        );
    }

    let up_btn = Button::new("folder-modal-up", texts::PARENT_FOLDER.get(t.lang))
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Xs)
        .disabled(!can_up)
        .leading_icon(&icons::SEND)
        .build(t)
        .on_press(move |s: &mut AppState| {
            if let Some(parent) = &parent_path {
                browse_dir(s, Some(parent.clone()));
            }
        });

    let nav_bar = row().w_full().center_y().gap(8.0).child(up_btn).child(
        text(shown_path)
            .font(code())
            .color(b.text_secondary)
            .grow(1.0)
            .min_w(0.0)
            .truncate(),
    );

    let mut list_col = col()
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .gap(2.0)
        .scroll(rune::ScrollSpec::default());

    if fb.loading {
        list_col = list_col.child(
            el().padding(12.0)
                .child(help(texts::LOADING.get(t.lang), t)),
        );
    } else if let Some(err) = &fb.error {
        list_col = list_col.child(
            el().padding(12.0).child(
                text(err.clone())
                    .font(body_2_regular())
                    .color(b.text_destructive)
                    .wrap(),
            ),
        );
    } else {
        let mut shown = 0usize;
        for name in &fb.folders {
            if name.starts_with('.') && !query.starts_with('.') {
                continue;
            }
            if !query.is_empty() && !name.to_ascii_lowercase().contains(&query) {
                continue;
            }
            shown += 1;
            let next_path = join_dir(&fb.current, name);
            list_col = list_col.child(
                row()
                    .key(format!("folder-entry-{name}"))
                    .role("button")
                    .label(name.clone())
                    .w_full()
                    .h(34.0)
                    .px(10.0)
                    .gap(8.0)
                    .center_y()
                    .radius(8.0)
                    .fill(Color::TRANSPARENT)
                    .hover_fill(b.background_primary_hover)
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .focus_ring(2.0, -2.0, b.border_focus_ring)
                    .child(
                        icon(&icons::FOLDER, 15.0)
                            .color(b.foreground_icon_secondary)
                            .a11y_hidden(),
                    )
                    .child(
                        text(name.clone())
                            .font(body_medium())
                            .color(b.text_primary)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate()
                            .a11y_hidden(),
                    )
                    .child(
                        icon(&icons::CHEVRON_RIGHT_SMALL, 12.0)
                            .color(b.foreground_icon_tertiary)
                            .a11y_hidden(),
                    )
                    .on_press(move |s: &mut AppState| browse_dir(s, Some(next_path.clone()))),
            );
        }
        if shown == 0 {
            list_col = list_col.child(
                el().padding(12.0)
                    .child(help(texts::NO_FOLDERS.get(t.lang), t)),
            );
        }
    }

    let footer = row()
        .w_full()
        .pt(12.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], b.separator_border)
        .border_layout()
        .justify_end()
        .gap(8.0)
        .child(
            secondary(t, "folder-modal-cancel", texts::CANCEL.get(t.lang)).on_press(
                |s: &mut AppState| {
                    s.settings.folder_browser.close();
                },
            ),
        )
        .child(
            primary(t, "folder-modal-use", texts::USE_THIS_FOLDER.get(t.lang))
                .disabled(fb.current.is_empty())
                .on_press(|s: &mut AppState| pick_current_folder(s)),
        );

    let dialog = modal(t, FOLDER_MODAL, texts::CHOOSE_FOLDER.get(t.lang))
        .size(modal_w, modal_h)
        .on_escape(|s: &mut AppState, _| {
            s.settings.folder_browser.close();
        })
        .focus_return(BROWSE)
        .child(
            col().w_full().h_full().child(header).child(
                col()
                    .grow(1.0)
                    .min_h(0.0)
                    .w_full()
                    .px(20.0)
                    .pb(16.0)
                    .gap(10.0)
                    .child(search_bar)
                    .child(nav_bar)
                    .child(list_col)
                    .child(footer),
            ),
        );

    el().key("folder-modal-layer")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .child(
            modal_backdrop("folder-modal-scrim").on_press(|s: &mut AppState| {
                s.settings.folder_browser.close();
            }),
        )
        .child(dialog)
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
    let path = path_control(s, t, true);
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
        [name(s, t), path_control(s, t, false)],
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

fn path_control(s: &AppState, t: &Tokens, submit_on_enter: bool) -> El {
    let label = texts::PATH.get(t.lang);
    let mut field_el = input(s, t, Field::ProjectPath, "project-path", label, true);
    if submit_on_enter {
        field_el = field_el.on_submit(create);
    }
    let browse = Button::new(BROWSE, texts::BROWSE.get(t.lang))
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Small)
        .leading_icon(&icons::FOLDER)
        .build(t)
        .on_press(|s: &mut AppState| {
            let current = drafts::typed(s, Field::ProjectPath);
            let start = (!current.trim().is_empty()).then_some(current);
            browse_dir(s, start);
        });
    row()
        .w_full()
        .center_y()
        .gap(6.0)
        .child(el().grow(1.0).min_w(0.0).child(field_el.w_full()))
        .child(browse)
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
            280.0,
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
