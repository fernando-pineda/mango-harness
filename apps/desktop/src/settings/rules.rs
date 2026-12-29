use mh_protocol::settings::{Command, Rules};
use rune::{El, Tx, col, row};

use super::drafts::{self, Field};
use super::parts::{area, code, field, group, head, help, page, primary, toggle};
use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{field_label, segment, segmented_control};

const THRESHOLDS: [u8; 5] = [70, 75, 80, 85, 90];

pub fn view(s: &AppState, t: &Tokens) -> El {
    let settings = &s.client.state().settings;
    let rules = &settings.rules;
    let save = primary(t, "rules-save", texts::SAVE.get(t.lang)).on_press(
        |s: &mut AppState, tx: &mut Tx| {
            drafts::save(s, drafts::RULES, texts::SAVED, tx);
        },
    );
    let head = head(
        t,
        texts::RULES.get(t.lang),
        texts::RULES_ABOUT.get(t.lang),
        Some(save),
    );
    let context = col()
        .pl(12.0)
        .border_sides([0.0, 0.0, 0.0, 2.0], t.board.separator_border)
        .border_layout()
        .child(help(texts::CONTEXT_ABOUT.get(t.lang), t));
    let side = col()
        .w(350.0)
        .gap(24.0)
        .child(override_local(t, rules))
        .child(compaction(t, rules))
        .child(context);
    let body = row()
        .items_start()
        .gap(32.0)
        .child(work_rules(s, t))
        .child(side);
    page("settings-rules", head, body)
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
        .gap(8.0)
        .child(
            row()
                .items_baseline()
                .justify_between()
                .gap(12.0)
                .child(field_label(t, texts::WORK_RULES.get(t.lang)))
                .child(help(texts::PLAIN_TEXT.get(t.lang), t)),
        )
        .child(area(
            s,
            t,
            Field::RulesText,
            "rules-text",
            texts::WORK_RULES.get(t.lang),
            code(),
            344.0,
        ))
        .child(help(texts::WORK_RULES_ABOUT.get(t.lang), t))
}

fn override_local(t: &Tokens, rules: &Rules) -> El {
    let control = toggle(
        t,
        "rules-override-local-toggle",
        texts::OVERRIDE_LOCAL_SETUP.get(t.lang),
        rules.override_local_setup,
        |s| {
            update(s, |rules| {
                rules.override_local_setup = !rules.override_local_setup
            })
        },
    );
    group(
        field_label(t, texts::OVERRIDE_LOCAL_SETUP.get(t.lang)),
        control,
    )
    .child(help(texts::OVERRIDE_LOCAL_SETUP_ABOUT.get(t.lang), t))
}

fn compaction(t: &Tokens, rules: &Rules) -> El {
    let control = toggle(
        t,
        "compact-toggle",
        texts::COMPACTION.get(t.lang),
        rules.auto_compact,
        |s| update(s, |rules| rules.auto_compact = !rules.auto_compact),
    );
    let current = THRESHOLDS
        .iter()
        .position(|pct| *pct == rules.compact_threshold_pct);
    let thresholds = THRESHOLDS.map(|pct| {
        let selected = rules.compact_threshold_pct == pct;
        segment(
            t,
            format!("compact-{pct}"),
            format!("{pct}%"),
            None,
            selected,
        )
        .on_press(move |s: &mut AppState| {
            update(s, |rules| rules.compact_threshold_pct = pct);
        })
    });
    let thresholds = segmented_control(
        t,
        "compact-threshold",
        texts::COMPACTION_THRESHOLD.get(t.lang),
        current,
        thresholds.into(),
    );
    group(field_label(t, texts::COMPACTION.get(t.lang)), control)
        .child(help(texts::COMPACTION_ABOUT.get(t.lang), t))
        .child(field(t, texts::CONTEXT_THRESHOLD.get(t.lang), thresholds).items_start())
}
