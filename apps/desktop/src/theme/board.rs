use std::sync::LazyLock;

use rune::{Color, Shadow, oklch, oklch_wide};

#[derive(Clone, Copy, Debug)]
pub enum Shade {
    Oklch(f32, f32, f32),
    Srgb(u32),
}

impl From<Shade> for Color {
    fn from(shade: Shade) -> Self {
        match shade {
            Shade::Oklch(l, c, h) => oklch(l, c, h),
            Shade::Srgb(hex) => Color::srgb(hex),
        }
    }
}

macro_rules! palette {
    ($($name:ident = $shade:expr;)*) => {
        $(pub const $name: Shade = $shade;)*
    };
}

pub mod palette {
    use super::Shade;

    palette! {
        BLUE_50 = Shade::Oklch(0.97, 0.014, 254.604);
        BLUE_100 = Shade::Oklch(0.932, 0.032, 255.585);
        BLUE_200 = Shade::Oklch(0.882, 0.059, 254.128);
        BLUE_300 = Shade::Oklch(0.809, 0.105, 251.813);
        BLUE_400 = Shade::Srgb(0x3392ff);
        BLUE_500 = Shade::Oklch(0.623, 0.214, 259.815);
        BLUE_600 = Shade::Oklch(0.546, 0.245, 262.881);
        BLUE_700 = Shade::Oklch(0.488, 0.243, 264.376);
        BLUE_800 = Shade::Oklch(0.424, 0.199, 265.638);
        BLUE_900 = Shade::Oklch(0.379, 0.146, 265.522);
        BLUE_950 = Shade::Oklch(0.282, 0.091, 267.935);
        GREEN_500 = Shade::Oklch(0.723, 0.219, 149.579);
        LIME_100 = Shade::Oklch(0.967, 0.067, 122.328);
        LIME_200 = Shade::Oklch(0.938, 0.127, 124.321);
        LIME_300 = Shade::Oklch(0.897, 0.196, 126.665);
        LIME_500 = Shade::Oklch(0.768, 0.233, 130.85);
        LIME_600 = Shade::Oklch(0.648, 0.2, 131.684);
        LIME_800 = Shade::Oklch(0.453, 0.124, 130.933);
        LIME_950 = Shade::Oklch(0.274, 0.072, 132.109);
        NEUTRAL_50 = Shade::Oklch(0.985, 0.0, 0.0);
        NEUTRAL_100 = Shade::Srgb(0xf7f7f7);
        NEUTRAL_200 = Shade::Srgb(0xebebeb);
        NEUTRAL_300 = Shade::Oklch(0.87, 0.0, 0.0);
        NEUTRAL_400 = Shade::Oklch(0.708, 0.0, 0.0);
        NEUTRAL_500 = Shade::Oklch(0.556, 0.0, 0.0);
        NEUTRAL_600 = Shade::Oklch(0.439, 0.0, 0.0);
        NEUTRAL_700 = Shade::Oklch(0.371, 0.0, 0.0);
        NEUTRAL_800 = Shade::Oklch(0.269, 0.0, 0.0);
        NEUTRAL_900 = Shade::Oklch(0.205, 0.0, 0.0);
        NEUTRAL_925 = Shade::Srgb(0x121212);
        NEUTRAL_950 = Shade::Oklch(0.145, 0.0, 0.0);
        RED_100 = Shade::Oklch(0.936, 0.032, 17.717);
        RED_200 = Shade::Oklch(0.885, 0.062, 18.334);
        RED_300 = Shade::Oklch(0.808, 0.114, 19.571);
        RED_400 = Shade::Oklch(0.704, 0.191, 22.216);
        RED_500 = Shade::Oklch(0.637, 0.237, 25.331);
        RED_600 = Shade::Oklch(0.577, 0.245, 27.325);
        RED_700 = Shade::Oklch(0.505, 0.213, 27.518);
        RED_900 = Shade::Oklch(0.396, 0.141, 25.723);
        RED_950 = Shade::Oklch(0.258, 0.092, 26.042);
        ROSE_100 = Shade::Oklch(0.941, 0.03, 12.58);
        ROSE_200 = Shade::Oklch(0.892, 0.058, 10.001);
        ROSE_300 = Shade::Oklch(0.81, 0.117, 11.638);
        ROSE_500 = Shade::Oklch(0.645, 0.246, 16.439);
        ROSE_600 = Shade::Oklch(0.586, 0.253, 17.585);
        ROSE_800 = Shade::Oklch(0.455, 0.188, 13.697);
        ROSE_950 = Shade::Oklch(0.271, 0.105, 12.094);
        YELLOW_200 = Shade::Oklch(0.945, 0.129, 101.54);
        YELLOW_500 = Shade::Oklch(0.795, 0.184, 86.047);
        YELLOW_800 = Shade::Oklch(0.476, 0.114, 61.907);
        YELLOW_950 = Shade::Oklch(0.286, 0.066, 53.813);
        ZINC_800 = Shade::Srgb(0x27272a);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gradient {
    pub top: Color,
    pub bottom: Color,
}

#[derive(Clone, Copy, Debug)]
pub struct ButtonGradient {
    pub default: Gradient,
    pub hover: Gradient,
    pub active: Gradient,
    pub disabled: Gradient,
}

macro_rules! board {
    ($($name:ident = $light:expr, $dark:expr;)*) => {
        #[derive(Debug)]
        pub struct Board {
            $(pub $name: Color,)*
            pub button_primary: ButtonGradient,
            pub button_danger: ButtonGradient,
            pub shadow_2xs: [Shadow; 1],
            pub shadow_xs: [Shadow; 1],
            pub shadow_card: [Shadow; 1],
            pub shadow_sidebar: [Shadow; 3],
            pub shadow_dropdown: [Shadow; 2],
            pub shadow_checkbox_selected: [Shadow; 2],
        }

        impl Board {
            fn new(dark: bool) -> Self {
                use palette::*;
                let black = |light: f32, dusk: f32| Color::BLACK.alpha(if dark { dusk } else { light });
                Self {
                    $($name: if dark { Color::from($dark) } else { Color::from($light) },)*
                    button_primary: ButtonGradient {
                        default: gradient(BLUE_500, BLUE_600),
                        hover: gradient(BLUE_400, BLUE_500),
                        active: gradient(BLUE_600, BLUE_700),
                        disabled: if dark {
                            gradient(NEUTRAL_700, NEUTRAL_800)
                        } else {
                            gradient(NEUTRAL_200, NEUTRAL_300)
                        },
                    },
                    button_danger: ButtonGradient {
                        default: gradient(RED_500, RED_600),
                        hover: gradient(RED_400, RED_500),
                        active: gradient(RED_600, RED_700),
                        disabled: if dark {
                            gradient(RED_900, RED_950)
                        } else {
                            gradient(RED_100, RED_200)
                        },
                    },
                    shadow_2xs: [drop(1.0, 0.0, black(0.05, 0.16))],
                    shadow_xs: [drop(1.0, 2.0, black(0.05, 0.18))],
                    shadow_card: [drop(1.0, 1.0, black(0.05, 0.14))],
                    shadow_sidebar: [
                        drop(1.0, 0.0, black(0.0196, 0.10)),
                        drop(1.0, 12.0, black(0.0588, 0.16)),
                        drop(0.0, 1.0, black(0.3216, 0.42)),
                    ],
                    shadow_dropdown: [
                        drop(1.0, 1.0, black(0.04, 0.14)),
                        drop(4.0, 4.0, black(0.02, 0.1)),
                    ],
                    shadow_checkbox_selected: [
                        Shadow {
                            y: 2.0,
                            color: Color::WHITE.alpha(0.25),
                            inset: true,
                            ..Shadow::default()
                        },
                        Shadow {
                            spread: 1.0,
                            color: BLUE_500.into(),
                            inset: true,
                            ..Shadow::default()
                        },
                    ],
                }
            }
        }
    };
}

board! {
    accent_50 = BLUE_50, BLUE_50;
    accent_100 = BLUE_100, BLUE_100;
    accent_200 = BLUE_200, BLUE_200;
    accent_300 = BLUE_300, BLUE_300;
    accent_400 = BLUE_400, BLUE_400;
    accent_500 = BLUE_500, BLUE_500;
    accent_600 = BLUE_600, BLUE_600;
    accent_700 = BLUE_700, BLUE_700;
    accent_800 = BLUE_800, BLUE_800;
    accent_900 = BLUE_900, BLUE_900;
    accent_950 = BLUE_950, BLUE_950;
    foreground_icon_primary = NEUTRAL_950, NEUTRAL_50;
    foreground_icon_secondary = NEUTRAL_500, NEUTRAL_500;
    foreground_icon_tertiary = NEUTRAL_400, NEUTRAL_600;
    foreground_icon_quaternary = NEUTRAL_300, NEUTRAL_700;
    foreground_icon_error = RED_600, RED_400;
    foreground_disabled_danger = RED_300, RED_400;
    input_disabled_foreground = NEUTRAL_300, NEUTRAL_600;
    button_primary_disabled_foreground = NEUTRAL_400, NEUTRAL_500;
    text_primary = NEUTRAL_950, NEUTRAL_50;
    text_secondary = NEUTRAL_500, NEUTRAL_500;
    text_tertiary = NEUTRAL_400, NEUTRAL_600;
    text_disabled = NEUTRAL_300, NEUTRAL_800;
    text_placeholder = NEUTRAL_400, NEUTRAL_400;
    text_error_primary = RED_500, RED_400;
    text_destructive = mix_srgb(RED_700, 0.80, NEUTRAL_600), mix_srgb(RED_500, 0.80, NEUTRAL_500);
    input_disabled_text = NEUTRAL_300, alpha(NEUTRAL_500, 0.4);
    text_white = Color::WHITE, Color::WHITE;
    background_full = Color::WHITE, NEUTRAL_925;
    background_primary_default = Color::WHITE, NEUTRAL_800;
    background_inner_default = Color::WHITE, alpha(NEUTRAL_800, 0.6);
    background_primary_hover = NEUTRAL_100, alpha(NEUTRAL_700, 0.6);
    background_primary_active = NEUTRAL_200, NEUTRAL_800;
    background_primary_disabled = NEUTRAL_100, NEUTRAL_800;
    input_disabled_background = NEUTRAL_100, alpha(NEUTRAL_800, 0.3);
    background_secondary_default = NEUTRAL_100, NEUTRAL_900;
    background_secondary_hover = NEUTRAL_200, NEUTRAL_800;
    background_tertiary_default = NEUTRAL_200, NEUTRAL_800;
    background_tertiary_hover = NEUTRAL_300, NEUTRAL_700;
    background_tertiary_error = RED_100, alpha(RED_950, 0.6);
    background_quaternary_hover = NEUTRAL_400, NEUTRAL_600;
    border_button_default = NEUTRAL_200, NEUTRAL_700;
    border_button_hover = NEUTRAL_300, NEUTRAL_500;
    border_button_active = NEUTRAL_400, NEUTRAL_600;
    border_button_white = Color::WHITE, ZINC_800;
    border_checkbox_default = NEUTRAL_300, NEUTRAL_700;
    border_checkbox_hover = NEUTRAL_400, NEUTRAL_500;
    separator_border = NEUTRAL_200, NEUTRAL_800;
    separator_border_strong = NEUTRAL_200, alpha(NEUTRAL_700, 0.6);
    border_focus_ring = BLUE_500, BLUE_500;
    control_indicator_background = Color::WHITE, Color::WHITE;
    control_indicator_background_subtle = NEUTRAL_100, NEUTRAL_100;
    switch_off_chip_start = Color::WHITE, NEUTRAL_800;
    switch_off_chip_end = NEUTRAL_100, NEUTRAL_800;
    switch_on_chip_start = mix_oklab(BLUE_500, 0.63, BLUE_600), mix_oklab(BLUE_500, 0.63, BLUE_600);
    switch_on_chip_end = mix_oklab(BLUE_600, 0.16, BLUE_700), mix_oklab(BLUE_600, 0.16, BLUE_700);
    segmented_control_background = NEUTRAL_100, NEUTRAL_925;
    segmented_control_selected_background = Color::WHITE, NEUTRAL_800;
    ai_chat_composer_add_background = NEUTRAL_100, NEUTRAL_700;
    ai_chat_composer_add_hover_background = NEUTRAL_200, NEUTRAL_600;
    composer_panel_tab_background = NEUTRAL_200, alpha(NEUTRAL_700, 0.5);
    composer_panel_add_background = NEUTRAL_200, NEUTRAL_700;
    composer_panel_add_hover_background = NEUTRAL_300, NEUTRAL_600;
    composer_panel_tile_border = NEUTRAL_200, alpha(Color::WHITE, 0.14);
    composer_panel_rail_background = NEUTRAL_100, alpha(NEUTRAL_900, 0.5);
    button_ghost_background = BLUE_100, BLUE_900;
    button_ghost_hover = BLUE_200, BLUE_800;
    button_ghost_active = BLUE_300, BLUE_700;
    button_ghost_disabled = BLUE_50, NEUTRAL_800;
    button_ghost_foreground = BLUE_700, BLUE_300;
    button_ghost_disabled_foreground = BLUE_300, NEUTRAL_600;
    dropdown_item_hover_background = NEUTRAL_100, alpha(NEUTRAL_700, 0.6);
    kbd_background = NEUTRAL_300, NEUTRAL_700;
    kbd_foreground = NEUTRAL_500, NEUTRAL_400;
    badge_neutral_background = NEUTRAL_200, NEUTRAL_800;
    tab_count_selected_background = BLUE_100, alpha(BLUE_800, 0.6);
    pill_tab_blue_selected_background = BLUE_50, alpha(BLUE_950, 0.6);
    pill_tab_blue_hover_background = NEUTRAL_100, NEUTRAL_800;
    date_range_background = BLUE_100, BLUE_950;
    date_range_edge_background = BLUE_300, BLUE_800;
    notification_information_background = BLUE_100, alpha(BLUE_800, 0.5);
    notification_information_foreground = BLUE_600, BLUE_300;
    notification_success_background = LIME_100, alpha(LIME_800, 0.5);
    notification_success_foreground = LIME_600, LIME_300;
    notification_error_background = ROSE_100, alpha(ROSE_800, 0.5);
    notification_error_foreground = ROSE_600, ROSE_300;
    status_lime_background = LIME_200, alpha(LIME_950, 0.6);
    status_lime_text = LIME_800, LIME_500;
    status_yellow_background = YELLOW_200, alpha(YELLOW_950, 0.6);
    status_yellow_text = YELLOW_800, YELLOW_500;
    status_rose_background = ROSE_200, alpha(ROSE_950, 0.6);
    status_rose_text = ROSE_800, ROSE_500;
    status_blue_background = BLUE_200, alpha(BLUE_950, 0.6);
    status_blue_text = BLUE_800, BLUE_300;
    status_dot_green = GREEN_500, GREEN_500;
    status_dot_yellow = YELLOW_500, YELLOW_500;
    status_dot_red = ROSE_500, ROSE_500;
    skeleton_sheen = alpha(Color::WHITE, 0.75), alpha(Color::WHITE, 0.075);
    text_error_placeholder = RED_400, RED_400;
    chart_track = NEUTRAL_200, NEUTRAL_800;
    chart_cursor = NEUTRAL_300, NEUTRAL_700;
    chart_6 = BLUE_400, BLUE_400;
}

static LIGHT: LazyLock<Board> = LazyLock::new(|| Board::new(false));
static DARK: LazyLock<Board> = LazyLock::new(|| Board::new(true));

pub fn board(dark: bool) -> &'static Board {
    if dark { &DARK } else { &LIGHT }
}

fn gradient(top: Shade, bottom: Shade) -> Gradient {
    Gradient {
        top: top.into(),
        bottom: bottom.into(),
    }
}

fn drop(y: f32, blur: f32, color: Color) -> Shadow {
    Shadow {
        y,
        blur,
        color,
        ..Shadow::default()
    }
}

fn alpha(color: impl Into<Color>, alpha: f32) -> Color {
    color.into().alpha(alpha)
}

fn unclamped(shade: Shade) -> Color {
    match shade {
        Shade::Oklch(l, c, h) => oklch_wide(l, c, h),
        Shade::Srgb(hex) => Color::srgb(hex),
    }
}

fn mix_srgb(first: Shade, share: f32, second: Shade) -> Color {
    let first = unclamped(first).premul_srgb(1.0);
    let second = unclamped(second).premul_srgb(1.0);
    let [r, g, b] = std::array::from_fn(|at| {
        ((first[at] * share + second[at] * (1.0 - share)) * 255.0).round() as u8
    });
    Color::srgb_u8(r, g, b)
}

fn mix_oklab(first: Shade, share: f32, second: Shade) -> Color {
    let (first, second) = (unclamped(first).to_oklab(), unclamped(second).to_oklab());
    Color::from_oklab(std::array::from_fn(|at| {
        first[at] * share + second[at] * (1.0 - share)
    }))
}
#[cfg(test)]
mod tests {
    use super::*;

