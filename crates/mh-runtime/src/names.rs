use std::collections::HashSet;

use mh_protocol::agents::{AGENT_SHAPES, AgentAvatar};

const NAMES: &[&str] = &[
    "Tito", "Brisa", "Nori", "Milo", "Sora", "Paco", "Kira", "Beto", "Luma", "Nico", "Duna",
    "Rolo", "Vera", "Pipo", "Lola", "Chema", "Mika", "Tavo", "Nube", "Coco", "Yuki", "Memo",
    "Lupe", "Rita", "Gael", "Maya", "Quique", "Olga", "Toño", "Perla", "Dani", "Kiko", "Alma",
    "Pepe", "Noa", "Rulo", "Iris", "Chuy", "Lila", "Moni", "Teo", "Abril", "Fito", "Selva", "Gus",
    "Miel", "Lalo", "Zoe", "Nacho", "Ciro", "Frida", "Bruno", "Menta", "Hugo", "Paz", "Tomi",
    "Uma", "Rocco", "Cielo", "Leo",
];
const COLORS: &[&str] = &[
    "azul", "menta", "lavanda", "rosa", "coral", "durazno", "celeste", "lima", "salvia",
];

pub(crate) fn pick(live: &HashSet<String>, taken: &HashSet<String>, roll: u32) -> String {
    let free: Vec<_> = NAMES
        .iter()
        .filter(|name| !live.contains(**name) && !taken.contains(&name.to_lowercase()))
        .collect();
    if let Some(name) = free.get(roll as usize % free.len().max(1)) {
        return (**name).to_owned();
    }
    let base = NAMES[roll as usize % NAMES.len()];
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|name| !live.contains(name))
        .unwrap_or_else(|| base.to_owned())
}

pub(crate) fn avatar(name: &str, taken: &HashSet<String>, roll: u32) -> AgentAvatar {
    let roll = roll as usize;
    let own = name.to_lowercase();
    let mut choices = AGENT_SHAPES.to_vec();
    if choices.contains(&own.as_str()) {
        choices.retain(|shape| *shape == own);
    } else if choices.iter().any(|shape| !taken.contains(*shape)) {
        choices.retain(|shape| !taken.contains(*shape));
    }
    AgentAvatar {
        shape: choices[roll % choices.len()].to_owned(),
        color: COLORS[roll % COLORS.len()].to_owned(),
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
            let name = pick(&live, &HashSet::new(), roll.wrapping_mul(2_654_435_761));
            assert!(live.insert(name.clone()), "{name} was live");
        }
    }

    #[test]
    fn a_name_is_free_again_once_its_agent_is_gone() {
        let live: HashSet<_> = NAMES[1..].iter().map(|name| (*name).to_owned()).collect();
        assert_eq!(pick(&live, &HashSet::new(), 41), NAMES[0]);
    }

    #[test]
    fn a_name_waits_while_another_agent_has_its_avatar() {
        let live: HashSet<_> = NAMES[2..].iter().map(|name| (*name).to_owned()).collect();
        let taken = HashSet::from(["tito".to_owned()]);
        for roll in 0..20 {
            assert_eq!(pick(&live, &taken, roll), "Brisa");
        }
    }

    #[test]
    fn a_name_with_its_own_avatar_uses_it_even_if_another_agent_has_it() {
        let taken = HashSet::from(["brisa".to_owned()]);
        for roll in 0..20 {
            assert_eq!(avatar("Brisa", &taken, roll).shape, "brisa");
        }
    }

    #[test]
    fn another_name_gets_a_free_avatar_while_there_is_one() {
        let mut taken = HashSet::new();
        for roll in 0..AGENT_SHAPES.len() as u32 {
            let shape = avatar("Pipo", &taken, roll.wrapping_mul(2_654_435_761)).shape;
            assert!(AGENT_SHAPES.contains(&shape.as_str()), "{shape}");
            assert!(taken.insert(shape), "a free avatar was left");
        }
        let shared = avatar("Pipo", &taken, 7).shape;
        assert!(AGENT_SHAPES.contains(&shared.as_str()), "{shared}");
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
