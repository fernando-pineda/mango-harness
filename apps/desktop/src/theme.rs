use mh_i18n::Lang;
use rune::Color;

mod board;

pub use board::{Board, ButtonGradient, Gradient};

#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    pub lang: Lang,
    pub font_zoom_pct: u16,
    pub board: &'static Board,
    pub canvas: Color,
    pub panel: Color,
    pub sheet: Color,
    pub rail: Color,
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
    pub green_ring: Color,
    pub orange_spinner: Color,
    pub blue: Color,
    pub amber: Color,
    pub red: Color,
    pub blue_btn: Color,
    pub blue_btn_text: Color,
    pub hover: Color,
    pub selected: Color,
    pub search_bg: Color,
    pub chip: Color,
    pub chip_text: Color,
    pub browser_bg: Color,
    pub browser_ink: Color,
    pub guide: Color,
    pub ring_track: Color,
    pub ring_fill: Color,
    pub done_fill: Color,
    pub done_ink: Color,
    pub pending_stroke: Color,
    pub min_bg: Color,
    pub min_ink: Color,
    pub drawer: Color,
    pub drawer_code: Color,
    pub diff_add_bg: Color,
    pub diff_del_bg: Color,
    pub provider_anthropic: Color,
    pub provider_google: Color,
    pub provider_openai: Color,
    pub provider_opencode: Color,
    pub provider_zcode: Color,
    pub focus_ring: Color,
    pub empty_paper: Color,
    pub empty_edge: Color,
    pub empty_ink: Color,
    pub traffic_red: Color,
    pub traffic_yellow: Color,
    pub traffic_green: Color,
}

impl Tokens {
    pub fn provider(&self, id: &str) -> Color {
        match id.trim().to_ascii_lowercase().as_str() {
            "anthropic" => self.provider_anthropic,
            "google" => self.provider_google,
            "openai" => self.provider_openai,
            "opencode" | "fireworks" => self.provider_opencode,
            "zcode" => self.provider_zcode,
            _ => self.text_3,
        }
    }
}

pub const TOPBAR_H: f32 = 52.0;
pub const CHROME_H: f32 = 36.0;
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
            font_zoom_pct: crate::zoom::DEFAULT_PCT,
            board,
            canvas: rgb(0x121213),
            panel: rgb(0x1a1a1c),
            sheet: rgb(0x1a1a1c),
            rail: rgb(0x161618),
            line: rgb(0x2a2a2a),
            line_soft: white(0.065),
            line_strong: rgb(0x303030),
            composer: rgb(0x232323),
            composer_border: rgb(0x323232),
            text: rgb(0xf2f2f4),
            text_2: rgb(0xb4b4bc),
            text_3: rgb(0x83838d),
            muted: rgb(0x888888),
            bubble: rgb(0x232326),
            green: rgb(0x5aa776),
            green_ring: rgb(0x22c55e),
            orange_spinner: rgb(0xf97316),
            blue: rgb(0x4a90e2),
            amber: rgb(0xd4a054),
            red: rgb(0xd96b6b),
            blue_btn: rgb(0x4a90e2),
            blue_btn_text: rgb(0xffffff),
            hover: white(0.045),
            selected: white(0.055),
            search_bg: white(0.038),
            chip: white(0.06),
            chip_text: rgb(0xa8a8b2),
            browser_bg: rgb(0x4a90e2).alpha(0.14),
            browser_ink: rgb(0x8dc0ff),
            guide: white(0.13),
            ring_track: white(0.12),
            ring_fill: white(0.72),
            done_fill: white(0.11),
            done_ink: rgb(0xc7c7cf),
            pending_stroke: white(0.20),
            min_bg: white(0.075),
            min_ink: rgb(0xa1a1aa),
            drawer: rgb(0x1a1a1c),
            drawer_code: rgb(0x191919),
            diff_add_bg: rgb(0x5aa776).alpha(0.12),
            diff_del_bg: rgb(0xd96b6b).alpha(0.11),
            provider_anthropic: rgb(0xd97757),
            provider_google: rgb(0x4285f4),
            provider_openai: rgb(0x10a37f),
            provider_opencode: rgb(0xe5e5e5),
            provider_zcode: rgb(0x6366f1),
            focus_ring: white(0.035),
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
            font_zoom_pct: crate::zoom::DEFAULT_PCT,
            board,
            canvas: rgb(0xf5f5f7),
            panel: rgb(0xffffff),
            sheet: rgb(0xffffff),
            rail: rgb(0xf0f0f2),
            line: rgb(0xe5e5e5),
            line_soft: ink(0.07),
            line_strong: rgb(0xdadade),
            composer: rgb(0xf4f4f5),
            composer_border: rgb(0xe2e2e4),
            text: rgb(0x111113),
            text_2: rgb(0x4a4a52),
            text_3: rgb(0x71717a),
            muted: rgb(0x6e6e73),
            bubble: rgb(0xeaeaed),
            green: rgb(0x3f8f5f),
            green_ring: rgb(0x16a34a),
            orange_spinner: rgb(0xea580c),
            blue: rgb(0x3578c9),
            amber: rgb(0xb17d2c),
            red: rgb(0xc55252),
            blue_btn: rgb(0x3578c9),
            blue_btn_text: rgb(0xffffff),
            hover: ink(0.038),
            selected: ink(0.048),
            search_bg: rgb(0xeeeef0),
            chip: ink(0.045),
            chip_text: rgb(0x595962),
            browser_bg: rgb(0x3578c9).alpha(0.10),
            browser_ink: rgb(0x2563eb),
            guide: ink(0.14),
            ring_track: ink(0.11),
            ring_fill: rgb(0x34343a),
            done_fill: ink(0.085),
            done_ink: rgb(0x3f3f46),
            pending_stroke: ink(0.22),
            min_bg: ink(0.06),
            min_ink: rgb(0x52525b),
            drawer: rgb(0xffffff),
            drawer_code: rgb(0xf5f5f6),
            diff_add_bg: rgb(0x3f8f5f).alpha(0.1),
            diff_del_bg: rgb(0xc55252).alpha(0.085),
            provider_anthropic: rgb(0xd97757),
            provider_google: rgb(0x4285f4),
            provider_openai: rgb(0x10a37f),
            provider_opencode: rgb(0x211e1e),
            provider_zcode: rgb(0x4f46e5),
            focus_ring: ink(0.035),
            empty_paper: rgb(0xe8e8eb),
            empty_edge: rgb(0xd5d5da),
            empty_ink: rgb(0x8c8c93),
            traffic_red: rgb(0xed6a5e),
            traffic_yellow: rgb(0xf4bf4f),
            traffic_green: rgb(0x61c554),
        }
    }
}
