use rune::{
    Align, El, Key, KeyEvent, PointerEvent, ScrollSpec, Side, TextEdit, Tx, col, icon, row, text,
};

use super::composer::{COMPOSER, COMPOSER_BOX};
use super::texts;
use crate::app::{AppState, SettingsSection};
use crate::settings;
use crate::theme::Tokens;
use crate::ui::{self, icons};

const OPENERS: [char; 5] = ['(', '[', '{', '"', '\''];
const PICKER: &str = "picker";
const SEARCH: &str = "picker-search";
const LIST: &str = "picker-list";
const ADD_ROW: &str = "picker-add-project";
const LIST_H: f32 = 204.0;

#[derive(Default)]
pub struct Picker {
    query: String,
    pub index: usize,
}

fn query_at(edit: &TextEdit) -> Option<(usize, String)> {
    let before = &edit.text[..edit.focus];
    let is_word = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
    let start = before.rfind(|c| !is_word(c))?;
    let query = before[start..].strip_prefix('#')?;
    let is_apart = before[..start]
        .chars()
        .next_back()
        .is_none_or(|c| c.is_whitespace() || OPENERS.contains(&c));
    let in_token = edit.pills().any(|(range, _)| range.contains(&start));
    let is_open = !query.ends_with('.') && edit.anchor == edit.focus;
    let matches = is_apart && !in_token && is_open;
    matches.then(|| (start, query.to_lowercase()))
}

fn rank(folder: &str, query: &str) -> Option<u8> {
    let namespace = query.split('-').next().unwrap_or_default();
    let folder = folder.to_lowercase();
    if folder == query {
        Some(0)
    } else if folder.starts_with(query) {
        Some(1)
    } else if folder
        .strip_prefix(namespace)
        .is_some_and(|rest| rest.starts_with('-'))
    {
        Some(2)
    } else {
        folder.contains(query).then_some(3)
    }
}

fn suggestions(s: &AppState, query: &str) -> Vec<String> {
    let state = s.client.state();
    let mut folders: Vec<&String> = state
        .settings
        .projects
        .iter()
        .map(|p| &p.id)
        .chain(state.agents.agents.iter().map(|a| &a.folder))
        .collect();
    folders.sort();
    folders.dedup();
    let mut ranked: Vec<(u8, String)> = folders
        .into_iter()
        .filter_map(|f| Some((rank(f, query)?, f.clone())))
        .collect();
    ranked.sort();
    ranked.into_iter().map(|(_, folder)| folder).collect()
}

pub fn items(s: &AppState) -> Vec<String> {
    let Some(picker) = &s.shell.picker else {
        return Vec::new();
    };
    let search = s.shell.picker_search.text.trim().to_lowercase();
    let mut found = suggestions(s, &picker.query);
    found.retain(|f| f.to_lowercase().contains(&search));
    found
}

fn has_folders(s: &AppState) -> bool {
    !suggestions(s, "").is_empty()
}

pub fn add_project(s: &mut AppState) {
    let edit = &mut s.shell.composer;
    if let Some((start, _)) = query_at(edit).filter(|(_, query)| query.is_empty()) {
        edit.set_selection(start, edit.focus);
        edit.insert("");
    }
    s.shell.picker = None;
    settings::open(s, SettingsSection::Projects);
}

pub fn refresh(s: &mut AppState) {
    let found = query_at(&s.shell.composer);
    let start = found.as_ref().map(|(start, _)| *start);
    if s.shell.dismissed_query != start {
        s.shell.dismissed_query = None;
    }
    let is_dismissed = s.shell.dismissed_query.is_some();
    let has_answer = |query: &String| {
        let first_step = s.ready && query.is_empty();
        first_step || !suggestions(s, query).is_empty()
    };
    let query = found
        .map(|(_, query)| query)
        .filter(|query| !is_dismissed && has_answer(query));
    s.shell.picker = match (query, s.shell.picker.take()) {
        (None, _) => None,
        (Some(query), Some(picker)) if picker.query == query => Some(picker),
        (Some(query), _) => {
            s.shell.picker_search = TextEdit::default();
            Some(Picker { query, index: 0 })
        }
    };
}

