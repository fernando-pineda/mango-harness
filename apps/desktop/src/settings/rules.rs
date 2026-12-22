use mh_protocol::settings::{Command, Rules};
use rune::{Color, Cursor, El, Tx, col, el, icon, row};

use super::drafts::{self, Field};
use super::parts::{
    area, card, card_title, code, field, field_name, head, help, input, line, note, primary, toggle,
};
use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{icons, sans};

const THRESHOLDS: [u8; 5] = [70, 75, 80, 85, 90];

pub fn view(s: &AppState, t: &Tokens) -> El {
    let settings = &s.client.state().settings;
    let rules = &settings.rules;
    let save = primary(t, "rules-save", texts::SAVE.get(t.lang)).on_press(
        |s: &mut AppState, tx: &mut Tx| {
            drafts::save(s, drafts::RULES, texts::SAVED, tx);
        },
    );
    col()
        .child(head(
            t,
            texts::RULES.get(t.lang),
            texts::RULES_ABOUT.get(t.lang),
            Some(save),
        ))
        .child(
            row()
                .mt(14.0)
                .items_start()
                .gap(32.0)
                .child(work_rules(s, t))
                .child(
                    col()
                        .w(350.0)
                        .gap(20.0)
                        .child(skill(s, t, rules))
                        .child(compaction(t, rules))
                        .child(context_note(t)),
                ),
        )
}

fn update(s: &mut AppState, change: impl FnOnce(&mut Rules)) {
    let mut rules = s.client.state().settings.rules.clone();
    change(&mut rules);
    drafts::send(s, Command::SetRules(rules));
}

fn work_rules(s: &AppState, t: &Tokens) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(9.0)
        .child(
            row()
                .items_baseline()
                .justify_between()
                .gap(12.0)
                .child(field_name(t, texts::WORK_RULES.get(t.lang)))
                .child(line(
                    texts::PLAIN_TEXT.get(t.lang),
                    sans(10.0, 400.0, 14.5, 0.0),
                    t.muted,
                )),
        )
        .child(area(
            s,
            t,
            Field::RulesText,
            "rules-text",
            texts::WORK_RULES.get(t.lang),
            code(),
            310.0,
        ))
        .child(help(texts::WORK_RULES_ABOUT.get(t.lang), t))
}

fn skill(s: &AppState, t: &Tokens, rules: &Rules) -> El {
    let title = row()
        .center_y()
        .gap(7.0)
        .child(icon(&icons::FILE, 13.0).color(t.muted).a11y_hidden())
        .child(card_title(t, texts::SKILL.get(t.lang)));
    let control = toggle(
        t,
        "skill-toggle",
        texts::SKILL_TOGGLE.get(t.lang),
        rules.skill_enabled,
        |s| update(s, |rules| rules.skill_enabled = !rules.skill_enabled),
    );
    let state = if rules.skill_enabled {
        texts::ON.get(t.lang)
    } else {
        texts::OFF.get(t.lang)
    };
    card(title, control)
        .child(field(
            t,
            texts::SKILL_PATH.get(t.lang),
            input(
                s,
                t,
                Field::SkillPath,
                "skill-path",
                texts::SKILL_PATH.get(t.lang),
                true,
            ),
        ))
        .child(note(texts::skill_note(t.lang, state), 16.5, t))
}

fn compaction(t: &Tokens, rules: &Rules) -> El {
    let control = toggle(
        t,
        "compact-toggle",
        texts::COMPACTION.get(t.lang),
        rules.auto_compact,
        |s| update(s, |rules| rules.auto_compact = !rules.auto_compact),
    );
    let mut chips = row()
        .role("radiogroup")
        .label(texts::COMPACTION_THRESHOLD.get(t.lang))
        .gap(5.0);
    for pct in THRESHOLDS {
        chips = chips.child(threshold(t, pct, rules.compact_threshold_pct == pct));
    }
    card(card_title(t, texts::COMPACTION.get(t.lang)), control)
        .child(note(texts::COMPACTION_ABOUT.get(t.lang), 16.5, t))
        .child(field(t, texts::CONTEXT_THRESHOLD.get(t.lang), chips))
}

fn threshold(t: &Tokens, pct: u8, active: bool) -> El {
    let (fill, border, ink) = if active {
        (t.selected, t.line_strong, t.text)
    } else {
        (Color::TRANSPARENT, t.line, t.text_2)
    };
    let name = format!("{pct}%");
    el().key(format!("compact-{pct}"))
        .role("radio")
        .label(name.clone())
        .checked(active)
        .h(28.0)
        .px(10.0)
        .center()
        .radius(7.0)
        .fill(fill)
        .border(1.0, border)
        .hover(t.hover)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 2.0, t.blue)
        .child(
            line(name, sans(11.5, 500.0, 16.7, 0.0), ink)
                .group_color(t.text)
                .a11y_hidden(),
        )
        .on_press(move |s: &mut AppState| update(s, |rules| rules.compact_threshold_pct = pct))
}

fn context_note(t: &Tokens) -> El {
    col()
        .py(2.0)
        .pl(11.0)
        .border_sides([0.0, 0.0, 0.0, 2.0], t.line_strong)
        .border_layout()
        .child(note(texts::CONTEXT_ABOUT.get(t.lang), 17.6, t))
}
