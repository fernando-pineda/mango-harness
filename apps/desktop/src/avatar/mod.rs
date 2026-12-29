use std::cell::Cell;
use std::rc::Rc;

use mh_protocol::agents::AgentAvatar;
use mh_protocol::settings::Avatar;
use rune::{Color, El, LiveRev, canvas, canvas_with_live, icon};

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

#[derive(Clone, Default)]
pub struct AvatarLive {
    clock: Rc<Cell<f64>>,
    rev: LiveRev,
}

impl AvatarLive {
    pub fn set(&self, clock: f64) {
        self.clock.set(clock);
        self.rev.bump();
    }

    pub fn clock(&self) -> f64 {
        self.clock.get()
    }
}

pub fn chief(avatar: &Avatar, size: f32) -> El {
    chief_posed(avatar, size, AvatarPose::default())
}

pub fn chief_live(avatar: &Avatar, size: f32, live: &AvatarLive, animated: bool) -> El {
    if !animated {
        return chief(avatar, size);
    }
    let shape = FoldShape::from_id(&avatar.shape);
    let eyes = Eyes::from_id(&avatar.expression);
    let hex = resolve_hex(&avatar.color);
    let clock = Rc::clone(&live.clock);
    canvas_with_live(&live.rev, move |_, _, _| {
        let pose = AvatarPose::at(clock.get());
        fold::draw_fold_shape(shape, eyes, &hex, size, pose, true)
    })
    .size(size, size)
    .a11y_hidden()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotAvatarMode {
    Working,
    Sleeping,
}

pub const fn bot_avatar_mode(working: bool) -> BotAvatarMode {
    if working {
        BotAvatarMode::Working
    } else {
        BotAvatarMode::Sleeping
    }
}

pub fn bot_avatar_eyes(configured_expression: &str, mode: BotAvatarMode) -> Eyes {
    match mode {
        BotAvatarMode::Working => match Eyes::from_id(configured_expression) {
            Eyes::Sleepy => Eyes::Neutral,
            eyes => eyes,
        },
        BotAvatarMode::Sleeping => Eyes::Sleepy,
    }
}

pub fn bot_live(
    avatar: &Avatar,
    size: f32,
    live: &AvatarLive,
    working: bool,
    allow_animation: bool,
) -> El {
    let mode = bot_avatar_mode(working);
    let shape = FoldShape::from_id(&avatar.shape);
    let eyes = bot_avatar_eyes(&avatar.expression, mode);
    let hex = resolve_hex(&avatar.color);
    match mode {
        BotAvatarMode::Working if allow_animation => {
            let clock = Rc::clone(&live.clock);
            canvas_with_live(&live.rev, move |_, _, _| {
                let pose = AvatarPose::at(clock.get());
                fold::draw_fold_shape(shape, eyes, &hex, size, pose, true)
            })
            .size(size, size)
            .a11y_hidden()
        }
        BotAvatarMode::Working => {
            let art = fold::draw_fold_shape(shape, eyes, &hex, size, AvatarPose::default(), true);
            canvas(art).size(size, size).a11y_hidden()
        }
        BotAvatarMode::Sleeping => {
            let art = fold::draw_fold_shape(shape, eyes, &hex, size, AvatarPose::sleeping(), true);
            canvas(art).size(size, size).a11y_hidden()
        }
    }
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

fn deployed_profile_avatar(
    agent: &mh_protocol::agents::Agent,
    settings: &mh_protocol::settings::State,
) -> Option<Avatar> {
    if let Some(pid) = &agent.profile_id
        && let Some(profile) = settings.agents.iter().find(|p| &p.id == pid)
    {
        return Some(profile.avatar.clone());
    }
    if let Some(profile) = settings
        .agents
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(&agent.name))
    {
        return Some(profile.avatar.clone());
    }
    if FoldShape::ALL.iter().any(|s| s.id() == agent.avatar.shape) {
        return Some(Avatar {
            expression: "neutral".into(),
            shape: agent.avatar.shape.clone(),
            color: agent.avatar.color.clone(),
        });
    }
    None
}

pub fn deployed(
    agent: &mh_protocol::agents::Agent,
    settings: &mh_protocol::settings::State,
    size: f32,
) -> El {
    match deployed_profile_avatar(agent, settings) {
        Some(av) => chief(&av, size),
        None => self::agent(&agent.avatar, size),
    }
}

pub fn deployed_live(
    agent: &mh_protocol::agents::Agent,
    settings: &mh_protocol::settings::State,
    size: f32,
    live: &AvatarLive,
    animated: bool,
) -> El {
    match deployed_profile_avatar(agent, settings) {
        Some(av) => chief_live(&av, size, live, animated),
        None => self::agent(&agent.avatar, size),
    }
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
