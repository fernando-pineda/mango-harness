use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use mh_protocol::agents::AgentAvatar;
use mh_protocol::providers::ProviderCommand;
use mh_protocol::settings::Avatar;
use rune::{
    Align, Color, Cursor, El, Key, KeyEvent, PointerEvent, ScrollSpec, Side, TextEdit, Tx, col, el,
    icon, row, text,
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
const COMMAND_LIST_H: f32 = 248.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickerKind {
    #[default]
    Project,
    Mention,
    Command,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PickerTarget {
    #[default]
    Chief,
    Agent(String),
    Group(String),
}

#[derive(Default)]
pub struct Picker {
    pub target: PickerTarget,
    pub kind: PickerKind,
    query: String,
    pub index: usize,
}

#[derive(Clone)]
struct CachedCommand {
    name: String,
    lower_name: String,
    description: String,
    lower_description: String,
    input_hint: Option<String>,
}

struct CommandCacheEntry {
    provider_id: String,
    version: u64,
    items: Rc<[CachedCommand]>,
}

#[derive(Default)]
pub struct CommandCache {
    entry: RefCell<Option<CommandCacheEntry>>,
    #[cfg(test)]
    builds: std::cell::Cell<u64>,
}

impl CommandCache {
    fn get(&self, provider_id: &str, commands: &[ProviderCommand]) -> Rc<[CachedCommand]> {
        let mut hasher = DefaultHasher::new();
        commands.len().hash(&mut hasher);
        for cmd in commands {
            cmd.name.hash(&mut hasher);
            cmd.description.hash(&mut hasher);
            cmd.input_hint.hash(&mut hasher);
        }
        let version = hasher.finish();
        if let Some(entry) = self.entry.borrow().as_ref()
            && entry.provider_id == provider_id
            && entry.version == version
        {
            return entry.items.clone();
        }
        let items: Rc<[CachedCommand]> = commands
            .iter()
            .map(|cmd| CachedCommand {
                name: cmd.name.clone(),
                lower_name: cmd.name.to_ascii_lowercase(),
                description: cmd.description.clone(),
                lower_description: cmd.description.to_ascii_lowercase(),
                input_hint: cmd.input_hint.clone(),
            })
            .collect::<Vec<_>>()
            .into();
        #[cfg(test)]
        self.builds.set(self.builds.get() + 1);
        *self.entry.borrow_mut() = Some(CommandCacheEntry {
            provider_id: provider_id.to_owned(),
            version,
            items: items.clone(),
        });
        items
    }

    #[cfg(test)]
    fn builds(&self) -> u64 {
        self.builds.get()
    }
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

fn edit_for<'a>(s: &'a AppState, target: &PickerTarget) -> &'a TextEdit {
    match target {
        PickerTarget::Chief => &s.shell.composer,
        PickerTarget::Agent(id) => s.panel.agent_composer(id),
        PickerTarget::Group(id) => s.shell.group_composer(id),
    }
}

fn edit_mut<'a>(s: &'a mut AppState, target: &PickerTarget) -> &'a mut TextEdit {
    match target {
        PickerTarget::Chief => &mut s.shell.composer,
        PickerTarget::Agent(id) => s.panel.agent_composer_mut(id),
        PickerTarget::Group(id) => s.shell.group_composer_mut(id),
    }
}

fn input_key_for(target: &PickerTarget) -> &'static str {
    match target {
        PickerTarget::Chief => COMPOSER,
        PickerTarget::Agent(_) => "agent-chat-composer",
        PickerTarget::Group(_) => "group-composer-input",
    }
}

