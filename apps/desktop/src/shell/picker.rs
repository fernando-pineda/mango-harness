use mh_protocol::agents::AgentAvatar;
use mh_protocol::settings::Avatar;
use rune::{
    Align, El, Key, KeyEvent, PointerEvent, ScrollSpec, Side, TextEdit, Tx, col, el, icon, row,
    text,
};

use super::composer::{COMPOSER, COMPOSER_BOX};
use super::texts;
use crate::app::{AppState, SettingsSection};
use crate::avatar;
use crate::settings;
use crate::theme::Tokens;
use crate::ui::{self, icons, provider_picker};

const OPENERS: [char; 5] = ['(', '[', '{', '"', '\''];
const PICKER: &str = "picker";
const SEARCH: &str = "picker-search";
const LIST: &str = "picker-list";
const ADD_ROW: &str = "picker-add-project";
const LIST_H: f32 = 204.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickerKind {
    #[default]
    Project,
    Mention,
}

#[derive(Default)]
pub struct Picker {
    pub kind: PickerKind,
    query: String,
    pub index: usize,
}

#[derive(Clone)]
enum MentionFace {
    Profile(Avatar),
    Deployed(AgentAvatar),
}

#[derive(Clone)]
struct MentionCandidate {
    key: String,
    name: String,
    detail: String,
    face: MentionFace,
}

