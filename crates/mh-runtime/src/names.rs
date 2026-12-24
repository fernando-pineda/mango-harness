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

const WORKTREE_BRANCH_PREFIX: &str = "work";
const WORKTREE_BRANCH_SLUG_MAX: usize = 40;

fn fold_slug_char(ch: char) -> char {
    match ch {
        'á' => 'a',
        'é' => 'e',
        'í' => 'i',
        'ó' => 'o',
        'ú' | 'ü' => 'u',
        'ñ' => 'n',
        ch if ch.is_ascii_alphanumeric() => ch,
        _ => '-',
    }
}

pub(crate) fn slug(text: &str, max: usize) -> String {
    let mut slug = String::new();
    for ch in text.chars().flat_map(char::to_lowercase) {
        let ch = fold_slug_char(ch);
        if ch != '-' || !(slug.is_empty() || slug.ends_with('-')) {
            slug.push(ch);
        }
        if slug.len() >= max {
            break;
        }
    }
    slug.trim_end_matches('-').to_owned()
}

pub(crate) fn worktree_branch(task: &str, agent_id: &str) -> String {
    let title = task
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or(task);
    let body = sanitize_branch_slug(title, WORKTREE_BRANCH_SLUG_MAX);
    let suffix = sanitize_branch_suffix(agent_id, &body);
    if body.is_empty() {
        format!("{WORKTREE_BRANCH_PREFIX}/{suffix}")
    } else {
        format!("{WORKTREE_BRANCH_PREFIX}/{body}-{suffix}")
    }
}

fn sanitize_branch_slug(text: &str, max: usize) -> String {
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut kept_len = 0usize;

    let flush = |tokens: &mut Vec<String>, current: &mut String, kept_len: &mut usize| {
        if current.is_empty() {
            return;
        }
        let token = std::mem::take(current);
        if token.contains("mh") || token.contains("mangoharness") {
            return;
        }
        if tokens.last().is_some_and(|prev| prev.ends_with("mango")) && token.starts_with("harness")
        {
            if let Some(removed) = tokens.pop() {
                *kept_len = kept_len.saturating_sub(removed.len() + 1);
            }
            return;
        }
        *kept_len += token.len() + usize::from(!tokens.is_empty());
        tokens.push(token);
    };

    for ch in text.chars().flat_map(char::to_lowercase) {
        let ch = fold_slug_char(ch);
        if ch == '-' {
            flush(&mut tokens, &mut current, &mut kept_len);
            if kept_len >= max && tokens.last().is_none_or(|last| !last.ends_with("mango")) {
                break;
            }
        } else if current.len() < max.saturating_add(32) {
            current.push(ch);
        }
    }
    flush(&mut tokens, &mut current, &mut kept_len);

    let mut out = tokens.join("-");
    if out.len() > max {
        out.truncate(max);
        while out.ends_with('-') {
            out.pop();
        }
    }
    out
}

fn sanitize_branch_suffix(agent_id: &str, body: &str) -> String {
    let raw = agent_id.rsplit('-').next().unwrap_or(agent_id);
    let candidate = slug(raw, 24);
    let forbidden = candidate.is_empty()
        || candidate.contains("mh")
        || candidate.contains("mango-harness")
        || candidate.contains("mangoharness")
        || (body.ends_with("mango") && candidate.starts_with("harness"));
    if forbidden {
        format!("{:08x}", fnv1a_32(agent_id))
    } else {
        candidate
    }
}

fn fnv1a_32(text: &str) -> u32 {
    let mut hash = 0x811c_9dc5_u32;
    for byte in text.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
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

    #[test]
    fn worktree_branches_use_neutral_prefix_and_strip_forbidden_terms() {
        assert_eq!(
            worktree_branch("!run pwd > where.txt\n!say Listo.", "nori-1a2b3c"),
            "work/run-pwd-where-txt-1a2b3c"
        );
        assert_eq!(
            worktree_branch(
                "Fix mh-runtime and mango-harness worktree prefix",
                "mango-harness-1a2a5b390c6e229"
            ),
            "work/fix-runtime-and-worktree-prefix-1a2a5b390c6e229"
        );
        assert_eq!(
            worktree_branch(
                "Update MH/cli + MangoHarnessd + mango mh harness",
                "tito-ab12"
            ),
            "work/update-cli-ab12"
        );
        assert_eq!(
            worktree_branch("mh mango-harness", "mango-harness-9f01"),
            "work/9f01"
        );
        assert_eq!(worktree_branch("!!! ---", "nori-00ff"), "work/00ff");
        assert_eq!(
            worktree_branch("Corregir prefijo de branches automáticas", "nori-deadbeef"),
            "work/corregir-prefijo-de-branches-automaticas-deadbeef"
        );

        let mh_id = worktree_branch("Fix bug", "mh");
        assert!(mh_id.starts_with("work/fix-bug-"), "{mh_id}");
        assert!(!mh_id.contains("mh"), "{mh_id}");
        assert!(!mh_id.contains("mango-harness"), "{mh_id}");

        let joined_id = worktree_branch("mango", "mango-harness");
        assert!(joined_id.starts_with("work/mango-"), "{joined_id}");
        assert!(!joined_id.contains("mango-harness"), "{joined_id}");
        assert!(!joined_id.contains("mh"), "{joined_id}");

        let underscore_id = worktree_branch("Fix bug", "nori-mango_harness");
        assert!(
            underscore_id.starts_with("work/fix-bug-"),
            "{underscore_id}"
        );
        assert!(!underscore_id.contains("mango-harness"), "{underscore_id}");
        assert!(!underscore_id.contains("mh"), "{underscore_id}");

        let boundary = format!("{} mango-harness", "a".repeat(35));
        let boundary_branch = worktree_branch(&boundary, "nori-1234");
        assert!(
            !boundary_branch.contains("mango-harness"),
            "{boundary_branch}"
        );
        assert!(!boundary_branch.contains("mh"), "{boundary_branch}");
        assert!(boundary_branch.starts_with("work/"), "{boundary_branch}");
    }
}
