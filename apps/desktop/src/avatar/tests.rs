use mh_protocol::settings::Avatar;

use super::{COLORS, EXPRESSIONS, SHAPES, color_of, expression_of, shape_of};

fn avatar(expression: &str, shape: &str, color: &str) -> Avatar {
    Avatar {
        expression: expression.into(),
        shape: shape.into(),
        color: color.into(),
    }
}

#[test]
fn picker_order_matches_the_owner_spec() {
    let expressions: Vec<_> = EXPRESSIONS.iter().map(|e| e.id).collect();
    assert_eq!(
        expressions,
        [
            "neutral",
            "feliz",
            "enojado",
            "esceptico",
            "sorprendido",
            "curioso",
            "dudoso",
            "sospecha",
            "preocupado",
            "triste",
            "guino",
            "serio",
            "calma",
            "inclinado",
            "confundido"
        ]
    );
    let shapes: Vec<_> = SHAPES.iter().map(|s| s.id).collect();
    assert_eq!(shapes, ["diamante", "escudo", "bean", "squircle", "pebble"]);
    let colors: Vec<_> = COLORS.iter().map(|c| c.id).collect();
    assert_eq!(
        colors,
        [
            "azul", "menta", "lavanda", "rosa", "coral", "durazno", "celeste", "lima", "salvia",
            "custom"
        ]
    );
}

#[test]
fn unknown_parts_fall_back_to_the_default_character() {
    let unset = Avatar::default();
    assert_eq!(shape_of(&unset).id, "bean");
    assert_eq!(color_of(&unset).id, "durazno");
    assert_eq!(expression_of(&unset).id, "neutral");

    let chosen = avatar("guino", "pebble", "custom");
    assert_eq!(shape_of(&chosen).id, "pebble");
    assert!(color_of(&chosen).rainbow);
    assert_eq!(expression_of(&chosen).id, "guino");
}

#[test]
fn every_part_rasterizes() {
    let icons = SHAPES
        .iter()
        .flat_map(|s| [&s.side, &s.front])
        .chain(EXPRESSIONS.iter().flat_map(|e| [&e.face, &e.chip]));
    for icon in icons {
        let inked = rune::text::icon_coverage(icon, 96)
            .iter()
            .any(|coverage| *coverage == 255);
        assert!(inked, "{} draws nothing", icon.name);
    }
}
