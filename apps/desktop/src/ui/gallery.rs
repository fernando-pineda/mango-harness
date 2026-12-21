use rune::{El, col, el, row, text};

use super::*;
use crate::app::AppState;
use crate::theme::Tokens;

const SIZES: [(&str, ButtonSize); 3] = [
    ("medium", ButtonSize::Medium),
    ("small", ButtonSize::Small),
    ("xs", ButtonSize::Xs),
];

pub fn scene(s: &mut AppState) {
    s.gallery = true;
}

pub fn view(t: &Tokens) -> El {
    row()
        .w_full()
        .h_full()
        .fill(t.board.background_full)
        .padding(32.0)
        .gap(40.0)
        .items_start()
        .child(section(t, "Button", buttons(t)))
        .child(
            col()
                .gap(32.0)
                .child(section(t, "Link Button", links(t)))
                .child(section(t, "Close Button", vec![closes(t)]))
                .child(section(t, "Shadows", vec![shadows(t)])),
        )
        .child(section(t, "Type scale", type_scale(t)))
}

fn section(t: &Tokens, title: &str, rows: Vec<El>) -> El {
    col()
        .gap(16.0)
        .child(
            text(title.to_string())
                .font(headline_medium())
                .color(t.board.text_primary),
        )
        .children(rows)
}

fn line<const N: usize>(t: &Tokens, name: String, widths: [f32; N], cells: [El; N]) -> El {
    row()
        .h(40.0)
        .center_y()
        .child(
            text(name)
                .w(148.0)
                .font(caption_1_regular())
                .color(t.board.text_secondary),
        )
        .children(
            cells
                .into_iter()
                .zip(widths)
                .map(|(cell, width)| el().w(width).child(cell)),
        )
}

fn buttons(t: &Tokens) -> Vec<El> {
    let kinds = [
        ("primary", ButtonKind::Primary),
        ("secondary", ButtonKind::Secondary),
        ("ghost", ButtonKind::Ghost),
        ("danger", ButtonKind::Danger),
    ];
    let mut rows = Vec::new();
    for (kind_name, kind) in kinds {
        for (size_name, size) in SIZES {
            let name = format!("{kind_name}-{size_name}");
            let button = |state: &str| {
                Button::new(format!("{name}-{state}"), "Guardar")
                    .kind(kind)
                    .size(size)
            };
            let icon_only = Button::icon_only(format!("{name}-only"), "Agregar", &icons::PLUS)
                .kind(kind)
                .size(size);
            rows.push(line(
                t,
                name.clone(),
                [96.0, 96.0, 144.0, 40.0],
                [
                    button("default").build(t),
                    button("disabled").disabled(true).build(t),
                    button("icons")
                        .leading_icon(&icons::PLUS)
                        .trailing_icon(&icons::ARROW_RIGHT)
                        .build(t),
                    icon_only.build(t),
                ],
            ));
        }
    }
    rows
}

fn links(t: &Tokens) -> Vec<El> {
    let kinds = [
        ("link-primary", LinkKind::Primary),
        ("link-secondary", LinkKind::Secondary),
    ];
    let mut rows = Vec::new();
    for (kind_name, kind) in kinds {
        for (size_name, size) in SIZES {
            let name = format!("{kind_name}-{size_name}");
            let link = |state: &str| {
                LinkButton::new(format!("{name}-{state}"), "Ver más")
                    .kind(kind)
                    .size(size)
            };
            rows.push(line(
                t,
                name.clone(),
                [72.0, 72.0, 84.0],
                [
                    link("default").build(t),
                    link("disabled").disabled(true).build(t),
                    link("icons").trailing_icon(&icons::ARROW_RIGHT).build(t),
                ],
            ));
        }
    }
    rows
}

fn closes(t: &Tokens) -> El {
    let sizes = [
        ("close-2xs", CloseSize::Xxs),
        ("close-xs", CloseSize::Xs),
        ("close-sm", CloseSize::Sm),
        ("close-md", CloseSize::Md),
    ];
    row()
        .h(40.0)
        .center_y()
        .gap(24.0)
        .children(sizes.map(|(key, size)| close_button(t, key, "Cerrar", size)))
}

fn shadows(t: &Tokens) -> El {
    let b = t.board;
    let layers = [
        ("shadow-2xs", &b.shadow_2xs[..]),
        ("shadow-xs", &b.shadow_xs[..]),
        ("shadow-dropdown", &b.shadow_dropdown[..]),
    ];
    row().gap(24.0).children(layers.map(|(key, layers)| {
        shadowed(
            el().key(key)
                .size(96.0, 56.0)
                .radius(10.0)
                .fill(b.background_primary_default),
            layers,
        )
    }))
}

fn type_scale(t: &Tokens) -> Vec<El> {
    [
        ("title-1-medium", title_1_medium()),
        ("title-2-medium", title_2_medium()),
        ("headline-medium", headline_medium()),
        ("body-regular", body_regular()),
        ("body-medium", body_medium()),
        ("body-2-regular", body_2_regular()),
        ("body-2-medium", body_2_medium()),
        ("caption-1-regular", caption_1_regular()),
        ("caption-1-medium", caption_1_medium()),
        ("caption-1-semibold", caption_1_semibold()),
        ("mono", body_2_regular().mono()),
    ]
    .map(|(name, style)| {
        text(format!("{name} 0123"))
            .key(name)
            .font(style)
            .color(t.board.text_primary)
    })
    .into()
}
