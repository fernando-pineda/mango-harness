use rune::{Cx, El, el};

use crate::app::AppState;

#[derive(Default)]
pub struct JourneysState {}

pub fn view(_s: &AppState, _cx: &mut Cx<AppState>) -> El {
    el()
}

pub mod scenes {
    use crate::app::AppState;

    pub fn journeys_list(_s: &mut AppState) {}
    pub fn journey_viewer(_s: &mut AppState) {}
}
