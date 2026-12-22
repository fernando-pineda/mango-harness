use mh_i18n::Text;
use rune::Icon;

use super::texts;

pub const BEAN: usize = 2;
pub const DURAZNO: usize = 5;
pub const NEUTRAL: usize = 0;

pub struct Silhouette {
    pub id: &'static str,
    pub label: Text,
    pub side: Icon,
    pub front: Icon,
    pub rainbow: Icon,
}

pub struct Expression {
    pub id: &'static str,
    pub label: Text,
    pub face: Icon,
    pub chip: Icon,
}

pub struct Paint {
    pub id: &'static str,
    pub label: Text,
    pub base: u32,
    pub edge: u32,
    pub ring: u32,
    pub rainbow: bool,
}

macro_rules! silhouette {
    ($id:literal, $label:expr, $body:literal) => {
        Silhouette {
            id: $id,
            label: $label,
            side: Icon {
                name: concat!("chief-side-", $id),
                view: 46.0,
                body: concat!(
                    r#"<g transform="translate(1.2 0.4)">"#,
                    $body,
                    r#"</g><g transform="translate(2.3 0.9)">"#,
                    $body,
                    r#"</g><g transform="translate(3.4 1.3)">"#,
                    $body,
                    r#"</g><g transform="translate(4.4 1.8)">"#,
                    $body,
                    "</g>"
                ),
            },
            front: Icon {
                name: concat!("chief-front-", $id),
                view: 46.0,
                body: $body,
            },
            rainbow: Icon::svg(
                concat!("chief-rainbow-", $id),
                concat!(
                    r##"<svg viewBox="0 0 46 46"><defs><linearGradient id="chiefCustomGrad" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#a8dcd7"/><stop offset=".34" stop-color="#b3a2ee"/><stop offset=".66" stop-color="#e9a3cf"/><stop offset="1" stop-color="#f2c68e"/></linearGradient></defs><g fill="url(#chiefCustomGrad)">"##,
                    $body,
                    "</g></svg>"
                ),
            ),
        }
    };
}

