use std::f32::consts::FRAC_PI_2;

use mh_protocol::UnixMs;
use mh_protocol::agents::{Agent, ToolCall, ToolCallStatus};
use mh_protocol::chat::ActivityKind;
use rune::{Color, Cursor, El, Icon, LineCap, Shape, canvas_with, col, el, icon, row, text};

use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{self, icons, mono, sans};

const COMPACT_GROUP_THRESHOLD: usize = 4;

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
    if !agent.tool_calls.is_empty() {
        return Vec::new();
    }
    s.panel
        .demo_task_cards
        .get(&agent.id)
        .cloned()
        .unwrap_or_default()
}

fn tool_icon(kind: ActivityKind) -> &'static Icon {
    match kind {
        ActivityKind::Reading => &icons::FILE,
        ActivityKind::Editing => &icons::EDIT,
        ActivityKind::Searching => &icons::SEARCH,
        ActivityKind::Running => &icons::CODE_SLASH,
        ActivityKind::Browsing => &icons::GLOBE,
        ActivityKind::Delegating => &icons::NAV_AGENTS,
        ActivityKind::Thinking => &icons::SPARKLE,
        ActivityKind::Replying => &icons::CHAT,
    }
}

fn tool_duration(call: &ToolCall, now: UnixMs) -> Option<String> {
    if call.started_at <= 0 {
        return None;
    }
    let end = call.finished_at.unwrap_or(now);
    let secs = (end - call.started_at).max(0) / 1000;
    if secs == 0 && call.status == ToolCallStatus::Done {
        return None;
    }
    if secs < 60 {
        Some(format!("{secs}s"))
    } else {
        Some(format!("{}m {:02}s", secs / 60, secs % 60))
    }
}

fn has_tool_details(call: &ToolCall) -> bool {
    !call.targets.is_empty() || call.detail.as_deref().is_some_and(|d| !d.trim().is_empty())
}