fn query_at(edit: &TextEdit) -> Option<(usize, PickerKind, String)> {
    let before = &edit.text[..edit.focus];
    let is_word = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
    let start = before.rfind(|c| !is_word(c))?;
    let (kind, query) = if let Some(q) = before[start..].strip_prefix('#') {
        (PickerKind::Project, q)
    } else {
        let q = before[start..].strip_prefix('@')?;
        (PickerKind::Mention, q)
    };
    let is_apart = before[..start]
        .chars()
        .next_back()
        .is_none_or(|c| c.is_whitespace() || OPENERS.contains(&c));
    let in_token = edit.pills().any(|(range, _)| range.contains(&start));
    let is_open = !query.ends_with('.') && edit.anchor == edit.focus;
    let matches = is_apart && !in_token && is_open;
    matches.then(|| (start, kind, query.to_lowercase()))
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

fn rank_mention(candidate: &MentionCandidate, query: &str) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }
    let name = candidate.name.to_lowercase();
    let key = candidate.key.to_lowercase();
    if name == query || key == query {
        Some(0)
    } else if name.starts_with(query) || key.starts_with(query) {
        Some(1)
    } else if name.split_whitespace().any(|word| word.starts_with(query)) {
        Some(2)
    } else if name.contains(query) || key.contains(query) {
        Some(3)
    } else {
        None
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

fn mention_suggestions(s: &AppState, query: &str) -> Vec<MentionCandidate> {
    let state = s.client.state();
    let mut all = Vec::new();
    let mut seen_names: Vec<String> = Vec::new();

    for profile in &state.settings.agents {
        let name = profile.name.trim();
        if name.is_empty() {
            continue;
        }
        let lower = name.to_lowercase();
        if seen_names.contains(&lower) {
            continue;
        }
        seen_names.push(lower);
        all.push(MentionCandidate {
            key: profile.id.clone(),
            name: name.to_owned(),
            detail: provider_picker::provider_display_name(state, &profile.provider),
            face: MentionFace::Profile(profile.avatar.clone()),
        });
    }

    for agent in &state.agents.agents {
        let name = agent.name.trim();
        if name.is_empty() {
            continue;
        }
        let lower = name.to_lowercase();
        if seen_names.contains(&lower) {
            continue;
        }
        seen_names.push(lower);
        let face = if let Some(profile) = agent
            .profile_id
            .as_deref()
            .and_then(|pid| state.settings.agents.iter().find(|p| p.id == pid))
            .or_else(|| {
                state
                    .settings
                    .agents
                    .iter()
                    .find(|p| p.name.eq_ignore_ascii_case(name))
            }) {
            MentionFace::Profile(profile.avatar.clone())
        } else if avatar::FoldShape::ALL
            .iter()
            .any(|shape| shape.id() == agent.avatar.shape)
        {
            MentionFace::Profile(Avatar {
                expression: "neutral".into(),
                shape: agent.avatar.shape.clone(),
                color: agent.avatar.color.clone(),
            })
        } else {
            MentionFace::Deployed(agent.avatar.clone())
        };
        all.push(MentionCandidate {
            key: agent.id.clone(),
            name: name.to_owned(),
            detail: format!("#{}", agent.folder),
            face,
        });
    }

    let mut ranked: Vec<(u8, usize, MentionCandidate)> = all
        .into_iter()
        .enumerate()
        .filter_map(|(pos, item)| Some((rank_mention(&item, query)?, pos, item)))
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    ranked.into_iter().map(|(_, _, item)| item).collect()
}

pub fn items(s: &AppState) -> Vec<String> {
    let Some(picker) = &s.shell.picker else {
        return Vec::new();
    };
    if picker.kind != PickerKind::Project {
        return Vec::new();
    }
    let search = s.shell.picker_search.text.trim().to_lowercase();
    let mut found = suggestions(s, &picker.query);
    found.retain(|f| f.to_lowercase().contains(&search));
    found
}

fn mention_items(s: &AppState) -> Vec<MentionCandidate> {
    let Some(picker) = &s.shell.picker else {
        return Vec::new();
    };
    if picker.kind != PickerKind::Mention {
        return Vec::new();
    }
    let search = s.shell.picker_search.text.trim().to_lowercase();
    let mut found = mention_suggestions(s, &picker.query);
    if !search.is_empty() {
        found.retain(|item| {
            item.name.to_lowercase().contains(&search)
                || item.key.to_lowercase().contains(&search)
                || item.detail.to_lowercase().contains(&search)
        });
    }
    found
}

fn has_folders(s: &AppState) -> bool {
    !suggestions(s, "").is_empty()
}

fn has_mentions(s: &AppState) -> bool {
    !mention_suggestions(s, "").is_empty()
}

pub fn add_project(s: &mut AppState) {
    let edit = &mut s.shell.composer;
    if let Some((start, PickerKind::Project, _)) = query_at(edit).filter(|(_, _, q)| q.is_empty()) {
        edit.set_selection(start, edit.focus);
        edit.insert("");
    }
    s.shell.picker = None;
    settings::open(s, SettingsSection::Projects);
}

pub fn refresh(s: &mut AppState) {
    let found = query_at(&s.shell.composer);
    let start = found.as_ref().map(|(start, _, _)| *start);
    if s.shell.dismissed_query != start {
        s.shell.dismissed_query = None;
    }
    let is_dismissed = s.shell.dismissed_query.is_some();
    let has_answer = |kind: PickerKind, query: &String| match kind {
        PickerKind::Project => (s.ready && query.is_empty()) || !suggestions(s, query).is_empty(),
        PickerKind::Mention => {
            (s.ready && query.is_empty()) || !mention_suggestions(s, query).is_empty()
        }
    };
    let next = found
        .map(|(_, kind, query)| (kind, query))
        .filter(|(kind, query)| !is_dismissed && has_answer(*kind, query));
    s.shell.picker = match (next, s.shell.picker.take()) {
        (None, _) => None,
        (Some((kind, query)), Some(picker)) if picker.kind == kind && picker.query == query => {
            Some(picker)
        }
        (Some((kind, query)), _) => {
            s.shell.picker_search = TextEdit::default();
            Some(Picker {
                kind,
                query,
                index: 0,
            })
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
    s.shell.dismissed_query = query_at(&s.shell.composer).map(|(start, _, _)| start);
    s.shell.picker = None;
}

fn choose_project(s: &mut AppState, folder: &str, tx: &mut Tx) {
    s.shell.picker = None;
    tx.focus(COMPOSER, false);
    let edit = &mut s.shell.composer;
    let Some((start, PickerKind::Project, _)) = query_at(edit) else {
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

fn choose_mention(s: &mut AppState, name: &str, tx: &mut Tx) {
    s.shell.picker = None;
    tx.focus(COMPOSER, false);
    let edit = &mut s.shell.composer;
    let Some((start, PickerKind::Mention, _)) = query_at(edit) else {
        return;
    };
    let caret = edit.focus;
    let token = format!("@{name}");
    edit.undo_group(|edit| {
        edit.replace_with_pill(start..caret, &token, &token);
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

fn mention_row_key(key: &str) -> String {
    format!("pick-mention-{key}")
}

pub fn lit_row(s: &AppState) -> String {
    let Some(picker) = &s.shell.picker else {
        return String::new();
    };
    match picker.kind {
        PickerKind::Project => {
            if !has_folders(s) {
                return ADD_ROW.into();
            }
            items(s)
                .into_iter()
                .nth(picker.index)
                .map(|folder| row_key(&folder))
                .unwrap_or_default()
        }
        PickerKind::Mention => mention_items(s)
            .into_iter()
            .nth(picker.index)
            .map(|item| mention_row_key(&item.key))
            .unwrap_or_default(),
    }
}

fn light_key(picker: &mut Picker, key: Option<String>, index: usize, tx: &mut Tx) {
    picker.index = index;
    if let Some(key) = key {
        tx.scroll_into_view(key);
    }
}

fn light_first(picker: &mut Picker, tx: &mut Tx) {
    picker.index = 0;
    tx.scroll_to_y(LIST, 0.0);
}

pub fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(kind) = s.shell.picker.as_ref().map(|p| p.kind) else {
        return false;
    };
    match kind {
        PickerKind::Project => {
            let found = items(s);
            let Some(picker) = &mut s.shell.picker else {
                return false;
            };
            let count = found.len().max(1);
            let index = picker.index.min(count - 1);
            picker.index = index;
            match ev.key {
                Key::Down => {
                    let next = (index + 1) % count;
                    light_key(picker, found.get(next).map(|f| row_key(f)), next, tx);
                }
                Key::Up => {
                    let next = (index + count - 1) % count;
                    light_key(picker, found.get(next).map(|f| row_key(f)), next, tx);
                }
                Key::Escape if !s.shell.picker_search.text.is_empty() => {
                    s.shell.picker_search.replace_text_recorded("");
                    light_first(picker, tx);
                }
                Key::Escape => {
                    dismiss(s);
                    tx.focus(COMPOSER, false);
                }
                Key::Enter | Key::Tab if !ev.mods.shift => match found.get(index) {
                    Some(folder) => choose_project(s, folder, tx),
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
        PickerKind::Mention => {
            let found = mention_items(s);
            let Some(picker) = &mut s.shell.picker else {
                return false;
            };
            let count = found.len().max(1);
            let index = picker.index.min(count - 1);
            picker.index = index;
            match ev.key {
                Key::Down => {
                    let next = (index + 1) % count;
                    light_key(
                        picker,
                        found.get(next).map(|item| mention_row_key(&item.key)),
                        next,
                        tx,
                    );
                }
                Key::Up => {
                    let next = (index + count - 1) % count;
                    light_key(
                        picker,
                        found.get(next).map(|item| mention_row_key(&item.key)),
                        next,
                        tx,
                    );
                }
                Key::Escape if !s.shell.picker_search.text.is_empty() => {
                    s.shell.picker_search.replace_text_recorded("");
                    light_first(picker, tx);
                }
                Key::Escape => {
                    dismiss(s);
                    tx.focus(COMPOSER, false);
                }
                Key::Enter | Key::Tab if !ev.mods.shift => {
                    if let Some(item) = found.get(index) {
                        choose_mention(s, &item.name, tx);
                    }
                }
                _ => {
                    light_first(picker, tx);
                    return false;
                }
            }
            true
        }
    }
}

fn search(s: &AppState, t: &Tokens, kind: PickerKind) -> El {
    let b = t.board;
    let hint = match kind {
        PickerKind::Project => texts::SEARCH_PROJECT.get(t.lang),
        PickerKind::Mention => texts::SEARCH_AGENT.get(t.lang),
    };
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

fn list(label: &str) -> El {
    col()
        .key(LIST)
        .role("listbox")
        .label(label.to_owned())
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
    list(texts::FOLDERS.get(t.lang)).child(add)
}

fn folders(s: &AppState, t: &Tokens, picker: &Picker) -> El {
    let b = t.board;
    let found = items(s);
    let mut list = list(texts::FOLDERS.get(t.lang));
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
                .on_press(move |s: &mut AppState, tx: &mut Tx| choose_project(s, &chosen, tx)),
        );
    }
    list
}

fn mention_avatar(face: &MentionFace) -> El {
    match face {
        MentionFace::Profile(av) => avatar::chief(av, 18.0),
        MentionFace::Deployed(av) => avatar::agent(av, 18.0),
    }
}

fn mentions_list(s: &AppState, t: &Tokens, picker: &Picker) -> El {
    let b = t.board;
    let found = mention_items(s);
    let mut list = list(texts::AGENTS.get(t.lang));
    if found.is_empty() {
        list = list.child(
            text(texts::NO_MATCHES.get(t.lang))
                .font(ui::body_2_regular())
                .color(b.text_tertiary)
                .px(8.0)
                .py(6.0),
        );
    }
    for (index, item) in found.into_iter().enumerate() {
        let chosen = item.name.clone();
        let mut entry = ui::menu_item(
            t,
            mention_row_key(&item.key),
            item.name.clone(),
            index == picker.index,
        )
        .child(mention_avatar(&item.face))
        .child(
            text(item.name)
                .font(ui::body_medium())
                .color(b.text_primary)
                .shrink()
                .truncate()
                .a11y_hidden(),
        );
        if !item.detail.is_empty() {
            entry = entry.child(el().grow(1.0)).child(
                text(item.detail)
                    .font(ui::caption_1_regular())
                    .color(b.text_tertiary)
                    .a11y_hidden(),
            );
        }
        list = list.child(
            entry
                .focusable(false)
                .on_pointer_move_local(move |s: &mut AppState, _: PointerEvent, tx: &mut Tx| {
                    match &mut s.shell.picker {
                        Some(picker) if picker.index != index => picker.index = index,
                        _ => tx.live_only(),
                    }
                })
                .on_press(move |s: &mut AppState, tx: &mut Tx| choose_mention(s, &chosen, tx)),
        );
    }
    list
}

pub fn view(s: &AppState, t: &Tokens, picker: &Picker) -> El {
    let title = match picker.kind {
        PickerKind::Project => texts::ASSIGN_PROJECT.get(t.lang),
        PickerKind::Mention => texts::MENTION_AGENT.get(t.lang),
    };
    let surface = ui::menu(t, PICKER, title)
        .role("dialog")
        .w(312.0)
        .on_focus_within_change(follow_focus);
    let surface = match picker.kind {
        PickerKind::Project => {
            if has_folders(s) {
                surface
                    .child(search(s, t, PickerKind::Project))
                    .child(folders(s, t, picker))
            } else {
                let empty = ui::menu_label(t, texts::NO_PROJECTS.get(t.lang));
                surface.child(empty).child(first_project(t))
            }
        }
        PickerKind::Mention => {
            if has_mentions(s) {
                surface
                    .child(search(s, t, PickerKind::Mention))
                    .child(mentions_list(s, t, picker))
            } else {
                let empty = ui::menu_label(t, texts::NO_AGENTS_TO_MENTION.get(t.lang));
                surface.child(empty)
            }
        }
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
    fn the_query_is_the_hash_or_at_word_at_the_caret() {
        for (text, expected) in [
            ("#", Some((0, PickerKind::Project, ""))),
            ("revisa #Kin", Some((7, PickerKind::Project, "kin"))),
            ("revisa (#kin", Some((8, PickerKind::Project, "kin"))),
            ("#my_app", Some((0, PickerKind::Project, "my_app"))),
            ("#site.v2", Some((0, PickerKind::Project, "site.v2"))),
            ("#kinal-web ", None),
            ("revisa #kinal-web.", None),
            ("#kinal-web arregla", None),
            ("tarea#12", None),
            ("sin proyecto", None),
            ("@", Some((0, PickerKind::Mention, ""))),
            ("@kinal", Some((0, PickerKind::Mention, "kinal"))),
            ("pide a @Rev", Some((7, PickerKind::Mention, "rev"))),
            ("(@builder", Some((1, PickerKind::Mention, "builder"))),
            ("@milo ", None),
            ("user@example.com", None),
        ] {
            let mut edit = TextEdit::new(text);
            edit.set_caret(text.len());
            let found = query_at(&edit);
            let found = found
                .as_ref()
                .map(|(start, kind, query)| (*start, *kind, query.as_str()));
            assert_eq!(found, expected, "{text:?}");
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
