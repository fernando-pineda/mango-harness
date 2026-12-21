use mh_protocol::settings::{Command, Rules};
use rune::{Color, Cursor, El, Tx, col, el, icon, row};

use super::drafts::{self, Field};
use super::parts::{
    area, card, card_title, code, field, field_name, head, help, input, line, note, primary, toggle,
};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{icons, sans};

const THRESHOLDS: [u8; 5] = [70, 75, 80, 85, 90];

pub fn view(s: &AppState, t: &Tokens) -> El {
    let settings = &s.client.state().settings;
    let rules = &settings.rules;
    let save =
        primary(t, "rules-save", "Guardar cambios").on_press(|s: &mut AppState, tx: &mut Tx| {
            drafts::save(s, drafts::RULES, "Cambios guardados", tx);
        });
    col()
        .child(head(
            t,
            "Reglas y skill",
            "Reglas de trabajo y skill principal que acompañan al Chief.",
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
                .child(field_name(t, "Reglas de trabajo"))
                .child(line("Texto plano", sans(10.0, 400.0, 14.5, 0.0), t.muted)),
        )
        .child(area(
            s,
            t,
            Field::RulesText,
            "rules-text",
            "Reglas de trabajo",
            code(),
            310.0,
        ))
        .child(help(
            "Se aplican como contexto base del Chief en todas las conversaciones.",
            t,
        ))
}

fn skill(s: &AppState, t: &Tokens, rules: &Rules) -> El {
    let title = row()
        .center_y()
        .gap(7.0)
        .child(icon(&icons::FILE, 13.0).color(t.muted).a11y_hidden())
        .child(card_title(t, "Skill principal"));
    let control = toggle(
        t,
        "skill-toggle",
        "Skill principal activa",
        rules.skill_enabled,
        |s| update(s, |rules| rules.skill_enabled = !rules.skill_enabled),
    );
    let state = if rules.skill_enabled {
        "Activa"
    } else {
        "Inactiva"
    };
    card(title, control)
        .child(field(
            t,
            "Ruta de la skill",
            input(
                s,
                t,
                Field::SkillPath,
                "skill-path",
                "Ruta de la skill",
                true,
            ),
        ))
        .child(note(
            format!(
                "{state} · solo contexto y ruta de la skill; no modifica harnesses de proveedores."
            ),
            16.5,
            t,
        ))
}

fn compaction(t: &Tokens, rules: &Rules) -> El {
    let control = toggle(
        t,
        "compact-toggle",
        "Auto-compactación",
        rules.auto_compact,
        |s| update(s, |rules| rules.auto_compact = !rules.auto_compact),
    );
    let mut chips = row()
        .role("radiogroup")
        .label("Umbral de auto-compactación")
        .gap(5.0);
    for pct in THRESHOLDS {
        chips = chips.child(threshold(t, pct, rules.compact_threshold_pct == pct));
    }
    card(card_title(t, "Auto-compactación"), control)
        .child(note(
            "Compacta el contexto automáticamente cuando llega al umbral. Heredado de Mango ADE.",
            16.5,
            t,
        ))
        .child(field(t, "Umbral de contexto", chips))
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
        .child(note(
            "Único contexto que recibe Chief por debajo; el daemon solo comunica y persiste sesiones.",
            17.6,
            t,
        ))
}
