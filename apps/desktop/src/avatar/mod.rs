use mh_protocol::agents::AgentAvatar;
use mh_protocol::settings::Avatar;
use rune::{Color, El, canvas, icon};

mod agents;
mod fold;
#[cfg(test)]
mod tests;
mod texts;

pub use agents::{AGENTS, Agent};
pub use fold::{
    AvatarPose, DEFAULT_HEX, Eyes, FoldShape, SWATCHES, hex_to_color, hex_to_hsb, hsb_to_color,
    hsb_to_hex, is_valid_hex, resolve_hex,
};

pub const RAINBOW: [(f32, u32); 7] = [
    (0.0, 0xf25959),
    (1.0 / 6.0, 0xf0e142),
    (2.0 / 6.0, 0x3bd974),
    (3.0 / 6.0, 0x38d9d9),
    (4.0 / 6.0, 0x6b89f2),
    (5.0 / 6.0, 0xe861e8),
    (1.0, 0xf25959),
];

pub const RAINBOW_ANGLE_DEG: f32 = 90.0;

pub fn chief(avatar: &Avatar, size: f32) -> El {
    chief_posed(avatar, size, AvatarPose::default())
}

pub fn chief_posed(avatar: &Avatar, size: f32, pose: AvatarPose) -> El {
    let shape = FoldShape::from_id(&avatar.shape);
    let eyes = Eyes::from_id(&avatar.expression);
    let hex = resolve_hex(&avatar.color);
    let art = fold::draw_fold_shape(shape, eyes, &hex, size, pose, true);
    canvas(art).size(size, size).a11y_hidden()
}

pub fn silhouette(shape: FoldShape, hex: &str, size: f32) -> El {
    let art = fold::draw_fold_shape(
        shape,
        Eyes::Neutral,
        hex,
        size,
        AvatarPose::default(),
        false,
    );
    canvas(art).size(size, size).a11y_hidden()
}

pub fn chip_face(eyes: Eyes, hex: &str, size: f32) -> El {
    let art = fold::draw_chip_face(eyes, hex);
    canvas(art).size(size, size).a11y_hidden()
}

pub fn agent(avatar: &AgentAvatar, size: f32) -> El {
    icon(&agent_of(avatar).art, size).a11y_hidden()
}

pub fn deployed(
    agent: &mh_protocol::agents::Agent,
    settings: &mh_protocol::settings::State,
    size: f32,
) -> El {
    if let Some(pid) = &agent.profile_id
        && let Some(profile) = settings.agents.iter().find(|p| &p.id == pid)
    {
        return chief(&profile.avatar, size);
    }
    if FoldShape::ALL.iter().any(|s| s.id() == agent.avatar.shape) {
        let av = Avatar {
            expression: "neutral".into(),
            shape: agent.avatar.shape.clone(),
            color: agent.avatar.color.clone(),
        };
        return chief(&av, size);
    }
    self::agent(&agent.avatar, size)
}

pub fn rainbow_fill(target: El) -> El {
    target.conic_gradient(
        [0.5, 0.5],
        RAINBOW_ANGLE_DEG.to_radians(),
        RAINBOW.map(|(at, hex)| (at, Color::srgb(hex))),
    )
}

pub fn is_preset_hex(hex: &str) -> bool {
    let low = resolve_hex(hex);
    SWATCHES.iter().any(|s| s.hex.eq_ignore_ascii_case(&low))
}

pub fn agent_of(avatar: &AgentAvatar) -> &'static Agent {
    AGENTS
        .iter()
        .find(|a| a.id == avatar.shape)
        .unwrap_or(&AGENTS[0])
}
