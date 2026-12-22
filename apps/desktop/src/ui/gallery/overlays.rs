use rune::{El, col, el, icon, row, text};

use super::super::*;
use super::section;
use crate::theme::Tokens;

const TREE_AXIS: f32 = 18.0;
const TREE_STEP: f32 = 20.0;

pub fn sections(t: &Tokens) -> [El; 3] {
    [
        col()
            .gap(32.0)
            .child(section(t, "Menu", vec![menu_sample(t)]))
            .child(section(t, "Popover", vec![popover_sample(t)])),
        col()
            .gap(32.0)
            .child(section(t, "Toast", toasts(t)))
            .child(section(t, "Segmented Control", vec![segments(t)]))
            .child(section(t, "Status Dot", vec![dots(t)]))
            .child(section(t, "Skeleton", vec![skeletons(t)])),
        col()
            .gap(32.0)
            .child(section(t, "Tree View", vec![tree(t)]))
            .child(section(
                t,
                "Drawer",
                vec![
                    drawer_sample(t, "drawer-floating", true),
                    drawer_sample(t, "drawer-attached", false),
                ],
            )),
    ]
}

fn menu_sample(t: &Tokens) -> El {
    let dot = || status_dot(t, DotTone::Blue);
    menu(t, "menu", "Acciones")
        .w(266.0)
        .child(menu_label(t, "Estado"))
        .child(MenuItem::new("menu-default", "Todos").build(t))
        .child(
            MenuItem::new("menu-checked", "Activos")
                .checked(true)
                .build(t),
        )
        .child(menu_divider(t))
        .child(
            MenuItem::new("menu-detail", "Anthropic")
                .leading(dot())
                .detail("5")
                .build(t),
        )
}

fn popover_sample(t: &Tokens) -> El {
    let line = |label: &str, style, ink| text(label.to_string()).font(style).color(ink).wrap();
    popover(t, "popover", "Compartir").w(320.0).child(
        col()
            .gap(2.0)
            .child(line("Compartir", body_medium(), t.board.text_primary))
            .child(line(
                "Cualquiera con el enlace puede verlo.",
                body_2_regular(),
                t.board.text_secondary,
            )),
    )
}

fn toasts(t: &Tokens) -> Vec<El> {
    [
        (ToastStatus::Neutral, "Copiado"),
        (
            ToastStatus::Error,
            "No se pudo completar: ese comentario ya no existe",
        ),
    ]
    .into_iter()
    .map(|(status, text)| el().w(400.0).child(toast_sample(t, status, text)))
    .collect()
}

fn segments(t: &Tokens) -> El {
    row().child(segmented_control(
        t,
        "segmented",
        "Tema",
        0,
        vec![
            segment(t, "segment-dark", "Oscuro", &icons::MOON, true),
            segment(t, "segment-light", "Claro", &icons::SUN, false),
        ],
    ))
}

fn dots(t: &Tokens) -> El {
    row().gap(12.0).children(
        [
            ("dot-gray", DotTone::Gray),
            ("dot-green", DotTone::Green),
            ("dot-yellow", DotTone::Yellow),
            ("dot-blue", DotTone::Blue),
            ("dot-red", DotTone::Red),
        ]
        .map(|(key, tone)| status_dot(t, tone).key(key)),
    )
}

fn skeletons(t: &Tokens) -> El {
    row()
        .gap(12.0)
        .center_y()
        .child(skeleton_circle(t, 40.0).key("skeleton-circle"))
        .child(skeleton_text(t, 128.0, 14.0).key("skeleton-text"))
        .child(skeleton(t).size(160.0, 56.0).key("skeleton-rect"))
}

fn tree(t: &Tokens) -> El {
    let axis = |level: usize| TREE_AXIS + TREE_STEP * level as f32;
    let elbow = |level: usize, reach: f32, last: bool| {
        Some(Elbow {
            axis: axis(level),
            reach,
            middle: 19.0,
            last,
        })
    };
    let open = |level: usize| Some((axis(level), 27.0));
    let rows = [
        ("tree-root", "Milo", 0, None, open(0), vec![]),
        (
            "tree-open",
            "Duna",
            1,
            elbow(0, 12.0, false),
            open(1),
            vec![],
        ),
        (
            "tree-deep",
            "Vera",
            2,
            elbow(1, 16.0, true),
            None,
            vec![axis(0)],
        ),
        ("tree-last", "Rolo", 1, elbow(0, 16.0, true), None, vec![]),
    ];
    col()
        .key("tree")
        .w(260.0)
        .children(rows.map(|(key, name, level, elbow, bridge, trunks)| {
            let guides = Guides {
                trunks,
                elbow,
                bridge,
            };
            let parent = bridge.is_some();
            let mark = if parent {
                icon(&icons::CHEVRON_RIGHT, 16.0)
                    .icon_rotation(std::f32::consts::FRAC_PI_2)
                    .color(t.board.foreground_icon_tertiary)
                    .opacity(0.5)
                    .a11y_hidden()
            } else {
                el().w(if level > 0 { 4.0 } else { 16.0 })
            };
            tree_row(
                row()
                    .key(key)
                    .h(36.0)
                    .pl(10.0 + TREE_STEP * level as f32)
                    .gap(10.0)
                    .center_y()
                    .child(mark)
                    .child(text(name).font(body_regular()).color(t.board.text_primary)),
            )
            .child(tree_guides(t, guides))
        }))
}

fn drawer_sample(t: &Tokens, key: &str, floats: bool) -> El {
    el().size(344.0, 200.0).child(
        drawer_shape(t, key, "Detalles", true, floats)
            .w(320.0)
            .padding(16.0)
            .child(
                text("Detalles")
                    .py(4.0)
                    .font(body_medium())
                    .color(t.board.text_primary),
            ),
    )
}
