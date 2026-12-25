mod overlays;
mod settings;

use std::collections::BTreeMap;

use rune::{El, TextEdit, col, el, row, text};

use super::*;
use crate::app::AppState;
use crate::theme::Tokens;

const FIELDS: [(&str, &str); 7] = [
    ("field-empty", ""),
    ("field-filled", "Kinal web"),
    ("field-mono", "~/Documents/kinal-web"),
    ("area", "Revisa el login en 390px"),
    ("search-medium-filled", "kinal"),
    ("search-small-filled", "kinal"),
    ("search-small-empty", ""),
];
const SAMPLE: &str = "Copiar endpoint MCP";
const SIZES: [(&str, ButtonSize); 3] = [
    ("medium", ButtonSize::Medium),
    ("small", ButtonSize::Small),
    ("xs", ButtonSize::Xs),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Buttons,
    Fields,
    Overlays,
    Settings,
}

#[derive(Default)]
pub struct Gallery {
    pub page: Option<Page>,
    pub edits: BTreeMap<&'static str, TextEdit>,
}

pub fn buttons_scene(s: &mut AppState) {
    s.gallery.page = Some(Page::Buttons);
}

pub fn settings_scene(s: &mut AppState) {
    s.gallery.page = Some(Page::Settings);
}

pub fn fields_scene(s: &mut AppState) {
    s.gallery.page = Some(Page::Fields);
    s.gallery.edits = FIELDS
        .map(|(key, content)| (key, TextEdit::new(content)))
        .into();
    let mut message = TextEdit::new("Revisa #kinal-web hoy");
    message.replace_with_pill(7..17, "kinal-web", "#kinal-web");
    s.gallery.edits.insert("token-input", message);
}

pub fn overlays_scene(s: &mut AppState) {
    s.gallery.page = Some(Page::Overlays);
}

pub fn view(s: &AppState, t: &Tokens, page: Page) -> El {
    let sheet = row()
        .w_full()
        .h_full()
        .fill(t.board.background_full)
        .padding(32.0)
        .gap(40.0)
        .items_start();
    match page {
        Page::Buttons => buttons_page(t, sheet),
        Page::Fields => fields_page(s, t, sheet),
        Page::Overlays => sheet.children(overlays::sections(t)),
        Page::Settings => sheet.children(settings::sections(t)),
    }
}

fn buttons_page(t: &Tokens, sheet: El) -> El {
    sheet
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

fn access(key: &'static str) -> impl for<'a> Fn(&'a mut AppState) -> &'a mut TextEdit {
    move |s| s.gallery.edits.entry(key).or_default()
}

fn fields_page(s: &AppState, t: &Tokens, sheet: El) -> El {
    let edit = |key: &'static str| s.gallery.edits.get(key).cloned().unwrap_or_default();
    let field = |key: &'static str, monospace: bool| {
        text_field(
            t,
            key,
            &edit(key),
            key,
            "Escribe aquí",
            monospace,
            access(key),
        )
    };
    let search = |key: &'static str, size: FieldSize| {
        search_field(t, key, &edit(key), "Buscar proyecto", size, access(key))
    };
    let area = text_area(
        t,
        "area",
        &edit("area"),
        "area",
        body_regular(),
        96.0,
        access("area"),
    );
    let label = field_label(t, "Nombre").key("field-label");
    let draft = edit("token-input");
    let message = input(t, &draft, body_regular(), "message", "")
        .key("token-input")
        .single_line()
        .on_edit(access("token-input"));
    let message = with_tokens(t, message, &draft);
    let colors = [
        ("chip-neutral", ChipColor::Neutral),
        ("chip-lime", ChipColor::Lime),
        ("chip-yellow", ChipColor::Yellow),
        ("chip-rose", ChipColor::Rose),
        ("chip-blue", ChipColor::Blue),
    ];
    let chips = colors.map(|(key, color)| chip(t, "#kinal-web", color).key(key));
    let link = chip_button(t, "chip-button", "#kinal-web", false).child(
        text("#kinal-web")
            .font(caption_1_medium())
            .color(t.board.text_secondary),
    );
    let rings = |size: RingSize, name: &str| {
        row().gap(12.0).children(
            [
                ("anthropic", 68),
                ("google", 42),
                ("openai", 100),
                ("opencode", 0),
                ("zcode", 35),
            ]
            .map(|(provider, used)| {
                usage_ring(t, provider, used, size).key(format!("ring-{name}-{provider}"))
            }),
        )
    };
    let column = || col().w(320.0).gap(32.0);
    let controls = row()
        .gap(8.0)
        .center_y()
        .child(composer_add(t, "composer-add", "Agregar"))
        .child(composer_mic(t, "composer-mic", "Voz"))
        .child(composer_send(t, "composer-send", "Enviar", false))
        .child(composer_send(t, "composer-send-disabled", "Enviar", true));
    sheet
        .child(
            column()
                .child(section(
                    t,
                    "Input",
                    vec![
                        label,
                        field("field-empty", false),
                        field("field-filled", false),
                        field("field-mono", true),
                    ],
                ))
                .child(section(t, "Textarea", vec![area])),
        )
        .child(
            column()
                .child(section(
                    t,
                    "Search Field",
                    vec![
                        search("search-medium-empty", FieldSize::Medium),
                        search("search-medium-filled", FieldSize::Medium),
                        search("search-small-empty", FieldSize::Small),
                        search("search-small-filled", FieldSize::Small),
                    ],
                ))
                .child(section(
                    t,
                    "Chip",
                    vec![row().gap(8.0).flex_wrap().children(chips).child(link)],
                )),
        )
        .child(
            column()
                .child(section(
                    t,
                    "Composer Panel",
                    vec![composer_card(t).key("composer-card").h(64.0), controls],
                ))
                .child(section(t, "Token Input", vec![message]))
                .child(section(
                    t,
                    "Progress ring",
                    vec![rings(RingSize::Md, "md"), rings(RingSize::Lg, "lg")],
                )),
        )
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
