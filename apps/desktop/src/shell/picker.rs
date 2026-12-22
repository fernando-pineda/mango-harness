use rune::{El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, icon, text};

use super::composer::{COMPOSER, COMPOSER_BOX};
use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{self, FieldSize, icons, mono, sans};

const OPENERS: [char; 5] = ['(', '[', '{', '"', '\''];

#[derive(Default)]
pub struct Picker {
    query: String,
    pub search: TextEdit,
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
    let search = picker.search.text.trim().to_lowercase();
    let mut found = suggestions(s, &picker.query);
    found.retain(|f| f.to_lowercase().contains(&search));
    found
}

pub fn refresh(s: &mut AppState) {
    let found = query_at(&s.shell.composer);
    let start = found.as_ref().map(|(start, _)| *start);
    if s.shell.dismissed_query != start {
        s.shell.dismissed_query = None;
    }
    let is_dismissed = s.shell.dismissed_query.is_some();
    let query = found
        .map(|(_, query)| query)
        .filter(|query| !is_dismissed && !suggestions(s, query).is_empty());
    s.shell.picker = match (query, s.shell.picker.take()) {
        (None, _) => None,
        (Some(query), Some(picker)) if picker.query == query => Some(picker),
        (Some(query), _) => Some(Picker {
            query,
            ..Picker::default()
        }),
    };
}

pub fn follow_caret(s: &mut AppState) {
    if s.shell.picker.is_some() {
        refresh(s);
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

pub fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let found = items(s);
    let Some(picker) = &mut s.shell.picker else {
        return false;
    };
    let count = found.len().max(1);
    picker.index = picker.index.min(count - 1);
    match ev.key {
        Key::Down => picker.index = (picker.index + 1) % count,
        Key::Up => picker.index = (picker.index + count - 1) % count,
        Key::Escape => {
            dismiss(s);
            tx.focus(COMPOSER, false);
        }
        Key::Enter | Key::Tab if !ev.mods.shift => {
            if let Some(folder) = found.get(picker.index) {
                choose(s, folder, tx);
            }
        }
        _ => {
            picker.index = 0;
            return false;
        }
    }
    true
}

pub fn view(s: &AppState, t: &Tokens, picker: &Picker) -> El {
    let found = items(s);
    let mut list = col()
        .key("picker-list")
        .role("listbox")
        .label(texts::FOLDERS.get(t.lang))
        .mt(6.0)
        .gap(1.0)
        .max_h(204.0)
        .scroll(ScrollSpec::default());
    if found.is_empty() {
        list = list.child(
            text(texts::NO_MATCHES.get(t.lang))
                .font(sans(11.5, 400.0, 32.0, 0.0))
                .color(t.muted)
                .px(9.0),
        );
    }
    for (index, folder) in found.into_iter().enumerate() {
        let active = index == picker.index;
        let chosen = folder.clone();
        list = list.child(
            ui::menu_item(t, format!("pick-{folder}"), folder.clone(), active)
                .child(icon(&icons::FOLDER, 14.0).color(if active { t.text_2 } else { t.muted }))
                .child(
                    text(folder)
                        .font(mono(11.5, 400.0, 16.0, -0.015))
                        .color(if active { t.text } else { t.text_2 })
                        .group_color(t.text)
                        .truncate()
                        .a11y_hidden(),
                )
                .on_press(move |s: &mut AppState, tx: &mut Tx| choose(s, &chosen, tx)),
        );
    }
    let search = ui::search_field(
        t,
        "picker-search",
        &picker.search,
        texts::SEARCH_PROJECT.get(t.lang),
        FieldSize::Small,
        |s: &mut AppState| &mut s.shell.picker.get_or_insert_default().search,
    )
    .on_key_preview(on_key);
    let surface = ui::popover_surface(t, "picker", texts::ASSIGN_PROJECT.get(t.lang), 13.0)
        .w(312.0)
        .padding(7.0)
        .child(search)
        .child(list);
    ui::dismissable(surface, COMPOSER_BOX, |s: &mut AppState, _| dismiss(s))
        .focus_return(COMPOSER)
        .pin(Some(0.0), None, None, None)
        .bottom_frac(1.0)
        .mb(8.0)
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
