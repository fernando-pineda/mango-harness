use std::collections::HashSet;

use mh_protocol::agents::AgentAvatar;

const NAMES: &[&str] = &[
    "Tito", "Brisa", "Nori", "Milo", "Sora", "Paco", "Kira", "Beto", "Luma", "Nico", "Duna",
    "Rolo", "Vera", "Pipo", "Lola", "Chema", "Mika", "Tavo", "Nube", "Coco", "Yuki", "Memo",
    "Lupe", "Rita", "Gael", "Maya", "Quique", "Olga", "Toño", "Perla", "Dani", "Kiko", "Alma",
    "Pepe", "Noa", "Rulo", "Iris", "Chuy", "Lila", "Moni", "Teo", "Abril", "Fito", "Selva", "Gus",
    "Miel", "Lalo", "Zoe", "Nacho", "Ciro", "Frida", "Bruno", "Menta", "Hugo", "Paz", "Tomi",
    "Uma", "Rocco", "Cielo", "Leo",
];
const SHAPES: &[&str] = &["diamante", "escudo", "bean", "squircle", "pebble"];
const COLORS: &[&str] = &[
    "azul", "menta", "lavanda", "rosa", "coral", "durazno", "celeste", "lima", "salvia",
];

pub(crate) fn pick(live: &HashSet<String>, roll: u32) -> String {
    let free: Vec<_> = NAMES.iter().filter(|name| !live.contains(**name)).collect();
    if let Some(name) = free.get(roll as usize % free.len().max(1)) {
        return (**name).to_owned();
    }
    let base = NAMES[roll as usize % NAMES.len()];
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|name| !live.contains(name))
        .unwrap_or_else(|| base.to_owned())
}

pub(crate) fn avatar(roll: u32) -> AgentAvatar {
    let roll = roll as usize;
    AgentAvatar {
        shape: SHAPES[roll % SHAPES.len()].to_owned(),
        color: COLORS[roll / SHAPES.len() % COLORS.len()].to_owned(),
    }
}

pub(crate) fn slug(text: &str, max: usize) -> String {
    let mut slug = String::new();
    for ch in text.chars().flat_map(char::to_lowercase) {
        let ch = match ch {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            'ñ' => 'n',
            ch if ch.is_ascii_alphanumeric() => ch,
            _ => '-',
        };
        if ch != '-' || !(slug.is_empty() || slug.ends_with('-')) {
            slug.push(ch);
        }
        if slug.len() >= max {
            break;
        }
    }
    slug.trim_end_matches('-').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_name_is_never_reused() {
        let mut live = HashSet::new();
        for roll in 0..(NAMES.len() as u32 * 2 + 5) {
            let name = pick(&live, roll.wrapping_mul(2_654_435_761));
            assert!(live.insert(name.clone()), "{name} was live");
        }
    }

    #[test]
    fn a_name_is_free_again_once_its_agent_is_gone() {
        let live: HashSet<_> = NAMES[1..].iter().map(|name| (*name).to_owned()).collect();
        assert_eq!(pick(&live, 41), NAMES[0]);
    }

    #[test]
    fn slugs_are_safe_for_branches_and_folders() {
        assert_eq!(
            slug("Toño: arregla el botón!!", 40),
            "tono-arregla-el-boton"
        );
        assert_eq!(slug("  ../../etc  ", 40), "etc");
        assert_eq!(slug("abc def", 4), "abc");
    }
}
