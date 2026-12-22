use mh_i18n::Lang;
use rune::Color;

mod board;

pub use board::{Board, ButtonGradient, Gradient};

#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    pub lang: Lang,
    pub board: &'static Board,
    pub canvas: Color,
    pub panel: Color,
    pub line: Color,
    pub line_soft: Color,
    pub line_strong: Color,
    pub composer: Color,
    pub composer_border: Color,
    pub text: Color,
    pub text_2: Color,
    pub text_3: Color,
    pub muted: Color,
    pub bubble: Color,
    pub green: Color,
    pub blue: Color,
    pub amber: Color,
    pub red: Color,
    pub green_btn: Color,
    pub green_btn_text: Color,
    pub blue_btn: Color,
    pub blue_btn_text: Color,
    pub hover: Color,
    pub selected: Color,
    pub search_bg: Color,
    pub chip: Color,
    pub chip_text: Color,
    pub menu: Color,
    pub menu_border: Color,
    pub drawer: Color,
    pub drawer_code: Color,
    pub scrim: Color,
    pub diff_add_bg: Color,
    pub diff_del_bg: Color,
    pub provider_anthropic: Color,
    pub provider_google: Color,
    pub provider_openai: Color,
    pub provider_fireworks: Color,
    pub focus_ring: Color,
    pub shadow: Color,
    pub shadow_soft: Color,
    pub shadow_contact: Color,
    pub empty_paper: Color,
    pub empty_edge: Color,
    pub empty_ink: Color,
    pub traffic_red: Color,
    pub traffic_yellow: Color,
    pub traffic_green: Color,
}

impl Tokens {
    pub fn provider(&self, id: &str) -> Color {
        match id {
            "anthropic" => self.provider_anthropic,
            "google" => self.provider_google,
            "openai" => self.provider_openai,
            "fireworks" => self.provider_fireworks,
            _ => self.text_3,
        }
    }
}

pub const TOPBAR_H: f32 = 52.0;
pub const ROW_H: f32 = 72.0;

fn rgb(hex: u32) -> Color {
    Color::srgb(hex)
}

fn white(a: f32) -> Color {
    Color::srgb(0xffffff).alpha(a)
}

fn ink(a: f32) -> Color {
    Color::srgb(0x171717).alpha(a)
}

pub fn tokens(dark: bool) -> Tokens {
    let board = board::board(dark);
    if dark {
        Tokens {
            lang: Lang::default(),
            board,
            canvas: rgb(0x1c1c1c),
            panel: rgb(0x181818),
            line: rgb(0x2a2a2a),
            line_soft: white(0.065),
            line_strong: rgb(0x303030),
            composer: rgb(0x232323),
            composer_border: rgb(0x323232),
            text: rgb(0xe4e4e4),
            text_2: rgb(0xb2b2b2),
            text_3: rgb(0x9c9c9c),
            muted: rgb(0x888888),
            bubble: rgb(0x262626),
            green: rgb(0x5aa776),
            blue: rgb(0x4a90e2),
            amber: rgb(0xd4a054),
            red: rgb(0xd96b6b),
            green_btn: rgb(0x5aa776),
            green_btn_text: rgb(0x0d1b13),
            blue_btn: rgb(0x4a90e2),
            blue_btn_text: rgb(0xffffff),
            hover: white(0.045),
            selected: rgb(0x222222),
            search_bg: white(0.038),
            chip: white(0.055),
            chip_text: rgb(0x9b9b9b),
            menu: rgb(0x202020),
            menu_border: rgb(0x303030),
            drawer: rgb(0x1e1e1e),
            drawer_code: rgb(0x191919),
            scrim: rgb(0x080808).alpha(0.5),
            diff_add_bg: rgb(0x5aa776).alpha(0.12),
            diff_del_bg: rgb(0xd96b6b).alpha(0.11),
            provider_anthropic: rgb(0xd7a074),
            provider_google: rgb(0x6ea8ea),
            provider_openai: rgb(0x6fbe9d),
            provider_fireworks: rgb(0xd98b8b),
            focus_ring: white(0.035),
            shadow: Color::BLACK.alpha(0.5),
            shadow_soft: Color::BLACK.alpha(0.32),
            shadow_contact: Color::BLACK.alpha(0.18),
            empty_paper: rgb(0x2a2a2a),
            empty_edge: rgb(0x363636),
            empty_ink: rgb(0x747474),
            traffic_red: rgb(0xed6a5e),
            traffic_yellow: rgb(0xf4bf4f),
            traffic_green: rgb(0x61c554),
        }
    } else {
        Tokens {
            lang: Lang::default(),
            board,
            canvas: rgb(0xffffff),
            panel: rgb(0xf6f6f7),
            line: rgb(0xe5e5e5),
            line_soft: ink(0.07),
            line_strong: rgb(0xdadade),
            composer: rgb(0xf4f4f5),
            composer_border: rgb(0xe2e2e4),
            text: rgb(0x171717),
            text_2: rgb(0x3f3f46),
            text_3: rgb(0x5d5d64),
            muted: rgb(0x6e6e73),
            bubble: rgb(0xf0f0f2),
            green: rgb(0x3f8f5f),
            blue: rgb(0x3578c9),
            amber: rgb(0xb17d2c),
            red: rgb(0xc55252),
            green_btn: rgb(0x347c52),
            green_btn_text: rgb(0xffffff),
            blue_btn: rgb(0x3578c9),
            blue_btn_text: rgb(0xffffff),
            hover: ink(0.042),
            selected: rgb(0xebebee),
            search_bg: rgb(0xeeeef0),
            chip: ink(0.055),
            chip_text: rgb(0x63636a),
            menu: rgb(0xffffff),
            menu_border: rgb(0xe1e1e4),
            drawer: rgb(0xfcfcfd),
            drawer_code: rgb(0xf5f5f6),
            scrim: ink(0.16),
            diff_add_bg: rgb(0x3f8f5f).alpha(0.1),
            diff_del_bg: rgb(0xc55252).alpha(0.085),
            provider_anthropic: rgb(0xbd834d),
            provider_google: rgb(0x3f7fca),
            provider_openai: rgb(0x3f8f6c),
            provider_fireworks: rgb(0xc06565),
            focus_ring: ink(0.035),
            shadow: rgb(0x141419).alpha(0.14),
            shadow_soft: rgb(0x141419).alpha(0.13),
            shadow_contact: rgb(0x141419).alpha(0.06),
            empty_paper: rgb(0xe8e8eb),
            empty_edge: rgb(0xd5d5da),
            empty_ink: rgb(0x8c8c93),
            traffic_red: rgb(0xed6a5e),
            traffic_yellow: rgb(0xf4bf4f),
            traffic_green: rgb(0x61c554),
        }
    }
}
