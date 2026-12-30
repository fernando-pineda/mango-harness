use mh_i18n::{Text, Units, ago};
use mh_protocol::UnixMs;
use mh_protocol::agents::{Agent, BotMemory, BotWikiEntry, MemorySource};
use mh_protocol::learning::{Category, Entry, EntryStatus, Store};
use rune::{Align, Cursor, El, Side, Tx, col, row, text};

use super::texts;
use crate::app::AppState;
use crate::panel::bots::{BotModalSection, BotViewTab, LearningViewTab};
use crate::theme::Tokens;
use crate::ui::{self, ButtonSize, CloseSize, LinkButton, LinkKind, sans};

const INDICATOR: &str = "learning-indicator";
pub const BOT_INDICATOR: &str = "bot-learning-indicator";
pub const BOT_POPOVER: &str = "bot-learning-popover";
const VISIBLE_ENTRIES: usize = 3;

pub fn visible(s: &AppState) -> bool {
    let state = s.client.state();
    s.shell.learning_open || state.learning.active_chief_tasks(&state.agents.agents) > 0
}

fn tab_key(store: Store) -> &'static str {
    match store {
        Store::Memorias => "learning-memorias",
        Store::Wiki => "learning-wiki",
    }
}

fn toggle(s: &mut AppState, tx: &mut Tx) {
    s.shell.learning_open = !s.shell.learning_open;
    if s.shell.learning_open {
        s.shell.chief_subagents_open = false;
        s.shell.watchers_open = false;
        tx.focus_when_shown(tab_key(s.shell.learning_tab), tx.by_keys());
    }
}

pub fn indicator(s: &AppState, t: &Tokens, now: UnixMs) -> El {
    let state = s.client.state();
    let open = s.shell.learning_open;
    let tasks = state.learning.active_chief_tasks(&state.agents.agents);
    let animated = s.frozen_now.is_none() && !s.disconnected() && tasks > 0;
    let indicator = row()
        .key(INDICATOR)
        .role("button")
        .label(texts::open_learning(t.lang, tasks))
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
        .child(crate::avatar::chief_live(
            &state.settings.chief.avatar,
            17.0,
            &s.avatar_live,
            animated,
        ))
        .child(ui::dot(t.blue, 5.0).outline(2.0, 0.0, t.blue.alpha(0.18)))
        .child(
            text(texts::learning(t.lang, tasks))
                .font(sans(11.0, 600.0, 14.0, -0.002))
                .color(if open { t.text } else { t.text_2 })
                .group_color(t.text)
                .a11y_hidden(),
        )
        .on_press(toggle);
    if open {
        indicator.portal(ui::POPOVERS, popover(s, t, now))
    } else {
        indicator
    }
}

fn popover(s: &AppState, t: &Tokens, now: UnixMs) -> El {
    let b = t.board;
    let on_wiki = s.shell.learning_tab == Store::Wiki;
    let tab = |store: Store, label: Text| {
        let selected = s.shell.learning_tab == store;
        ui::underline_tab(t, tab_key(store), label.get(t.lang), selected)
            .on_press(move |s: &mut AppState| s.shell.learning_tab = store)
    };
    let tabs = ui::tab_list(
        t,
        "learning-tabs",
        texts::MEMORIES_AND_WIKI.get(t.lang),
        usize::from(on_wiki),
        vec![
            tab(Store::Memorias, texts::MEMORIES),
            tab(Store::Wiki, texts::WIKI),
        ],
    );
    let head = row()
        .center_y()
        .justify_between()
        .child(
            text(texts::LEARNING.get(t.lang))
                .font(ui::body_medium())
                .color(b.text_primary),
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
    let mut list = col().gap(8.0);
    if entries.is_empty() {
        list = list.child(
            text(texts::NOTHING_LEARNED.get(t.lang))
                .font(ui::body_2_regular())
                .color(b.text_tertiary),
        );
    }
    for (index, entry) in entries.into_iter().take(VISIBLE_ENTRIES).enumerate() {
        if index > 0 {
            list = list.child(ui::hairline(t));
        }
        list = list.child(item(s, t, entry, now));
    }
    let surface = ui::popover(t, "learning-popover", texts::LEARNING.get(t.lang))
        .w(404.0)
        .child(head)
        .child(tabs)
        .child(list);
    let surface = ui::attach(surface, INDICATOR, Side::Top, Align::Start, ui::POPOVER_GAP);
    ui::dismissable(surface, INDICATOR, close)
}

fn close(s: &mut AppState, _: &mut Tx) {
    s.shell.learning_open = false;
}

pub fn bot_visible(s: &AppState, bot_id: &str) -> bool {
    let state = s.client.state();
    s.panel.bots.learning_popover.as_deref() == Some(bot_id)
        || state.learning.is_bot_learning(bot_id, &state.agents.agents)
}

fn bot_tab_key(tab: LearningViewTab) -> &'static str {
    match tab {
        LearningViewTab::Memories => "bot-learning-memorias",
        LearningViewTab::Wiki => "bot-learning-wiki",
    }
}