fn tool_row(s: &AppState, t: &Tokens, call: &ToolCall, now: UnixMs, nested: bool) -> El {
    let expandable = has_tool_details(call);
    let open = expandable && s.panel.expanded_tools.contains(&call.id);
    let label = texts::tool_call_label(
        t.lang,
        call.kind,
        call.status,
        &call.title,
        call.target.as_deref(),
    );
    let animated = s.frozen_now.is_none() && !s.disconnected();
    let (rev, step) = s.shell.working.agent_spinner_live();
    let leading = match call.status {
        ToolCallStatus::Running => {
            ui::spinner_ring_live(t.orange_spinner, 13.0, 1.8, rev, step, animated)
        }
        ToolCallStatus::Failed => icon(&icons::ERROR, 13.5).color(t.red).a11y_hidden(),
        ToolCallStatus::Done => icon(tool_icon(call.kind), 13.5)
            .color(t.text_3)
            .a11y_hidden(),
    };
    let text_color = match call.status {
        ToolCallStatus::Running => t.text,
        ToolCallStatus::Failed => t.red,
        ToolCallStatus::Done => t.text_2,
    };
    let dur = tool_duration(call, now).map(|d| {
        text(d)
            .font(mono(10.5, 400.0, 14.0, -0.02))
            .color(t.text_3)
            .shrink()
            .a11y_hidden()
    });
    let mut head = row()
        .key(format!("agent-tool-{}", call.id))
        .w_full()
        .h(if nested { 24.0 } else { 26.0 })
        .gap(7.0)
        .center_y()
        .justify_between()
        .child(
            row()
                .gap(7.0)
                .center_y()
                .min_w(0.0)
                .grow(1.0)
                .child(leading)
                .child(
                    text(label.clone())
                        .font(sans(
                            if nested { 12.0 } else { 12.5 },
                            if call.status == ToolCallStatus::Running {
                                500.0
                            } else {
                                400.0
                            },
                            17.0,
                            -0.004,
                        ))
                        .color(text_color)
                        .truncate(),
                ),
        )
        .child(
            row()
                .gap(6.0)
                .center_y()
                .shrink()
                .children(dur)
                .children(expandable.then(|| {
                    icon(&icons::CHEVRON_RIGHT, 13.5)
                        .color(t.text_3)
                        .icon_rotation(if open { FRAC_PI_2 } else { 0.0 })
                        .a11y_hidden()
                })),
        );
    if expandable {
        let toggle_id = call.id.clone();
        head = head
            .role("button")
            .label(label)
            .expanded(open)
            .radius(6.0)
            .px(4.0)
            .mx(-4.0)
            .hover_fill(t.hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .press_on_return()
            .focus_ring(2.0, 0.0, t.board.border_focus_ring)
            .on_press(move |s: &mut AppState| {
                if !s.panel.expanded_tools.remove(&toggle_id) {
                    s.panel.expanded_tools.insert(toggle_id.clone());
                }
            });
    } else {
        head = head.role("listitem").label(label);
    }

    let mut body = col().w_full().gap(4.0).child(head);
    if open {
        let mut inner = col().w_full().pl(21.0).pb(4.0).gap(5.0);
        if !call.targets.is_empty() {
            let mut chip_row = row().w_full().flex_wrap().gap(5.0);
            for chip_label in &call.targets {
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
        if let Some(detail) = call
            .detail
            .as_deref()
            .map(str::trim)
            .filter(|d| !d.is_empty())
        {
            let use_mono = matches!(
                call.kind,
                ActivityKind::Running | ActivityKind::Browsing | ActivityKind::Searching
            ) && call.status != ToolCallStatus::Failed;
            inner = inner.child(
                text(detail.to_owned())
                    .font(if use_mono {
                        mono(11.0, 400.0, 16.0, -0.02)
                    } else {
                        sans(11.5, 400.0, 16.0, 0.0)
                    })
                    .color(if call.status == ToolCallStatus::Failed {
                        t.red
                    } else {
                        t.text_3
                    })
                    .wrap()
                    .wrap_anywhere(),
            );
        }
        body = body.child(inner);
    }
    body
}

pub fn tool_call_group_view(
    s: &AppState,
    t: &Tokens,
    group_key: &str,
    calls: &[ToolCall],
    now: UnixMs,
) -> El {
    if calls.is_empty() {
        return el();
    }
    if calls.len() <= COMPACT_GROUP_THRESHOLD {
        let mut out = col().w_full().gap(2.0).pt(2.0).pb(14.0);
        for call in calls {
            out = out.child(tool_row(s, t, call, now, false));
        }
        return out;
    }

    let running = calls
        .iter()
        .filter(|c| c.status == ToolCallStatus::Running)
        .count();
    let any_failed = calls.iter().any(|c| c.status == ToolCallStatus::Failed);
    let open = s.panel.expanded_tool_groups.contains(group_key);
    let summary = texts::tool_group_summary(t.lang, calls.len(), running);
    let toggle_key = group_key.to_owned();
    let animated = s.frozen_now.is_none() && !s.disconnected();
    let (rev, step) = s.shell.working.agent_spinner_live();
    let leading = if running > 0 {
        ui::spinner_ring_live(t.orange_spinner, 13.0, 1.8, rev, step, animated)
    } else if any_failed {
        icon(&icons::ERROR, 13.5).color(t.red).a11y_hidden()
    } else {
        icon(&icons::CODE_SLASH, 13.5).color(t.text_3).a11y_hidden()
    };

    let head = row()
        .key(format!("agent-tool-group-{group_key}"))
        .role("button")
        .label(summary.clone())
        .expanded(open)
        .w_full()
        .h(26.0)
        .px(4.0)
        .mx(-4.0)
        .gap(7.0)
        .center_y()
        .justify_between()
        .radius(6.0)
        .hover_fill(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .on_press(move |s: &mut AppState| {
            if !s.panel.expanded_tool_groups.remove(&toggle_key) {
                s.panel.expanded_tool_groups.insert(toggle_key.clone());
            }
        })
        .child(
            row()
                .gap(7.0)
                .center_y()
                .min_w(0.0)
                .grow(1.0)
                .child(leading)
                .child(
                    text(summary)
                        .font(sans(12.5, 500.0, 17.0, -0.004))
                        .color(if running > 0 { t.text } else { t.text_2 })
                        .truncate(),
                ),
        )
        .child(
            icon(&icons::CHEVRON_RIGHT, 13.5)
                .color(t.text_3)
                .icon_rotation(if open { FRAC_PI_2 } else { 0.0 })
                .a11y_hidden(),
        );

    let mut out = col().w_full().gap(2.0).pt(2.0).pb(14.0).child(head);
    if open {
        let guide = t.guide;
        let mut rows = col().w_full().gap(2.0);
        for (idx, call) in calls.iter().enumerate() {
            let last = idx + 1 == calls.len();
            let stem = canvas_with(move |[_, h], _| {
                let end = if last { h * 0.5 } else { h };
                Shape::new().line([7.5, 0.0], [7.5, end], 1.0, LineCap::Butt, guide)
            })
            .w(15.0)
            .h_full()
            .shrink()
            .a11y_hidden();
            rows = rows.child(
                row().w_full().gap(4.0).items_stretch().child(stem).child(
                    el().grow(1.0)
                        .min_w(0.0)
                        .child(tool_row(s, t, call, now, true)),
                ),
            );
        }
        out = out.child(rows);
    } else if let Some(active) = calls
        .iter()
        .rev()
        .find(|c| c.status == ToolCallStatus::Running)
    {
        out = out.child(
            el().w_full()
                .pl(19.0)
                .child(tool_row(s, t, active, now, true)),
        );
    }
    out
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