    fn assert_color(name: &str, color: Color, rgba: u32) {
        let [r, g, b, _] = color.alpha(1.0).premul_srgb(1.0);
        let shown = [r, g, b, color.a].map(|c| c * 255.0);
        for (channel, wanted) in shown.into_iter().zip(rgba.to_be_bytes()) {
            assert!(
                (channel - f32::from(wanted)).abs() <= 1.0,
                "{name}: {shown:?} is not {rgba:08x}"
            );
        }
    }

    macro_rules! assert_board {
        ($($name:ident = $light:literal, $dark:literal;)*) => {
            $(
                assert_color(stringify!($name), board(false).$name, $light);
                assert_color(stringify!($name), board(true).$name, $dark);
            )*
        };
    }

    #[test]
    fn tokens_match_the_colors_a_browser_computes() {
        assert_board! {
            accent_400 = 0x3392ffff, 0x3392ffff;
            accent_500 = 0x2b7fffff, 0x2b7fffff;
            accent_600 = 0x155dfcff, 0x155dfcff;
            accent_900 = 0x1c398eff, 0x1c398eff;
            text_primary = 0x0a0a0aff, 0xfafafaff;
            text_secondary = 0x737373ff, 0x737373ff;
            text_tertiary = 0xa1a1a1ff, 0x525252ff;
            text_destructive = 0xab0416ff, 0xdf3a43ff;
            background_full = 0xffffffff, 0x121212ff;
            background_primary_default = 0xffffffff, 0x262626ff;
            background_primary_hover = 0xf7f7f7ff, 0x40404099;
            background_primary_active = 0xebebebff, 0x262626ff;
            background_tertiary_default = 0xebebebff, 0x262626ff;
            border_button_default = 0xebebebff, 0x404040ff;
            border_button_hover = 0xd4d4d4ff, 0x737373ff;
            border_button_active = 0xa1a1a1ff, 0x525252ff;
            border_button_white = 0xffffffff, 0x27272aff;
            button_ghost_background = 0xdbeafeff, 0x1c398eff;
            button_ghost_hover = 0xbedbffff, 0x193cb8ff;
            button_ghost_foreground = 0x1447e6ff, 0x8ec5ffff;
            switch_on_chip_start = 0x2273ffff, 0x2273ffff;
            switch_on_chip_end = 0x144be9ff, 0x144be9ff;
            notification_error_background = 0xffe4e6ff, 0xa5003680;
            status_lime_text = 0x3c6300ff, 0x7ccf00ff;
            status_dot_green = 0x00c950ff, 0x00c950ff;
            status_dot_yellow = 0xf0b100ff, 0xf0b100ff;
            status_dot_red = 0xff2056ff, 0xff2056ff;
            skeleton_sheen = 0xffffffbf, 0xffffff13;
        }
    }
}