fn close_bot(s: &mut AppState, _: &mut Tx) {
    s.panel.bots.learning_popover = None;
}

pub fn bot_indicator(s: &AppState, t: &Tokens, bot: &Agent, now: UnixMs) -> El {
    let state = s.client.state();
    let open = s.panel.bots.learning_popover.as_deref() == Some(bot.id.as_str());
    let active = state
        .learning
        .is_bot_learning(&bot.id, &state.agents.agents);
    let animated = s.frozen_now.is_none() && !s.disconnected() && active;
    let bot_id = bot.id.clone();
    let indicator = row()
        .key(BOT_INDICATOR)
        .role("button")
        .label(texts::open_bot_learning(t.lang, &bot.name))
        .help(texts::LEARNING_ABOUT.get(t.lang))
        .expanded(open)
        .self_start()
        .shrink()
        .min_w(0.0)
        .h(24.0)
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
        .child(crate::avatar::chief_live(
            &bot.bot_avatar(),
            17.0,
            &s.avatar_live,
            animated,
        ))
        .child(ui::dot(t.blue, 5.0).outline(2.0, 0.0, t.blue.alpha(0.18)))
        .child(
            text(texts::bot_learning(t.lang, &bot.name))
                .font(sans(11.0, 600.0, 14.0, -0.002))
                .color(if open { t.text } else { t.text_2 })
                .group_color(t.text)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            let next_open = s.panel.bots.learning_popover.as_deref() != Some(bot_id.as_str());
            if next_open {
                s.panel.bots.learning_popover = Some(bot_id.clone());
                s.panel.progress_popover = None;
                s.panel.subagents_popover = None;
                tx.focus_when_shown(bot_tab_key(s.panel.bots.learning_popover_tab), tx.by_keys());
            } else {
                s.panel.bots.learning_popover = None;
            }
        });
    if open {
        indicator.portal(ui::POPOVERS, bot_popover(s, t, bot, now))
    } else {
        indicator
    }
}

fn bot_popover(s: &AppState, t: &Tokens, bot: &Agent, now: UnixMs) -> El {
    let b = t.board;
    let active_tab = s.panel.bots.learning_popover_tab;
    let on_wiki = active_tab == LearningViewTab::Wiki;
    let tab = |target: LearningViewTab, label: Text| {
        let selected = active_tab == target;
        ui::underline_tab(t, bot_tab_key(target), label.get(t.lang), selected)
            .on_press(move |s: &mut AppState| s.panel.bots.learning_popover_tab = target)
    };
    let tabs = ui::tab_list(
        t,
        "bot-learning-tabs",
        texts::MEMORIES_AND_WIKI.get(t.lang),
        usize::from(on_wiki),
        vec![
            tab(LearningViewTab::Memories, texts::MEMORIES),
            tab(LearningViewTab::Wiki, texts::WIKI),
        ],
    );
    let open_bot_id = bot.id.clone();
    let open_all = LinkButton::new(
        "bot-learning-open-all",
        texts::OPEN_ALL_MEMORIES.get(t.lang),
    )
    .kind(LinkKind::Secondary)
    .size(ButtonSize::Xs)
    .build(t)
    .on_press(move |s: &mut AppState| {
        s.panel.bots.learning_popover = None;
        s.panel.bots.learning_tab = s.panel.bots.learning_popover_tab;
        if s.nav.bots_v2 {
            crate::panel::bots::workspace::open_bot_modal(
                s,
                &open_bot_id,
                BotModalSection::Learning,
            );
        } else {
            s.panel.bots.bot_tab = BotViewTab::Memory;
        }
    });
    let head = row()
        .center_y()
        .justify_between()
        .gap(8.0)
        .child(
            text(texts::MEMORIES_AND_WIKI.get(t.lang))
                .font(ui::body_medium())
                .color(b.text_primary),
        )
        .child(
            row().center_y().gap(4.0).child(open_all).child(
                ui::close_button(
                    t,
                    "bot-learning-close",
                    texts::CLOSE_LEARNING.get(t.lang),
                    CloseSize::Xs,
                )
                .help(texts::CLOSE.get(t.lang))
                .on_press(close_bot),
            ),
        );
    let cfg = bot.bot.as_ref();
    let mut list = col().gap(8.0);
    match active_tab {
        LearningViewTab::Memories => {
            let mut entries: Vec<&BotMemory> =
                cfg.map(|c| c.memories.iter().collect()).unwrap_or_default();
            entries.sort_by_key(|m| std::cmp::Reverse(m.updated_at));
            if entries.is_empty() {
                list = list.child(
                    text(texts::NOTHING_LEARNED.get(t.lang))
                        .font(ui::body_2_regular())
                        .color(b.text_tertiary),
                );
            }
            for (index, mem) in entries.into_iter().take(VISIBLE_ENTRIES).enumerate() {
                if index > 0 {
                    list = list.child(ui::hairline(t));
                }
                list = list.child(bot_memory_item(t, bot, mem, now));
            }
        }
        LearningViewTab::Wiki => {
            let mut pages: Vec<&BotWikiEntry> =
                cfg.map(|c| c.wiki.iter().collect()).unwrap_or_default();
            pages.sort_by_key(|p| std::cmp::Reverse(p.updated_at));
            if pages.is_empty() {
                list = list.child(
                    text(texts::NOTHING_LEARNED.get(t.lang))
                        .font(ui::body_2_regular())
                        .color(b.text_tertiary),
                );
            }
            for (index, page) in pages.into_iter().take(VISIBLE_ENTRIES).enumerate() {
                if index > 0 {
                    list = list.child(ui::hairline(t));
                }
                list = list.child(bot_wiki_item(t, bot, page, now));
            }
        }
    }
    let surface = ui::popover(t, BOT_POPOVER, texts::MEMORIES_AND_WIKI.get(t.lang))
        .w(404.0)
        .child(head)
        .child(tabs)
        .child(list);
    let surface = ui::attach(
        surface,
        BOT_INDICATOR,
        Side::Top,
        Align::Start,
        ui::POPOVER_GAP,
    );
    ui::dismissable(surface, BOT_INDICATOR, close_bot)
}