fn active_provider_id(s: &AppState, target: &PickerTarget) -> String {
    let state = s.client.state();
    let raw = match target {
        PickerTarget::Chief => state.settings.chief.provider.as_str(),
        PickerTarget::Agent(id) => state
            .agents
            .agents
            .iter()
            .find(|a| a.id == *id)
            .map(|a| a.provider.as_str())
            .filter(|p| !p.trim().is_empty())
            .unwrap_or(state.settings.chief.provider.as_str()),
        PickerTarget::Group(gid) => state
            .agents
            .groups
            .iter()
            .find(|g| g.id == *gid)
            .and_then(|group| {
                if let Some(agent) = state.agents.group_chief_for(group) {
                    return Some(agent.provider.as_str());
                }
                let chief_id = group.chief.as_deref()?;
                state
                    .settings
                    .agents
                    .iter()
                    .find(|p| p.id == chief_id || p.name.eq_ignore_ascii_case(chief_id))
                    .map(|p| p.provider.as_str())
            })
            .filter(|p| !p.trim().is_empty())
            .unwrap_or(state.settings.chief.provider.as_str()),
    };
    ui::canonical_provider_id(raw).to_owned()
}

fn allows_projects(target: &PickerTarget) -> bool {
    *target == PickerTarget::Chief
}

fn allows_mentions(target: &PickerTarget) -> bool {
    matches!(target, PickerTarget::Chief | PickerTarget::Group(_))
}

fn query_at_for(edit: &TextEdit, target: &PickerTarget) -> Option<(usize, PickerKind, String)> {
    query_at_modes(edit, allows_projects(target), allows_mentions(target))
}

#[cfg_attr(not(test), allow(dead_code))]
fn query_at(
    edit: &TextEdit,
    allow_mentions_and_projects: bool,
) -> Option<(usize, PickerKind, String)> {
    query_at_modes(
        edit,
        allow_mentions_and_projects,
        allow_mentions_and_projects,
    )
}