pub fn follow_caret(s: &mut AppState) {
    if s.shell.picker.is_some() {
        refresh(s);
    }
}

pub fn follow_focus(s: &mut AppState, _: bool, tx: &mut Tx) {
    let is_inside = tx.focus_within(COMPOSER) || tx.focus_within(PICKER);
    if tx.focused().is_some() && !is_inside {
        s.shell.picker = None;
    }
}

pub fn reopen(s: &mut AppState) {
    s.shell.dismissed_query = None;
    refresh(s);
}

fn dismiss(s: &mut AppState) {
    s.shell.dismissed_query = query_at(&s.shell.composer).map(|(start, _)| start);
    s.shell.picker = None;
}

fn choose(s: &mut AppState, folder: &str, tx: &mut Tx) {
    s.shell.picker = None;
    tx.focus(COMPOSER, false);
    let edit = &mut s.shell.composer;
    let Some((start, _)) = query_at(edit) else {
        return;
    };
    let caret = edit.focus;
    edit.undo_group(|edit| {
        edit.replace_with_pill(start..caret, folder, &format!("#{folder}"));
        if edit.text[edit.focus..].starts_with(' ') {
            edit.set_caret(edit.focus + 1);
        } else {
            edit.insert(" ");
        }
    });
}

fn row_key(folder: &str) -> String {
    format!("pick-{folder}")
}

pub fn lit_row(s: &AppState) -> String {
    let index = s.shell.picker.as_ref().map(|picker| picker.index);
    if index.is_some() && !has_folders(s) {
        return ADD_ROW.into();
    }
    let folder = index.and_then(|index| items(s).into_iter().nth(index));
    folder.map(|folder| row_key(&folder)).unwrap_or_default()
}

fn light(picker: &mut Picker, found: &[String], index: usize, tx: &mut Tx) {
    picker.index = index;
    if let Some(folder) = found.get(index) {
        tx.scroll_into_view(row_key(folder));
    }
}

fn light_first(picker: &mut Picker, tx: &mut Tx) {
    picker.index = 0;
    tx.scroll_to_y(LIST, 0.0);
}

pub fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let found = items(s);
    let Some(picker) = &mut s.shell.picker else {
        return false;
    };
    let count = found.len().max(1);
    let index = picker.index.min(count - 1);
    picker.index = index;
    match ev.key {
        Key::Down => light(picker, &found, (index + 1) % count, tx),
        Key::Up => light(picker, &found, (index + count - 1) % count, tx),
        Key::Escape if !s.shell.picker_search.text.is_empty() => {
            s.shell.picker_search.replace_text_recorded("");
            light_first(picker, tx);
        }
        Key::Escape => {
            dismiss(s);
            tx.focus(COMPOSER, false);
        }
        Key::Enter | Key::Tab if !ev.mods.shift => match found.get(index) {
            Some(folder) => choose(s, folder, tx),
            None if !has_folders(s) => add_project(s),
            None => {}
        },
        _ => {
            light_first(picker, tx);
            return false;
        }
    }
    true
}

fn search(s: &AppState, t: &Tokens) -> El {
    let b = t.board;
    let hint = texts::SEARCH_PROJECT.get(t.lang);
    let input = ui::input(t, &s.shell.picker_search, ui::body_medium(), hint, "")
        .key(SEARCH)
        .placeholder(hint, b.text_tertiary)
        .caret_color(b.accent_500)
        .single_line()
        .h(20.0)
        .grow(1.0)
        .min_w(0.0)
        .active_descendant(lit_row(s))
        .on_edit(|s: &mut AppState| &mut s.shell.picker_search)
        .on_key_preview(on_key);
    row()
        .role("textbox")
        .pt(4.0)
        .px(8.0)
        .gap(5.0)
        .center_y()
        .child(input)
        .child(
            icon(&icons::SEARCH, 16.0)
                .color(b.foreground_icon_secondary)
                .a11y_hidden(),
        )
}

fn list(t: &Tokens) -> El {
    col()
        .key(LIST)
        .role("listbox")
        .label(texts::FOLDERS.get(t.lang))
        .gap(2.0)
        .max_h(LIST_H)
        .scroll(ScrollSpec::default())
}

