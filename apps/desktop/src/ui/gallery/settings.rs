use rune::{El, Tx, col, el, row};

use super::super::*;
use super::{SAMPLE, section};
use crate::app::AppState;
use crate::theme::Tokens;

pub fn sections(t: &Tokens) -> [El; 3] {
    [
        col()
            .gap(32.0)
            .child(section(t, "Switch", vec![switches(t)]))
            .child(section(t, "Select", vec![selects(t)]))
            .child(section(t, "Tabs", vec![tabs(t)]))
            .child(section(t, "Breadcrumb", vec![crumbs(t)]))
            .child(section(
                t,
                "Divider",
                vec![el().w(320.0).child(hairline(t))],
            ))
            .child(section(t, "Kbd", vec![keys(t)]))
            .child(section(t, "Tooltip", vec![tooltip(t)])),
        col().child(section(t, "Settings Modal", vec![window(t)])),
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .overlay_target(POPOVERS)
            .paint_order(1),
    ]
}

fn switches(t: &Tokens) -> El {
    row()
        .gap(16.0)
        .child(switch(t, "switch-off", "switch-off", false))
        .child(switch(t, "switch-on", "switch-on", true))
        .child(locked_switch(
            t,
            "switch-locked-off",
            "switch-locked-off",
            false,
        ))
        .child(locked_switch(
            t,
            "switch-locked-on",
            "switch-locked-on",
            true,
        ))
}

fn selects(t: &Tokens) -> El {
    let select = |key: &str| {
        Select::new(
            key,
            key,
            "anthropic",
            ["anthropic", "google", "openai"].map(|x| (x.to_string(), x.to_string())),
            |_: &mut AppState, _: &mut Tx| {},
            |_: &mut AppState, _: &str, _: &mut Tx| {},
        )
    };
    let shown = |select: Select<AppState>| el().w(190.0).child(select.build(t).w_full());
    row()
        .h(148.0)
        .items_start()
        .gap(16.0)
        .child(shown(select("select")))
        .child(shown(select("select-locked").disabled(true)))
        .child(shown(select("select-open").open(true).menu_width(190.0)))
}

fn tabs(t: &Tokens) -> El {
    let tabs = vec![
        underline_tab(t, "tab-rest", "Activos", false),
        underline_tab(t, "tab-selected", "Todos", true),
    ];
    el().w(320.0).child(tab_list(t, "tabs", "tabs", 1, tabs))
}

fn crumbs(t: &Tokens) -> El {
    let trail = vec![
        breadcrumb_link(t, "crumb", "Conectores"),
        breadcrumb_current(t, "Slack").key("crumb-current"),
    ];
    row().child(breadcrumb(t, "breadcrumb", trail).key("breadcrumb"))
}

fn keys(t: &Tokens) -> El {
    row()
        .gap(16.0)
        .child(kbd(t, "Enter").key("kbd-enter"))
        .child(kbd(t, "#").key("kbd-hash"))
}

fn tooltip(t: &Tokens) -> El {
    row().child(
        Button::icon_only("tooltip", SAMPLE, &icons::COPY)
            .kind(ButtonKind::Secondary)
            .size(ButtonSize::Small)
            .build(t),
    )
}

fn window(t: &Tokens) -> El {
    let items = vec![
        rail_item(t, "rail-selected", "General", &icons::NAV_GENERAL, true),
        rail_item(t, "rail-rest", "Projects", &icons::NAV_PROJECTS, false),
    ];
    let close = close_button(t, "modal-close", SAMPLE, CloseSize::Sm);
    modal(t, "modal", "modal").size(640.0, 480.0).child(
        row()
            .w_full()
            .h_full()
            .clip_rounded(MODAL_RADIUS)
            .child(modal_rail(t, 1440.0, "Settings", items).key("rail"))
            .child(col().grow(1.0).min_w(0.0).child(modal_header(
                modal_title(t, "General").key("modal-title"),
                [close],
            ))),
    )
}
