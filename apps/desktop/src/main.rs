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

use rune::{App, AppSpec, Titlebar};

const WINDOW: (f32, f32) = (1440.0, 900.0);

const FAMILIES: (&str, &str) = ("Geist", "\"Geist Mono\"");
const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/Geist-Regular.ttf"),
    include_bytes!("../assets/fonts/Geist-Medium.ttf"),
    include_bytes!("../assets/fonts/Geist-SemiBold.ttf"),
    include_bytes!("../assets/fonts/GeistMono-Regular.ttf"),
    include_bytes!("../assets/fonts/GeistMono-Medium.ttf"),
    include_bytes!("../assets/fonts/GeistMono-SemiBold.ttf"),
];

fn spec(init: fn() -> app::AppState) -> AppSpec<app::AppState> {
    AppSpec {
        scenes: scenes::SCENES,
        fonts: FONTS,
        families: FAMILIES,
        min_size: Some((980.0, 640.0)),
        setup: Some(app::setup),
        poll: Some(app::poll),
        ..AppSpec::new("Mango Harness", WINDOW, init, app::view)
    }
}

fn app(init: fn() -> app::AppState) -> App<app::AppState> {
    App::new(spec(init))
        .on_focus(app::focus_changed)
        .on_visibility(app::visibility_changed)
}

#[cfg(test)]
fn app_with(state: app::AppState) -> App<app::AppState> {
    app(app::AppState::demo).with_state(state)
}

fn main() {
    let init = if std::env::args().any(|arg| arg == "--demo") {
        app::AppState::demo
    } else {
        app::AppState::live
    };
    app(init)
        .titlebar(
            Titlebar::new(theme::TOPBAR_H)
                .traffic_lights(20.0, 20.0)
                .controls(cfg!(target_os = "macos"))
                .own_frame(true),
        )
        .run();
}
