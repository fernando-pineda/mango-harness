use rune::{Color, El};

use super::dot;
use crate::theme::Tokens;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DotTone {
    Gray,
    Green,
    Yellow,
    Blue,
    Red,
}

impl DotTone {
    pub fn color(self, t: &Tokens) -> Color {
        match self {
            Self::Gray => t.board.background_quaternary_hover,
            Self::Green => t.board.status_dot_green,
            Self::Yellow => t.board.status_dot_yellow,
            Self::Blue => t.board.accent_500,
            Self::Red => t.board.status_dot_red,
        }
    }
}

pub fn status_dot(t: &Tokens, tone: DotTone) -> El {
    dot(tone.color(t), 6.0)
}
