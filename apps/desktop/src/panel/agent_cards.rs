use std::f32::consts::FRAC_PI_2;

use mh_protocol::agents::Agent;
use rune::{Color, Cursor, El, LineCap, Shape, canvas_with, col, el, icon, row, text};

use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{icons, mono, sans};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentCard {
    TaskList {
        id: String,
        title: String,
        chips: Vec<String>,
        note: Option<String>,
    },
    WebSearch {
        id: String,
        title: String,
        queries: Vec<(String, String)>,
        sources: Vec<String>,
    },
}

pub fn cards_for(s: &AppState, agent: &Agent) -> Vec<AgentCard> {
    s.panel
        .demo_task_cards
        .get(&agent.id)
        .cloned()
        .unwrap_or_default()
}

pub fn view(s: &AppState, t: &Tokens, card: &AgentCard) -> El {
    match card {
        AgentCard::TaskList {
            id,
            title,
            chips,
            note,
        } => task_list(s, t, id, title, chips, note.as_deref()),
        AgentCard::WebSearch {
            id,
            title,
            queries,
            sources,
        } => web_search(s, t, id, title, queries, sources),
    }
}

fn task_list(
    s: &AppState,
    t: &Tokens,
    id: &str,
    title: &str,
    chips: &[String],
    note: Option<&str>,
) -> El {
    let open = !s.panel.collapsed_cards.contains(id);
    let toggle_id = id.to_owned();
    let head = row()
        .key(format!("agent-card-{id}"))
        .role("button")
        .label(title.to_owned())
        .expanded(open)
        .w_full()
        .h(26.0)
        .gap(7.0)
        .center_y()
        .justify_between()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(move |s: &mut AppState| {
            if !s.panel.collapsed_cards.remove(&toggle_id) {
                s.panel.collapsed_cards.insert(toggle_id.clone());
            }
        })
        .child(
            row()
                .gap(7.0)
                .center_y()
                .min_w(0.0)
                .shrink()
                .child(icon(&icons::CODE_SLASH, 14.0).color(t.text_3).a11y_hidden())
                .child(
                    text(title.to_owned())
                        .font(sans(12.5, 500.0, 17.0, -0.004))
                        .color(t.text_2)
                        .truncate(),
                ),
        )
        .child(
            icon(&icons::CHEVRON_RIGHT, 14.0)
                .color(t.text_3)
                .icon_rotation(if open { FRAC_PI_2 } else { 0.0 })
                .a11y_hidden(),
        );

    let mut body = col().w_full().gap(4.0).pb(6.0).child(head);
    if open {
        let mut inner = col().w_full().pl(21.0).gap(5.0);
        if !chips.is_empty() {
            let mut chip_row = row().w_full().flex_wrap().gap(5.0);
            for chip_label in chips {
                chip_row = chip_row.child(
                    el().px(6.0).py(2.0).radius(5.0).fill(t.chip).child(
                        text(chip_label.clone())
                            .font(mono(11.0, 400.0, 15.0, -0.02))
                            .color(t.chip_text),
                    ),
                );
            }
            inner = inner.child(chip_row);
        }
        if let Some(note) = note {
            inner = inner.child(
                text(note.to_owned())
                    .font(sans(11.5, 400.0, 15.0, 0.0))
                    .color(t.text_3),
            );
        }
        body = body.child(inner);
    }
    body
}

fn web_search(
    s: &AppState,
    t: &Tokens,
    id: &str,
    title: &str,
    queries: &[(String, String)],
    sources: &[String],
) -> El {
    let open = !s.panel.collapsed_cards.contains(id);
    let toggle_id = id.to_owned();
    let head = row()
        .key(format!("agent-card-{id}"))
        .role("button")
        .label(title.to_owned())
        .expanded(open)
        .w_full()
        .h(26.0)
        .gap(7.0)
        .center_y()
        .justify_between()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(move |s: &mut AppState| {
            if !s.panel.collapsed_cards.remove(&toggle_id) {
                s.panel.collapsed_cards.insert(toggle_id.clone());
            }
        })
        .child(
            row()
                .gap(7.0)
                .center_y()
                .min_w(0.0)
                .shrink()
                .child(icon(&icons::GLOBE, 14.0).color(t.text_3).a11y_hidden())
                .child(
                    text(title.to_owned())
                        .font(sans(12.5, 500.0, 17.0, -0.004))
                        .color(t.text_2)
                        .truncate(),
                ),
        )
        .child(
            icon(&icons::CHEVRON_RIGHT, 14.0)
                .color(t.text_3)
                .icon_rotation(if open { FRAC_PI_2 } else { 0.0 })
                .a11y_hidden(),
        );

    let mut body = col().w_full().gap(4.0).pb(6.0).child(head);
    if open {
        let guide = t.guide;
        let mut rows = col().w_full().gap(2.0);
        for (idx, (query, meta)) in queries.iter().enumerate() {
            let last = idx + 1 == queries.len() && sources.is_empty();
            let stem = canvas_with(move |[_, h], _| {
                let end = if last { h * 0.5 } else { h };
                Shape::new().line([7.5, 0.0], [7.5, end], 1.0, LineCap::Butt, guide)
            })
            .w(15.0)
            .h_full()
            .shrink()
            .a11y_hidden();
            rows = rows.child(
                row()
                    .w_full()
                    .min_h(22.0)
                    .gap(6.0)
                    .center_y()
                    .child(stem)
                    .child(
                        icon(&icons::SEARCH, 12.0)
                            .color(t.text_3)
                            .shrink()
                            .a11y_hidden(),
                    )
                    .child(
                        text(query.clone())
                            .font(sans(12.0, 400.0, 16.0, -0.002))
                            .color(t.text_2)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(
                        text(meta.clone())
                            .font(sans(11.0, 400.0, 15.0, 0.0))
                            .color(t.text_3)
                            .shrink(),
                    ),
            );
        }
        if !sources.is_empty() {
            let mut dots = row().gap(4.0).center_y();
            for (i, _src) in sources.iter().enumerate() {
                let tint = match i % 3 {
                    0 => t.provider_google,
                    1 => t.green,
                    _ => t.text_3,
                };
                dots = dots.child(
                    el().size(12.0, 12.0)
                        .radius(6.0)
                        .fill(tint.alpha(0.85))
                        .border(1.0, Color::BLACK.alpha(0.15)),
                );
            }
            rows = rows.child(
                row()
                    .w_full()
                    .h(22.0)
                    .pl(21.0)
                    .gap(6.0)
                    .center_y()
                    .child(
                        text(texts::INSPECTOR_SOURCES.get(t.lang))
                            .font(sans(11.5, 400.0, 15.0, 0.0))
                            .color(t.text_3),
                    )
                    .child(dots),
            );
        }
        body = body.child(rows);
    }
    body
}