fn first_project(t: &Tokens) -> El {
    let label = texts::ADD_PROJECT.get(t.lang);
    let add = ui::menu_item(t, ADD_ROW, label, true)
        .child(
            icon(&icons::PLUS, 16.0)
                .color(t.board.foreground_icon_secondary)
                .a11y_hidden(),
        )
        .child(
            text(label)
                .font(ui::body_medium())
                .color(t.board.text_primary)
                .a11y_hidden(),
        )
        .focusable(false)
        .on_pointer_move_any(|_, tx| tx.live_only())
        .on_press(add_project);
    list(t).child(add)
}

fn folders(s: &AppState, t: &Tokens, picker: &Picker) -> El {
    let b = t.board;
    let found = items(s);
    let mut list = list(t);
    if found.is_empty() {
        list = list.child(
            text(texts::NO_MATCHES.get(t.lang))
                .font(ui::body_2_regular())
                .color(b.text_tertiary)
                .px(8.0)
                .py(6.0),
        );
    }
    for (index, folder) in found.into_iter().enumerate() {
        let chosen = folder.clone();
        list = list.child(
            ui::menu_item(t, row_key(&folder), folder.clone(), index == picker.index)
                .child(
                    icon(&icons::FOLDER, 16.0)
                        .color(b.foreground_icon_secondary)
                        .a11y_hidden(),
                )
                .child(
                    text(folder)
                        .font(ui::body_medium())
                        .color(b.text_primary)
                        .shrink()
                        .truncate()
                        .a11y_hidden(),
                )
                .focusable(false)
                .on_pointer_move_local(move |s: &mut AppState, _: PointerEvent, tx: &mut Tx| {
                    match &mut s.shell.picker {
                        Some(picker) if picker.index != index => picker.index = index,
                        _ => tx.live_only(),
                    }
                })
                .on_press(move |s: &mut AppState, tx: &mut Tx| choose(s, &chosen, tx)),
        );
    }
    list
}

pub fn view(s: &AppState, t: &Tokens, picker: &Picker) -> El {
    let surface = ui::menu(t, PICKER, texts::ASSIGN_PROJECT.get(t.lang))
        .role("dialog")
        .w(312.0)
        .on_focus_within_change(follow_focus);
    let surface = if has_folders(s) {
        surface.child(search(s, t)).child(folders(s, t, picker))
    } else {
        let title = ui::menu_label(t, texts::NO_PROJECTS.get(t.lang));
        surface.child(title).child(first_project(t))
    };
    let surface = ui::attach(
        surface,
        COMPOSER_BOX,
        Side::Top,
        Align::Start,
        ui::POPOVER_GAP,
    );
    ui::dismissable(
        surface.preserve_focus_on_press(true),
        COMPOSER_BOX,
        |s: &mut AppState, _| dismiss(s),
    )
    .focus_return(COMPOSER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_query_is_the_hash_word_at_the_caret() {
        for (text, query) in [
            ("#", Some((0, ""))),
            ("revisa #Kin", Some((7, "kin"))),
            ("revisa (#kin", Some((8, "kin"))),
            ("#my_app", Some((0, "my_app"))),
            ("#site.v2", Some((0, "site.v2"))),
            ("#kinal-web ", None),
            ("revisa #kinal-web.", None),
            ("#kinal-web arregla", None),
            ("tarea#12", None),
            ("sin proyecto", None),
            ("@kinal", None),
        ] {
            let mut edit = TextEdit::new(text);
            edit.set_caret(text.len());
            let found = query_at(&edit);
            let found = found
                .as_ref()
                .map(|(start, query)| (*start, query.as_str()));
            assert_eq!(found, query, "{text:?}");
        }
    }

    #[test]
    fn ranking_prefers_exact_then_prefix_then_namespace() {
        assert_eq!(rank("kinal-web", "kinal-web"), Some(0));
        assert_eq!(rank("kinal-web", "kin"), Some(1));
        assert_eq!(rank("kinal-app", "kinal-web"), Some(2));
        assert_eq!(rank("mango-ios", "ios"), Some(3));
        assert_eq!(rank("shield", "kinal"), None);
    }
}
