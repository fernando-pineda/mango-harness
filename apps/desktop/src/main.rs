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

#[cfg(target_os = "macos")]
const FAMILIES: (&str, &str) = ("system-ui", "ui-monospace");
#[cfg(not(target_os = "macos"))]
const FAMILIES: (&str, &str) = (
    "\"Segoe UI\", \"Liberation Sans\", Arial, sans-serif",
    "\"JetBrains Mono\", \"Cascadia Code\", \"Noto Sans Mono\", \"DejaVu Sans Mono\", monospace",
);

fn spec() -> AppSpec<app::AppState> {
    AppSpec {
        scenes: scenes::SCENES,
        families: FAMILIES,
        min_size: Some((980.0, 640.0)),
        setup: Some(app::setup),
        poll: Some(app::poll),
        ..AppSpec::new("Mango Harness", WINDOW, app::AppState::demo, app::view)
    }
}

fn main() {
    App::new(spec())
        .titlebar(
            Titlebar::new(theme::TOPBAR_H)
                .traffic_lights(20.0, 20.0)
                .controls(cfg!(target_os = "macos"))
                .own_frame(true),
        )
        .run();
}