fn bot_memory_item(t: &Tokens, bot: &Agent, mem: &BotMemory, now: UnixMs) -> El {
    let b = t.board;
    let when = ago(t.lang, Units::Short, mem.updated_at, now);
    let who = if let Some(agent) = mem.from_agent.as_deref().filter(|s| !s.is_empty()) {
        agent
    } else if mem.source == MemorySource::Bot {
        bot.name.as_str()
    } else {
        crate::panel::texts::YOU.get(t.lang)
    };
    let kind = match mem.category {
        Category::Lesson => t.amber,
        Category::Decision | Category::AvoidedMistake => t.green,
    };
    col()
        .key(format!("bot-learning-mem-{}", mem.id))
        .gap(2.0)
        .child(
            row()
                .center_y()
                .gap(6.0)
                .child(
                    text(texts::category(mem.category).get(t.lang))
                        .font(ui::caption_1_medium())
                        .color(kind)
                        .grow(1.0),
                )
                .child(
                    text(format!("{who} · {when}"))
                        .font(ui::caption_1_regular())
                        .color(b.text_tertiary),
                ),
        )
        .child(
            text(mem.text.clone())
                .font(ui::body_2_regular())
                .color(b.text_primary)
                .truncate(),
        )
}

fn bot_wiki_item(t: &Tokens, bot: &Agent, page: &BotWikiEntry, now: UnixMs) -> El {
    let b = t.board;
    let when = ago(t.lang, Units::Short, page.updated_at, now);
    let who = page
        .updated_by
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or(bot.name.as_str());
    col()
        .key(format!("bot-learning-wiki-{}", page.id))
        .gap(2.0)
        .child(
            row()
                .center_y()
                .gap(6.0)
                .child(
                    text(page.title.clone())
                        .font(ui::caption_1_medium())
                        .color(b.text_primary)
                        .grow(1.0)
                        .truncate(),
                )
                .child(
                    text(format!("{who} · {when}"))
                        .font(ui::caption_1_regular())
                        .color(b.text_tertiary),
                ),
        )
        .child(
            text(page.content.clone())
                .font(ui::body_2_regular())
                .color(b.text_secondary)
                .truncate(),
        )
}

fn item(s: &AppState, t: &Tokens, entry: &Entry, now: UnixMs) -> El {
    let b = t.board;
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
        .gap(2.0)
        .child(
            row()
                .center_y()
                .gap(6.0)
                .child(
                    text(entry.folder.clone())
                        .font(ui::caption_1_medium())
                        .color(b.text_secondary),
                )
                .child(
                    text("·")
                        .font(ui::caption_1_regular())
                        .color(b.text_tertiary)
                        .a11y_hidden(),
                )
                .child(
                    text(texts::category(entry.category).get(t.lang))
                        .font(ui::caption_1_medium())
                        .color(kind)
                        .grow(1.0),
                )
                .child(
                    text(source)
                        .font(ui::caption_1_regular())
                        .color(b.text_tertiary),
                ),
        )
        .child(
            text(entry.text.clone())
                .font(ui::body_2_regular())
                .color(b.text_primary)
                .truncate(),
        )
}