macro_rules! expression {
    ($id:literal, $label:expr, $body:literal) => {
        Expression {
            id: $id,
            label: $label,
            face: Icon {
                name: concat!("chief-face-", $id),
                view: 46.0,
                body: concat!(r#"<g transform="translate(-5 0.8)">"#, $body, "</g>"),
            },
            chip: Icon {
                name: concat!("chief-chip-", $id),
                view: 44.0,
                body: concat!(
                    r#"<g transform="translate(22 22) scale(1.12) translate(-22 -22)">"#,
                    $body,
                    "</g>"
                ),
            },
        }
    };
}

macro_rules! paint {
    ($id:literal, $label:expr, $base:literal, $edge:literal, $ring:literal, $rainbow:literal) => {
        Paint {
            id: $id,
            label: $label,
            base: $base,
            edge: $edge,
            ring: $ring,
            rainbow: $rainbow,
        }
    };
}

pub static SHAPES: [Silhouette; 5] = [
    silhouette!(
        "diamante",
        texts::DIAMOND,
        r#"<rect x="9.4" y="9.4" width="25.2" height="25.2" rx="4.2" transform="rotate(45 22 22)"/>"#
    ),
    silhouette!(
        "escudo",
        texts::SHIELD,
        r#"<path d="M22 5C24.6 7.8 27.4 9.2 30.8 9.8 34.2 10.4 36.4 12.2 36.6 15.6 36.6 25.2 30.6 33.6 22 38.6 13.4 33.6 7.4 25.2 7.4 15.6 7.6 12.2 9.8 10.4 13.2 9.8 16.6 9.2 19.4 7.8 22 5Z"/>"#
    ),
    silhouette!(
        "bean",
        texts::BEAN,
        r#"<g transform="rotate(-3 22 22)"><path d="M21.8 4.8C30.2 4.2 37 9.6 38.2 18.2 38.8 22.6 37.2 25.4 36.4 28.6 35.4 32.6 35 36.4 31 38.4 27 40.4 20.8 39.4 15.8 38.2 10 36.8 5.6 32.4 4.8 26.4 4 21.2 4.8 15.8 8 11.8 11.4 7.6 16 5.2 21.8 4.8Z"/></g>"#
    ),
    silhouette!(
        "squircle",
        texts::SQUIRCLE,
        r#"<g transform="rotate(-2 22 22)"><rect x="5.6" y="5.6" width="32.8" height="32.8" rx="11.2"/></g>"#
    ),
    silhouette!(
        "pebble",
        texts::PEBBLE,
        r#"<g transform="rotate(9 22 22)"><path d="M22.2 5.4C29.2 5.4 35.2 10.6 36.8 18 38.6 26 34.6 34.8 26.6 37.8 19.2 40.4 11.4 35.8 8.2 28.6 5.2 21.6 7 13.6 12.6 9.2 15.4 6.8 18.8 5.4 22.2 5.4Z"/></g>"#
    ),
];

pub static EXPRESSIONS: [Expression; 15] = [
    expression!(
        "neutral",
        texts::NEUTRAL,
        r#"<rect x="15.2" y="14.6" width="5" height="14.8" rx="2.5"/><rect x="23.8" y="14.6" width="5" height="14.8" rx="2.5"/>"#
    ),
    expression!(
        "feliz",
        texts::HAPPY,
        r#"<path d="M12.4 26.2Q16.2 18.4 20 26.2M24 26.2Q27.8 18.4 31.6 26.2" fill="none" stroke="currentColor" stroke-width="3.2" stroke-linecap="round"/>"#
    ),
    expression!(
        "enojado",
        texts::ANGRY,
        r#"<path d="M12.6 14.8 19 18M31.4 14.8 25 18" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round"/><circle cx="16.6" cy="24" r="3.3"/><circle cx="27.4" cy="24" r="3.3"/>"#
    ),
    expression!(
        "esceptico",
        texts::SKEPTICAL,
        r#"<path d="M13 15.4 19 14.8M24.2 13 30.4 14.4" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"/><rect x="14" y="17.2" width="4.6" height="11.2" rx="2.3"/><circle cx="27.6" cy="23.8" r="3.1"/>"#
    ),
    expression!(
        "sorprendido",
        texts::SURPRISED,
        r#"<path d="M13.6 12.6 20.2 12.2M23.8 12.2 30.4 12.6" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/><rect x="14" y="15.6" width="6.6" height="18.6" rx="3.3"/><rect x="23.4" y="15.6" width="6.6" height="18.6" rx="3.3"/>"#
    ),
    expression!(
        "curioso",
        texts::CURIOUS,
        r#"<path d="M12.8 14.4 19 14M24 12.4 30.6 13.6" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"/><g transform="rotate(-6 22 22)"><rect x="15.2" y="16" width="4.8" height="14" rx="2.4"/><rect x="24.6" y="19.2" width="4.8" height="10.4" rx="2.4"/></g>"#
    ),
    expression!(
        "dudoso",
        texts::DOUBTFUL,
        r#"<rect x="14.2" y="14.2" width="5.6" height="16" rx="2.8"/><rect x="24" y="21.6" width="8.4" height="4.8" rx="2.4"/>"#
    ),
    expression!(
        "sospecha",
        texts::SUSPICIOUS,
        r#"<rect x="12.2" y="19.8" width="8.8" height="5" rx="2.5"/><rect x="22.8" y="20.2" width="8.4" height="4.6" rx="2.3"/>"#
    ),
    expression!(
        "preocupado",
        texts::WORRIED,
        r#"<path d="M12.6 15.2Q16.2 11.6 19.8 14.2M24.2 14.2Q27.8 11.6 31.4 15.2" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round"/><circle cx="16.2" cy="23.8" r="3.2"/><circle cx="27.8" cy="23.8" r="3.2"/>"#
    ),
    expression!(
        "triste",
        texts::SAD,
        r#"<path d="M13.2 14.4 19.6 11.8M30.8 14.4 24.4 11.8" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"/><rect x="14" y="15.8" width="5" height="14.8" rx="2.5"/><rect x="25" y="15.8" width="5" height="14.8" rx="2.5"/>"#
    ),
    expression!(
        "guino",
        texts::WINK,
        r#"<path d="M13.2 14.2 18.8 14M24 12.4 30 13.6" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round"/><rect x="12.4" y="20.4" width="7.6" height="5" rx="2.5"/><circle cx="27.8" cy="23.2" r="4.2"/>"#
    ),
    expression!(
        "serio",
        texts::SERIOUS,
        r#"<path d="M12.6 13.8Q17.2 15.4 22 13.8T31.4 13.8" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round"/><rect x="13.4" y="20.2" width="8.2" height="5.2" rx="2.6"/><rect x="22.4" y="20.2" width="8.2" height="5.2" rx="2.6"/>"#
    ),
    expression!(
        "calma",
        texts::CALM,
        r#"<path d="M12.4 23.2Q16.2 19.6 20 23.2M24 23.2Q27.8 19.6 31.6 23.2" fill="none" stroke="currentColor" stroke-width="3.2" stroke-linecap="round"/>"#
    ),
    expression!(
        "inclinado",
        texts::TILTED,
        r#"<g transform="rotate(-14 22 22)"><rect x="14.6" y="15.6" width="4.8" height="12.8" rx="2.4"/><rect x="24.2" y="15.2" width="4.8" height="13" rx="2.4"/></g>"#
    ),
    expression!(
        "confundido",
        texts::CONFUSED,
        r#"<path d="M13 11.8 19 10.6M23.8 9.4Q27.4 8.8 31 10.8" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round"/><circle cx="16" cy="22.8" r="3.4"/><rect x="24.2" y="13.6" width="6" height="17.6" rx="3" transform="rotate(12 27.2 22.4)"/>"#
    ),
];

pub static COLORS: [Paint; 10] = [
    paint!(
        "azul",
        texts::PERIWINKLE,
        0x8fa8f0,
        0x5e78c4,
        0x5e78c4,
        false
    ),
    paint!("menta", texts::MINT, 0xa8dcd7, 0x6fb3ac, 0x6fb3ac, false),
    paint!(
        "lavanda",
        texts::LAVENDER,
        0xb3a2ee,
        0x7c69c4,
        0x7c69c4,
        false
    ),
    paint!("rosa", texts::PINK, 0xe9a3cf, 0xbd6fa0, 0xbd6fa0, false),
    paint!("coral", texts::CORAL, 0xeb9492, 0xbf6462, 0xbf6462, false),
    paint!("durazno", texts::PEACH, 0xf2c68e, 0xc98f3a, 0xd97724, false),
    paint!("celeste", texts::SKY, 0xa6d8f5, 0x6fa6c9, 0x6fa6c9, false),
    paint!("lima", texts::LIME, 0xd7e8a3, 0xa3b96a, 0xa3b96a, false),
    paint!("salvia", texts::SAGE, 0xa9d8ba, 0x72ab88, 0x72ab88, false),
    paint!(
        "custom",
        texts::MULTICOLOR,
        0xc58fd8,
        0x8a5aa8,
        0x8a5aa8,
        true
    ),
];