fn query_at_modes(
    edit: &TextEdit,
    allow_projects: bool,
    allow_mentions: bool,
) -> Option<(usize, PickerKind, String)> {
    let before = &edit.text[..edit.focus];
    let is_word = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
    let is_cmd_word = |c: char| is_word(c) || c == ':';

    if edit.anchor == edit.focus {
        let cmd_start = before.rfind(|c| !is_cmd_word(c));
        if let Some(start) = cmd_start
            && before[start..].starts_with('/')
            && before[..start].chars().all(char::is_whitespace)
            && !edit.pills().any(|(range, _)| range.contains(&start))
        {
            let query = &before[start + 1..];
            return Some((start, PickerKind::Command, query.to_ascii_lowercase()));
        }
    }

    if !allow_projects && !allow_mentions {
        return None;
    }

    let start = before.rfind(|c| !is_word(c))?;
    let (kind, query) = if allow_projects && let Some(q) = before[start..].strip_prefix('#') {
        (PickerKind::Project, q)
    } else if allow_mentions && let Some(q) = before[start..].strip_prefix('@') {
        (PickerKind::Mention, q)
    } else {
        return None;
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

fn rank_command(cmd: &CachedCommand, query: &str) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }
    if cmd.lower_name == query {
        Some(0)
    } else if cmd.lower_name.starts_with(query) {
        Some(1)
    } else if cmd.lower_name.contains(query) {
        Some(2)
    } else {
        cmd.lower_description.contains(query).then_some(3)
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

fn provider_commands(s: &AppState, target: &PickerTarget) -> Rc<[CachedCommand]> {
    let provider_id = active_provider_id(s, target);
    let commands = s
        .client
        .state()
        .providers
        .providers
        .iter()
        .find(|p| ui::canonical_provider_id(&p.id) == provider_id)
        .map(|p| p.commands.as_slice())
        .unwrap_or(&[]);
    s.shell.command_cache.get(&provider_id, commands)
}

fn command_suggestions(s: &AppState, target: &PickerTarget, query: &str) -> Vec<CachedCommand> {
    let cached = provider_commands(s, target);
    let mut ranked: Vec<(u8, usize, &CachedCommand)> = cached
        .iter()
        .enumerate()
        .filter_map(|(pos, cmd)| Some((rank_command(cmd, query)?, pos, cmd)))
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    ranked.into_iter().map(|(_, _, cmd)| cmd.clone()).collect()
}

pub fn items(s: &AppState) -> Vec<String> {
    let Some(picker) = &s.shell.picker else {
        return Vec::new();
    };
    if picker.kind != PickerKind::Project || picker.target != PickerTarget::Chief {
        return Vec::new();
    }
    let search = s.shell.picker_search.text.trim().to_lowercase();
    let mut found = suggestions(s, &picker.query);
    found.retain(|f| f.to_lowercase().contains(&search));
    found
}

fn mention_suggestions_for(
    s: &AppState,
    target: &PickerTarget,
    query: &str,
) -> Vec<MentionCandidate> {
    if let PickerTarget::Group(gid) = target {
        let state = s.client.state();
        if let Some(group) = state.agents.groups.iter().find(|g| g.id == *gid)
            && group.is_bot_group
        {
            let all: Vec<MentionCandidate> = group
                .members
                .iter()
                .filter_map(|mid| {
                    let bot = state
                        .agents
                        .bots()
                        .find(|b| b.id == *mid || b.name.eq_ignore_ascii_case(mid))?;
                    let role = bot.bot.as_ref().map(|c| c.role.trim()).unwrap_or_default();
                    let detail = if role.is_empty() {
                        format!("#{}", bot.folder)
                    } else {
                        format!("{role} · #{}", bot.folder)
                    };
                    Some(MentionCandidate {
                        key: bot.id.clone(),
                        name: bot.name.clone(),
                        detail,
                        face: MentionFace::Profile(bot.bot_avatar()),
                    })
                })
                .collect();
            let mut ranked: Vec<(u8, usize, MentionCandidate)> = all
                .into_iter()
                .enumerate()
                .filter_map(|(pos, item)| Some((rank_mention(&item, query)?, pos, item)))
                .collect();
            ranked.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
            return ranked.into_iter().map(|(_, _, item)| item).collect();
        }
    }
    mention_suggestions(s, query)
}

fn mention_items(s: &AppState, target: &PickerTarget) -> Vec<MentionCandidate> {
    let Some(picker) = &s.shell.picker else {
        return Vec::new();
    };
    if picker.kind != PickerKind::Mention || picker.target != *target {
        return Vec::new();
    }
    let search = s.shell.picker_search.text.trim().to_lowercase();
    let mut found = mention_suggestions_for(s, target, &picker.query);
    if !search.is_empty() {
        found.retain(|item| {
            item.name.to_lowercase().contains(&search)
                || item.key.to_lowercase().contains(&search)
                || item.detail.to_lowercase().contains(&search)
        });
    }
    found
}

fn command_items(s: &AppState, target: &PickerTarget) -> Vec<CachedCommand> {
    let Some(picker) = &s.shell.picker else {
        return Vec::new();
    };
    if picker.kind != PickerKind::Command || picker.target != *target {
        return Vec::new();
    }
    let search = s.shell.picker_search.text.trim().to_ascii_lowercase();
    let mut found = command_suggestions(s, target, &picker.query);
    if !search.is_empty() {
        found.retain(|cmd| {
            cmd.lower_name.contains(&search) || cmd.lower_description.contains(&search)
        });
    }
    found
}

fn has_folders(s: &AppState) -> bool {
    !suggestions(s, "").is_empty()
}

fn has_mentions(s: &AppState, target: &PickerTarget) -> bool {
    !mention_suggestions_for(s, target, "").is_empty()
}

fn has_commands(s: &AppState, target: &PickerTarget) -> bool {
    !provider_commands(s, target).is_empty()
}

pub fn add_project(s: &mut AppState) {
    let edit = &mut s.shell.composer;
    if let Some((start, PickerKind::Project, _)) =
        query_at(edit, true).filter(|(_, _, q)| q.is_empty())
    {
        edit.set_selection(start, edit.focus);
        edit.insert("");
    }
    s.shell.picker = None;
    settings::open(s, SettingsSection::Projects);
}

pub fn refresh(s: &mut AppState) {
    refresh_for(s, PickerTarget::Chief);
}

pub fn refresh_for(s: &mut AppState, target: PickerTarget) {
    let found = query_at_for(edit_for(s, &target), &target);
    let start = found.as_ref().map(|(start, _, _)| *start);
    if s.shell.dismissed_query != start {
        s.shell.dismissed_query = None;
    }
    let is_dismissed = s.shell.dismissed_query.is_some();
    let has_answer = |kind: PickerKind, query: &String| match kind {
        PickerKind::Project => (s.ready && query.is_empty()) || !suggestions(s, query).is_empty(),
        PickerKind::Mention => {
            (s.ready && query.is_empty() && has_mentions(s, &target))
                || !mention_suggestions_for(s, &target, query).is_empty()
        }
        PickerKind::Command => {
            (s.ready && query.is_empty() && has_commands(s, &target))
                || !command_suggestions(s, &target, query).is_empty()
        }
    };
    let next = found
        .map(|(_, kind, query)| (kind, query))
        .filter(|(kind, query)| !is_dismissed && has_answer(*kind, query));
    s.shell.picker = match (next, s.shell.picker.take()) {
        (None, _) => None,
        (Some((kind, query)), Some(picker))
            if picker.target == target && picker.kind == kind && picker.query == query =>
        {
            Some(picker)
        }
        (Some((kind, query)), _) => {
            s.shell.picker_search = TextEdit::default();
            Some(Picker {
                target,
                kind,
                query,
                index: 0,
            })
        }
    };
}

pub fn follow_caret(s: &mut AppState) {
    follow_caret_for(s, PickerTarget::Chief);
}

pub fn follow_caret_for(s: &mut AppState, target: PickerTarget) {
    if s.shell.picker.as_ref().is_some_and(|p| p.target == target) {
        refresh_for(s, target);
    }
}

pub fn follow_focus(s: &mut AppState, _: bool, tx: &mut Tx) {
    follow_focus_for(s, PickerTarget::Chief, tx);
}

pub fn follow_focus_for(s: &mut AppState, target: PickerTarget, tx: &mut Tx) {
    let input_key = input_key_for(&target);
    let is_inside = tx.focus_within(input_key) || tx.focus_within(PICKER);
    if tx.focused().is_some()
        && !is_inside
        && s.shell.picker.as_ref().is_some_and(|p| p.target == target)
    {
        s.shell.picker = None;
    }
}

pub fn clear_for(s: &mut AppState, target: &PickerTarget) {
    if s.shell.picker.as_ref().is_some_and(|p| p.target == *target) {
        s.shell.picker = None;
        s.shell.dismissed_query = None;
    }
}

pub fn reopen(s: &mut AppState) {
    s.shell.dismissed_query = None;
    refresh(s);
}

fn dismiss(s: &mut AppState, target: &PickerTarget) {
    s.shell.dismissed_query = query_at_for(edit_for(s, target), target).map(|(start, _, _)| start);
    s.shell.picker = None;
}

fn choose_project(s: &mut AppState, folder: &str, tx: &mut Tx) {
    s.shell.picker = None;
    tx.focus(COMPOSER, false);
    let edit = &mut s.shell.composer;
    let Some((start, PickerKind::Project, _)) = query_at(edit, true) else {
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

fn choose_mention(s: &mut AppState, target: &PickerTarget, name: &str, tx: &mut Tx) {
    let input_key = input_key_for(target);
    s.shell.picker = None;
    tx.focus(input_key, false);
    let edit = edit_mut(s, target);
    let Some((start, PickerKind::Mention, _)) = query_at_for(edit, target) else {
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

fn choose_command(s: &mut AppState, target: &PickerTarget, name: &str, tx: &mut Tx) {
    let input_key = input_key_for(target);
    s.shell.picker = None;
    tx.focus(input_key, false);
    let edit = edit_mut(s, target);
    let Some((start, PickerKind::Command, _)) = query_at_for(edit, target) else {
        return;
    };
    let caret = edit.focus;
    let token = format!("/{name}");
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

fn command_row_key(name: &str) -> String {
    format!("pick-cmd-{name}")
}

pub fn lit_row(s: &AppState) -> String {
    lit_row_for(s, &PickerTarget::Chief)
}

pub fn lit_row_for(s: &AppState, target: &PickerTarget) -> String {
    let Some(picker) = &s.shell.picker else {
        return String::new();
    };
    if picker.target != *target {
        return String::new();
    }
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
        PickerKind::Mention => mention_items(s, target)
            .into_iter()
            .nth(picker.index)
            .map(|item| mention_row_key(&item.key))
            .unwrap_or_default(),
        PickerKind::Command => command_items(s, target)
            .into_iter()
            .nth(picker.index)
            .map(|item| command_row_key(&item.name))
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
    on_key_for(s, &PickerTarget::Chief, ev, tx)
}

pub fn on_key_for(s: &mut AppState, target: &PickerTarget, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(kind) = s
        .shell
        .picker
        .as_ref()
        .filter(|p| p.target == *target)
        .map(|p| p.kind)
    else {
        return false;
    };
    let input_key = input_key_for(target);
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
                    dismiss(s, target);
                    tx.focus(input_key, false);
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
            let found = mention_items(s, target);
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
                    dismiss(s, target);
                    tx.focus(input_key, false);
                }
                Key::Enter | Key::Tab if !ev.mods.shift => {
                    if let Some(item) = found.get(index) {
                        choose_mention(s, target, &item.name, tx);
                    }
                }
                _ => {
                    light_first(picker, tx);
                    return false;
                }
            }
            true
        }
        PickerKind::Command => {
            let found = command_items(s, target);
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
                        found.get(next).map(|item| command_row_key(&item.name)),
                        next,
                        tx,
                    );
                }
                Key::Up => {
                    let next = (index + count - 1) % count;
                    light_key(
                        picker,
                        found.get(next).map(|item| command_row_key(&item.name)),
                        next,
                        tx,
                    );
                }
                Key::Escape if !s.shell.picker_search.text.is_empty() => {
                    s.shell.picker_search.replace_text_recorded("");
                    light_first(picker, tx);
                }
                Key::Escape => {
                    dismiss(s, target);
                    tx.focus(input_key, false);
                }
                Key::Enter | Key::Tab if !ev.mods.shift => {
                    if let Some(item) = found.get(index) {
                        choose_command(s, target, &item.name, tx);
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

fn search(s: &AppState, t: &Tokens, kind: PickerKind, target: PickerTarget) -> El {
    let b = t.board;
    let hint = match kind {
        PickerKind::Project => texts::SEARCH_PROJECT.get(t.lang),
        PickerKind::Mention => texts::SEARCH_AGENT.get(t.lang),
        PickerKind::Command => texts::SEARCH_COMMANDS.get(t.lang),
    };
    let input = ui::input(t, &s.shell.picker_search, ui::body_medium(), hint, "")
        .key(SEARCH)
        .placeholder(hint, b.text_tertiary)
        .caret_color(b.accent_500)
        .single_line()
        .h(20.0)
        .grow(1.0)
        .min_w(0.0)
        .active_descendant(lit_row_for(s, &target))
        .on_edit(|s: &mut AppState| &mut s.shell.picker_search)
        .on_key_preview(move |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            on_key_for(s, &target, ev, tx)
        });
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

fn list(label: &str, max_h: f32) -> El {
    col()
        .key(LIST)
        .role("listbox")
        .label(label.to_owned())
        .gap(2.0)
        .max_h(max_h)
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
    list(texts::FOLDERS.get(t.lang), LIST_H).child(add)
}

fn folders(s: &AppState, t: &Tokens, picker: &Picker) -> El {
    let b = t.board;
    let found = items(s);
    let mut list = list(texts::FOLDERS.get(t.lang), LIST_H);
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
    let target = picker.target.clone();
    let found = mention_items(s, &target);
    let mut list = list(texts::AGENTS.get(t.lang), LIST_H);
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
        let target_press = target.clone();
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
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    choose_mention(s, &target_press, &chosen, tx)
                }),
        );
    }
    list
}

fn command_row(t: &Tokens, item: &CachedCommand, active: bool) -> El {
    let b = t.board;
    let key = command_row_key(&item.name);
    let pointed = key.clone();
    let lit = b.dropdown_item_hover_background;
    let face = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(10.0)
        .fill(if active { lit } else { Color::TRANSPARENT })
        .group_fill(lit)
        .group_focus_within(key.clone())
        .group_press()
        .press_fill(lit)
        .a11y_hidden();
    let mut head = row().w_full().min_w(0.0).center_y().gap(6.0).child(
        text(format!("/{}", item.name))
            .font(ui::body_medium())
            .color(b.button_ghost_foreground)
            .shrink()
            .truncate()
            .a11y_hidden(),
    );
    if let Some(hint) = &item.input_hint {
        head = head.child(
            text(hint.clone())
                .font(ui::caption_1_regular())
                .color(b.text_tertiary)
                .shrink()
                .truncate()
                .a11y_hidden(),
        );
    }
    let mut content = col().w_full().min_w(0.0).gap(1.0).child(head);
    if !item.description.is_empty() {
        content = content.child(
            text(item.description.clone())
                .font(ui::caption_1_regular())
                .color(b.text_secondary)
                .shrink()
                .truncate()
                .a11y_hidden(),
        );
    }
    el().press_group()
        .key(key)
        .role("option")
        .label(format!("/{}", item.name))
        .checked(active)
        .w_full()
        .px(8.0)
        .py(6.0)
        .radius(10.0)
        .cursor(Cursor::Pointer)
        .focusable(false)
        .focus_selected(active)
        .on_pointer_move_any(move |_, tx| {
            if tx.focus_visible() && tx.focused() == Some(pointed.as_str()) {
                tx.live_only();
            } else {
                tx.focus(pointed.clone(), true);
            }
        })
        .press_on_return()
        .child(face)
        .child(content)
}

fn commands_list(s: &AppState, t: &Tokens, picker: &Picker) -> El {
    let b = t.board;
    let target = picker.target.clone();
    let found = command_items(s, &target);
    let mut list = list(texts::COMMANDS.get(t.lang), COMMAND_LIST_H);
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
        let target_press = target.clone();
        list = list.child(
            command_row(t, &item, index == picker.index)
                .on_pointer_move_local(move |s: &mut AppState, _: PointerEvent, tx: &mut Tx| {
                    match &mut s.shell.picker {
                        Some(picker) if picker.index != index => picker.index = index,
                        _ => tx.live_only(),
                    }
                })
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    choose_command(s, &target_press, &chosen, tx)
                }),
        );
    }
    list
}

