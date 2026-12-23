#![allow(dead_code)]

mod app;
mod avatar;
mod journeys;
mod keep_awake;
mod live;
mod panel;
mod scenes;
mod settings;
mod shell;
mod theme;
mod ui;

use mh_i18n::Lang;
use rune::{App, AppSpec, Titlebar, Tx};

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
        on_key: Some(shell::command_palette::on_key_preview),
        ..AppSpec::new("Mango Harness", WINDOW, init, app::view)
    }
}

fn app(init: fn() -> app::AppState) -> App<app::AppState> {
    App::new(spec(init))
        .app_id("mango-harness")
        .on_focus(app::focus_changed)
        .on_visibility(app::visibility_changed)
        .on_quit(quit)
}

fn quit(s: &mut app::AppState, tx: &mut Tx) {
    shell::keep_draft(s, tx);
    s.keep_awake.shutdown();
}

#[cfg(test)]
fn app_with(state: app::AppState) -> App<app::AppState> {
    app(app::AppState::demo).with_state(state)
}

fn demo() -> app::AppState {
    app::AppState::demo_in(language(rune::extra_args()))
}

fn language(args: &[String]) -> Lang {
    let mut args = args.iter().skip_while(|arg| *arg != "--lang");
    let code = args.nth(1).map_or("", String::as_str);
    Lang::from_code(code)
}

fn main() {
    let init = if std::env::args().any(|arg| arg == "--demo") {
        demo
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_is_in_english_unless_another_language_is_asked() {
        let chosen =
            |args: &[&str]| language(&args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>());
        assert_eq!(chosen(&["--demo", "--lang", "es"]), Lang::Es);
        for args in [&["--demo"][..], &["--lang"], &["--lang", "fr"], &["es"]] {
            assert_eq!(chosen(args), Lang::En, "{args:?}");
        }
    }

    #[test]
    fn desktop_enables_headless_tooling_for_release_builds() {
        let manifest = include_str!("../Cargo.toml");
        let rune = manifest
            .lines()
            .find(|line| line.trim_start().starts_with("rune ="))
            .expect("rune dependency in apps/desktop/Cargo.toml");
        assert!(
            rune.contains("\"tooling\""),
            "apps/desktop/Cargo.toml must enable rune's tooling feature so release builds handle --snap and --list-scenes headlessly"
        );
    }
}
