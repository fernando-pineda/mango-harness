#![allow(dead_code)]

mod app;
mod avatar;
mod journeys;
mod live;
mod panel;
mod scenes;
mod settings;
mod shell;
mod theme;
mod ui;

use rune::AppSpec;

fn main() {
    rune::run(AppSpec::<app::AppState> {
        scenes: scenes::SCENES,
        ..AppSpec::new(
            "Mango Harness",
            (1440.0, 900.0),
            app::AppState::demo,
            app::view,
        )
    });
}
