use rune::{Cx, El, el};

use crate::app::AppState;

pub fn view(_s: &AppState, _agent: &str, width: f32, height: f32, _cx: &mut Cx<AppState>) -> El {
    el().size(width, height)
}
