use rune::{El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, icon, text};

use super::composer::{self, COMPOSER, COMPOSER_BOX};
use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{self, icons, mono, sans};

#[derive(Default)]
pub struct Picker {
    query: String,
    pub search: TextEdit,
    pub index: usize,
}

pub fn query_of(text: &str) -> Option<String> {
    let trimmed = text.strip_suffix(char::is_whitespace).unwrap_or(text);
    let start = trimmed
        .rfind(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_' | '.'))
        .filter(|at| trimmed[*at..].starts_with('#'))?;
    let query = trimmed[start + 1..].trim_end_matches('.');
    Some(query.to_ascii_lowercase())
}

pub fn replace_query(before: &str, folder: &str) -> String {
    let kept = before.rfind('#').map_or(before, |at| &before[..at]);
    format!("{kept}#{folder} ")
}

fn before_caret(s: &AppState) -> &str {
    let edit = &s.shell.composer;
    &edit.text[..edit.focus]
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
    let query = query_of(before_caret(s)).filter(|q| !suggestions(s, q).is_empty());
    s.shell.picker = match (query, s.shell.picker.take()) {
        (None, _) => None,
        (Some(query), Some(picker)) if picker.query == query => Some(picker),
        (Some(query), _) => Some(Picker {
            query,
            ..Picker::default()
        }),
    };
}

fn choose(s: &mut AppState, folder: &str, tx: &mut Tx) {
    let head = replace_query(before_caret(s), folder);
    let tail = s.shell.composer.text[s.shell.composer.focus..]
        .trim_start()
        .to_string();
    composer::set_text(s, format!("{head}{tail}"), tx);
    s.shell.composer.set_caret(head.len());
    s.shell.picker = None;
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
            s.shell.picker = None;
            tx.focus(COMPOSER, false);
        }
        Key::Enter if !ev.mods.shift => {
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
        32.0,
        |s: &mut AppState| &mut s.shell.picker.get_or_insert_default().search,
    )
    .on_key_preview(on_key);
    let surface = ui::popover_surface(t, "picker", texts::ASSIGN_PROJECT.get(t.lang), 13.0)
        .w(312.0)
        .padding(7.0)
        .child(search)
        .child(list);
    ui::dismissable(surface, COMPOSER_BOX, |s: &mut AppState, _| {
        s.shell.picker = None;
    })
    .focus_return(COMPOSER)
    .pin(Some(0.0), None, None, None)
    .bottom_frac(1.0)
    .mb(8.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_query_is_the_trailing_hash_token() {
        for (text, query) in [
            ("#", Some("")),
            ("#kinal-web ", Some("kinal-web")),
            ("revisa #Kin", Some("kin")),
            ("#kinal-web arregla", None),
            ("sin proyecto", None),
            ("@kinal", None),
            ("#my_app", Some("my_app")),
            ("#site.v2", Some("site.v2")),
            ("#site.", Some("site")),
            ("revisa #kinal-web.", Some("kinal-web")),
        ] {
            assert_eq!(query_of(text).as_deref(), query, "{text:?}");
        }
    }

    #[test]
    fn choosing_replaces_only_the_token() {
        assert_eq!(
            replace_query("revisa #kin", "kinal-web"),
            "revisa #kinal-web "
        );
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
