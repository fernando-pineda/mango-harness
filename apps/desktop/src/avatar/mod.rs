use mh_protocol::agents::AgentAvatar;
use mh_protocol::settings::Avatar;
use rune::{Color, El, Icon, el, icon};

mod agents;
mod parts;
#[cfg(test)]
mod tests;
mod texts;

pub use agents::{AGENTS, Agent};
pub use parts::{COLORS, EXPRESSIONS, Expression, Paint, SHAPES, Silhouette};

const INK: u32 = 0x161616;

pub const RAINBOW: [(f32, u32); 7] = [
    (0.0, 0x8fa8f0),
    (1.0 / 6.0, 0xb3a2ee),
    (2.0 / 6.0, 0xe9a3cf),
    (3.0 / 6.0, 0xf2c68e),
    (4.0 / 6.0, 0xd7e8a3),
    (5.0 / 6.0, 0xa8dcd7),
    (1.0, 0x8fa8f0),
];

pub const RAINBOW_ANGLE_DEG: f32 = 210.0;

pub fn chief(avatar: &Avatar, size: f32) -> El {
    silhouette(shape_of(avatar), color_of(avatar), size).child(layer(
        &expression_of(avatar).face,
        Color::srgb(INK),
        size,
    ))
}

pub fn agent(avatar: &AgentAvatar, size: f32) -> El {
    icon(&agent_of(avatar).art, size).a11y_hidden()
}

pub fn silhouette(shape: &'static Silhouette, paint: &'static Paint, size: f32) -> El {
    let front = if paint.rainbow {
        &shape.rainbow
    } else {
        &shape.front
    };
    el().size(size, size)
        .a11y_hidden()
        .child(layer(&shape.side, Color::srgb(paint.edge), size))
        .child(layer(front, Color::srgb(paint.base), size))
}

pub fn chip_face(expression: &'static Expression, size: f32) -> El {
    icon(&expression.chip, size)
        .color(Color::srgb(INK))
        .a11y_hidden()
}

pub fn fill(paint: &Paint, target: El) -> El {
    if paint.rainbow {
        target.conic_gradient(
            [0.5, 0.5],
            RAINBOW_ANGLE_DEG.to_radians(),
            RAINBOW.map(|(at, hex)| (at, Color::srgb(hex))),
        )
    } else {
        target.fill(Color::srgb(paint.base))
    }
}

pub fn shape_of(avatar: &Avatar) -> &'static Silhouette {
    SHAPES
        .iter()
        .find(|s| s.id == avatar.shape)
        .unwrap_or(&SHAPES[parts::BEAN])
}

pub fn color_of(avatar: &Avatar) -> &'static Paint {
    COLORS
        .iter()
        .find(|c| c.id == avatar.color)
        .unwrap_or(&COLORS[parts::DURAZNO])
}

pub fn expression_of(avatar: &Avatar) -> &'static Expression {
    EXPRESSIONS
        .iter()
        .find(|e| e.id == avatar.expression)
        .unwrap_or(&EXPRESSIONS[parts::NEUTRAL])
}

pub fn agent_of(avatar: &AgentAvatar) -> &'static Agent {
    AGENTS
        .iter()
        .find(|a| a.id == avatar.shape)
        .unwrap_or(&AGENTS[0])
}

fn layer(art: &'static Icon, color: Color, size: f32) -> El {
    icon(art, size).absolute(0.0, 0.0).color(color)
}
