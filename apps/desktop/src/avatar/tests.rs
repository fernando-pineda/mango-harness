use mh_protocol::agents::AgentAvatar;
use mh_protocol::settings::Avatar;
use rune::Color;
use rune::text::{TextSystem, icon_coverage};

use super::{AGENTS, COLORS, EXPRESSIONS, SHAPES, agent_of, color_of, expression_of, shape_of};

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
fn tinted_layers_are_monochrome_and_draw() {
    let mut text = TextSystem::default();
    let layers = SHAPES
        .iter()
        .flat_map(|s| [&s.side, &s.front])
        .chain(EXPRESSIONS.iter().flat_map(|e| [&e.face, &e.chip]));
    for icon in layers {
        let own_colors = text.color_icon(icon, 96, Color::WHITE, false);
        assert!(own_colors.is_none(), "{} ignores its tint", icon.name);
        let inked = icon_coverage(icon, 96).contains(&255);
        assert!(inked, "{} draws nothing", icon.name);
    }
}

#[test]
fn painted_art_keeps_its_own_colors() {
    let mut text = TextSystem::default();
    let art = SHAPES
        .iter()
        .map(|s| &s.rainbow)
        .chain(AGENTS.iter().map(|a| &a.art));
    for icon in art {
        let pixels = text
            .color_icon(icon, 96, Color::BLACK, false)
            .unwrap_or_else(|| panic!("{} has no colors", icon.name));
        let painted = pixels
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] == 255 && p[0].max(p[1]).max(p[2]) > 128);
        assert!(painted, "{} draws nothing", icon.name);
    }
}

#[test]
fn agents_resolve_by_prototype_key() {
    let ids: Vec<_> = AGENTS.iter().map(|a| a.id).collect();
    assert_eq!(
        ids,
        [
            "tito", "brisa", "nori", "milo", "sora", "paco", "kira", "beto", "luma", "nico",
            "duna", "rolo", "vera"
        ]
    );
    for id in ids {
        let avatar = AgentAvatar {
            shape: id.into(),
            color: String::new(),
        };
        assert_eq!(agent_of(&avatar).id, id);
    }
}
