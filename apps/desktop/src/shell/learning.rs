use mh_i18n::{Units, ago};
use mh_protocol::UnixMs;
use mh_protocol::learning::{Category, Entry, EntryStatus, Store};
use rune::{Cursor, El, Tx, col, row, text};

use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{self, CloseSize, mono, sans};

const INDICATOR: &str = "learning-indicator";
const VISIBLE_ENTRIES: usize = 3;

pub fn visible(s: &AppState) -> bool {
    s.shell.learning_open || !s.client.state().learning.active_tasks.is_empty()
}

fn toggle(s: &mut AppState, tx: &mut Tx) {
    s.shell.learning_open = !s.shell.learning_open;
    if s.shell.learning_open {
        tx.focus_when_shown("learning-memorias", false);
    }
}

pub fn indicator(s: &AppState, t: &Tokens) -> El {
    let state = s.client.state();
    let open = s.shell.learning_open;
    let tasks = state.learning.active_tasks.len();
    let model = state.learning.model.clone();
    row()
        .key(INDICATOR)
        .role("button")
        .label(texts::open_learning(t.lang, tasks, &model))
        .help(texts::LEARNING_ABOUT.get(t.lang))
        .expanded(open)
        .self_start()
        .h(24.0)
        .mb(8.0)
        .pl(2.0)
        .pr(6.0)
        .gap(6.0)
        .center_y()
        .radius(7.0)
        .fill(if open {
            t.hover
        } else {
            rune::Color::TRANSPARENT
        })
        .hover_fill(t.hover)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 2.0, t.blue)
        .child(crate::avatar::chief(&state.settings.chief.avatar, 17.0))
        .child(ui::dot(t.blue, 5.0).outline(2.0, 0.0, t.blue.alpha(0.18)))
        .child(
            text(texts::learning(t.lang, tasks))
                .font(sans(11.0, 600.0, 14.0, -0.002))
                .color(if open { t.text } else { t.text_2 })
                .group_color(t.text)
                .a11y_hidden(),
        )
        .child(
            text("·")
                .font(sans(11.0, 400.0, 14.0, 0.0))
                .color(t.muted.alpha(0.6))
                .a11y_hidden(),
        )
        .child(
            text(model)
                .font(mono(9.8, 400.0, 14.0, -0.02))
                .color(t.muted)
                .a11y_hidden(),
        )
        .on_press(toggle)
}

pub fn popover(s: &AppState, t: &Tokens, now: UnixMs) -> El {
    let tab = |store: Store, key: &str, label: &str| {
        ui::tab(t, key, label, s.shell.learning_tab == store, 20.0, 11.0)
            .on_press(move |s: &mut AppState| s.shell.learning_tab = store)
    };
    let head = row()
        .center_y()
        .gap(8.0)
        .min_h(22.0)
        .px(2.0)
        .child(
            text(texts::LEARNING.get(t.lang))
                .font(sans(12.0, 600.0, 17.4, -0.004))
                .color(t.text),
        )
        .child(
            row()
                .role("tablist")
                .label(texts::MEMORIES_AND_WIKI.get(t.lang))
                .ml(2.0)
                .gap(1.0)
                .grow(1.0)
                .child(tab(
                    Store::Memorias,
                    "learning-memorias",
                    texts::MEMORIES.get(t.lang),
                ))
                .child(tab(Store::Wiki, "learning-wiki", texts::WIKI.get(t.lang))),
        )
        .child(
            ui::close_button(
                t,
                "learning-close",
                texts::CLOSE_LEARNING.get(t.lang),
                CloseSize::Xs,
            )
            .help(texts::CLOSE.get(t.lang))
            .on_press(close),
        );
    let mut entries: Vec<&Entry> = s
        .client
        .state()
        .learning
        .entries
        .iter()
        .filter(|e| e.store == s.shell.learning_tab)
        .collect();
    entries.sort_by_key(|e| std::cmp::Reverse(e.at));
    let mut list = col();
    if entries.is_empty() {
        list = list.child(
            text(texts::NOTHING_LEARNED.get(t.lang))
                .font(sans(11.0, 400.0, 16.0, 0.0))
                .color(t.muted)
                .px(4.0)
                .py(12.0),
        );
    }
    for (index, entry) in entries.into_iter().take(VISIBLE_ENTRIES).enumerate() {
        if index > 0 {
            list = list.child(ui::hairline(t));
        }
        list = list.child(item(s, t, entry, now));
    }
    let surface = ui::floating(t, "learning-popover", texts::LEARNING.get(t.lang), 12.0)
        .shadow(12.0, 32.0, t.shadow_soft)
        .shadow(2.0, 6.0, t.shadow_contact)
        .w(404.0)
        .max_w_full()
        .pt(4.0)
        .px(9.0)
        .pb(5.0)
        .child(head)
        .child(list);
    ui::dismissable(surface, INDICATOR, close)
        .pin(Some(0.0), None, None, None)
        .bottom_frac(1.0)
        .mb(6.0)
}

fn close(s: &mut AppState, _: &mut Tx) {
    s.shell.learning_open = false;
}

fn item(s: &AppState, t: &Tokens, entry: &Entry, now: UnixMs) -> El {
    let agents = &s.client.state().agents.agents;
    let when = match entry.status {
        EntryStatus::Saved => ago(t.lang, Units::Short, entry.at, now),
        EntryStatus::Reviewing => texts::REVIEWING.get(t.lang).into(),
    };
    let source = match entry
        .agent
        .as_ref()
        .and_then(|id| agents.iter().find(|a| a.id == *id))
    {
        Some(agent) => format!("{} · {when}", agent.name),
        None => when,
    };
    let kind = match entry.category {
        Category::Lesson => t.amber,
        Category::Decision | Category::AvoidedMistake => t.green,
    };
    col()
        .key(format!("learning-{}", entry.id))
        .gap(1.0)
        .padding(2.0)
        .child(
            row()
                .h(12.0)
                .center_y()
                .gap(6.0)
                .child(
                    text(entry.folder.clone())
                        .font(mono(9.0, 400.0, 11.0, -0.02))
                        .color(t.text_2),
                )
                .child(
                    text("·")
                        .font(sans(11.0, 400.0, 11.0, 0.0))
                        .color(t.muted.alpha(0.65))
                        .a11y_hidden(),
                )
                .child(
                    text(texts::category(entry.category).get(t.lang))
                        .font(sans(9.0, 600.0, 11.0, 0.0))
                        .color(kind)
                        .grow(1.0),
                )
                .child(
                    text(source)
                        .font(sans(9.0, 400.0, 11.0, 0.0))
                        .color(t.muted),
                ),
        )
        .child(
            text(entry.text.clone())
                .font(sans(11.0, 400.0, 14.0, 0.0))
                .color(t.text)
                .truncate(),
        )
}