pub fn view(s: &AppState, t: &Tokens, picker: &Picker) -> El {
    view_for(s, t, picker, COMPOSER_BOX)
}

pub fn view_for(s: &AppState, t: &Tokens, picker: &Picker, anchor_box: &'static str) -> El {
    let title = match picker.kind {
        PickerKind::Project => texts::ASSIGN_PROJECT.get(t.lang),
        PickerKind::Mention => texts::MENTION_AGENT.get(t.lang),
        PickerKind::Command => texts::PROVIDER_COMMANDS.get(t.lang),
    };
    let target = picker.target.clone();
    let focus_target = target.clone();
    let dismiss_target = target.clone();
    let width = if picker.kind == PickerKind::Command {
        360.0
    } else {
        312.0
    };
    let surface = ui::menu(t, PICKER, title)
        .role("dialog")
        .w(width)
        .on_focus_within_change(move |s: &mut AppState, inside, tx| {
            follow_focus_for(s, focus_target.clone(), tx);
            let _ = inside;
        });
    let surface = match picker.kind {
        PickerKind::Project => {
            if has_folders(s) {
                surface
                    .child(search(s, t, PickerKind::Project, target))
                    .child(folders(s, t, picker))
            } else {
                let empty = ui::menu_label(t, texts::NO_PROJECTS.get(t.lang));
                surface.child(empty).child(first_project(t))
            }
        }
        PickerKind::Mention => {
            if has_mentions(s, &target) {
                surface
                    .child(search(s, t, PickerKind::Mention, target))
                    .child(mentions_list(s, t, picker))
            } else {
                let empty = ui::menu_label(t, texts::NO_AGENTS_TO_MENTION.get(t.lang));
                surface.child(empty)
            }
        }
        PickerKind::Command => {
            if has_commands(s, &target) {
                surface
                    .child(search(s, t, PickerKind::Command, target))
                    .child(commands_list(s, t, picker))
            } else {
                let empty = ui::menu_label(t, texts::NO_COMMANDS.get(t.lang));
                surface.child(empty)
            }
        }
    };
    let surface = ui::attach(
        surface,
        anchor_box,
        Side::Top,
        Align::Start,
        ui::POPOVER_GAP,
    );
    ui::dismissable(
        surface.preserve_focus_on_press(true),
        anchor_box,
        move |s: &mut AppState, _| dismiss(s, &dismiss_target),
    )
    .focus_return(input_key_for(&picker.target))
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
            let found = query_at(&edit, true);
            let found = found
                .as_ref()
                .map(|(start, kind, query)| (*start, *kind, query.as_str()));
            assert_eq!(found, expected, "{text:?}");
        }
    }

    #[test]
    fn slash_commands_trigger_only_at_the_start_of_the_input() {
        for (text, expected) in [
            ("/", Some((0, PickerKind::Command, ""))),
            ("/comp", Some((0, PickerKind::Command, "comp"))),
            (
                "  /code-review",
                Some((2, PickerKind::Command, "code-review")),
            ),
            ("/ns:tool", Some((0, PickerKind::Command, "ns:tool"))),
            ("/compact ", None),
            ("check /home/user", None),
            ("http://example.com", None),
            ("1/2", None),
            ("revisa #kin /comp", None),
        ] {
            let mut edit = TextEdit::new(text);
            edit.set_caret(text.len());
            let found = query_at(&edit, true);
            let found = found
                .as_ref()
                .map(|(start, kind, query)| (*start, *kind, query.as_str()));
            assert_eq!(found, expected, "{text:?}");
        }

        let mut agent_edit = TextEdit::new("#kinal");
        agent_edit.set_caret(6);
        assert!(query_at(&agent_edit, false).is_none());
        let mut agent_cmd = TextEdit::new("/goal");
        agent_cmd.set_caret(5);
        assert_eq!(
            query_at(&agent_cmd, false),
            Some((0, PickerKind::Command, "goal".into()))
        );
    }

    #[test]
    fn command_cache_reuses_entries_until_provider_or_list_changes() {
        let cache = CommandCache::default();
        let list = vec![ProviderCommand {
            name: "compact".into(),
            description: "Compact context".into(),
            input_hint: None,
        }];
        let first = cache.get("anthropic", &list);
        let second = cache.get("anthropic", &list);
        assert!(Rc::ptr_eq(&first, &second));
        assert_eq!(cache.builds(), 1);

        let other = cache.get("google", &list);
        assert!(!Rc::ptr_eq(&first, &other));
        assert_eq!(cache.builds(), 2);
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
