use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use mh_i18n::Text;
use rune::{Area, Color, FillRule, LineCap, Path, Shape};

use super::texts;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FoldShape {
    Slender,
    Pocket,
    Petal,
    Flower,
    Star,
    Heart,
    Cloud,
    Diamond,
    Shield,
}

impl FoldShape {
    pub const ALL: [Self; 9] = [
        Self::Slender,
        Self::Pocket,
        Self::Petal,
        Self::Flower,
        Self::Star,
        Self::Heart,
        Self::Cloud,
        Self::Diamond,
        Self::Shield,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Slender => "slender",
            Self::Pocket => "pocket",
            Self::Petal => "petal",
            Self::Flower => "flower",
            Self::Star => "star",
            Self::Heart => "heart",
            Self::Cloud => "cloud",
            Self::Diamond => "diamond",
            Self::Shield => "shield",
        }
    }

    pub const fn label(self) -> Text {
        match self {
            Self::Slender => texts::SLENDER,
            Self::Pocket => texts::POCKET,
            Self::Petal => texts::PETAL,
            Self::Flower => texts::FLOWER,
            Self::Star => texts::STAR,
            Self::Heart => texts::HEART,
            Self::Cloud => texts::CLOUD,
            Self::Diamond => texts::DIAMOND,
            Self::Shield => texts::SHIELD,
        }
    }

    pub fn match_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "slender" | "bean" => Some(Self::Slender),
            "pocket" | "squircle" => Some(Self::Pocket),
            "petal" | "pebble" => Some(Self::Petal),
            "flower" => Some(Self::Flower),
            "star" => Some(Self::Star),
            "heart" => Some(Self::Heart),
            "cloud" => Some(Self::Cloud),
            "diamond" | "diamante" => Some(Self::Diamond),
            "shield" | "escudo" => Some(Self::Shield),
            _ => None,
        }
    }

    pub fn from_id(id: &str) -> Self {
        Self::match_id(id).unwrap_or(Self::Slender)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&s| s == self).unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Eyes {
    Neutral,
    Happy,
    Angry,
    Thinking,
    Shook,
    Curious,
    Wink,
    Sleepy,
    Sad,
    Worried,
    Skeptical,
    Focused,
    Excited,
    Calm,
    Shy,
    Confused,
}

impl Eyes {
    pub const ALL: [Self; 16] = [
        Self::Neutral,
        Self::Happy,
        Self::Angry,
        Self::Thinking,
        Self::Shook,
        Self::Curious,
        Self::Wink,
        Self::Sleepy,
        Self::Sad,
        Self::Worried,
        Self::Skeptical,
        Self::Focused,
        Self::Excited,
        Self::Calm,
        Self::Shy,
        Self::Confused,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::Happy => "happy",
            Self::Angry => "angry",
            Self::Thinking => "thinking",
            Self::Shook => "shook",
            Self::Curious => "curious",
            Self::Wink => "wink",
            Self::Sleepy => "sleepy",
            Self::Sad => "sad",
            Self::Worried => "worried",
            Self::Skeptical => "skeptical",
            Self::Focused => "focused",
            Self::Excited => "excited",
            Self::Calm => "calm",
            Self::Shy => "shy",
            Self::Confused => "confused",
        }
    }

    pub const fn label(self) -> Text {
        match self {
            Self::Neutral => texts::NEUTRAL,
            Self::Happy => texts::HAPPY,
            Self::Angry => texts::ANGRY,
            Self::Thinking => texts::THINKING,
            Self::Shook => texts::SHOOK,
            Self::Curious => texts::CURIOUS,
            Self::Wink => texts::WINK,
            Self::Sleepy => texts::SLEEPY,
            Self::Sad => texts::SAD,
            Self::Worried => texts::WORRIED,
            Self::Skeptical => texts::SKEPTICAL,
            Self::Focused => texts::FOCUSED,
            Self::Excited => texts::EXCITED,
            Self::Calm => texts::CALM,
            Self::Shy => texts::SHY,
            Self::Confused => texts::CONFUSED,
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id.to_ascii_lowercase().as_str() {
            "neutral" => Self::Neutral,
            "happy" | "feliz" => Self::Happy,
            "angry" | "enojado" => Self::Angry,
            "thinking" | "dudoso" => Self::Thinking,
            "shook" | "sorprendido" => Self::Shook,
            "curious" | "curioso" => Self::Curious,
            "wink" | "guino" => Self::Wink,
            "sleepy" => Self::Sleepy,
            "sad" | "triste" => Self::Sad,
            "worried" | "preocupado" => Self::Worried,
            "skeptical" | "esceptico" | "sospecha" => Self::Skeptical,
            "focused" | "serio" => Self::Focused,
            "excited" => Self::Excited,
            "calm" | "calma" => Self::Calm,
            "shy" | "inclinado" => Self::Shy,
            "confused" | "confundido" => Self::Confused,
            _ => Self::Neutral,
        }
    }
}

pub struct Swatch {
    pub id: &'static str,
    pub label: Text,
    pub hex: &'static str,
}

// Exact Board UI paper palette (lightness 76%) matching Mango ADE avatar-model.ts.
pub const SWATCHES: [Swatch; 9] = [
    Swatch {
        id: "blue",
        label: texts::BLUE,
        hex: "#8fb3f5",
    },
    Swatch {
        id: "teal",
        label: texts::TEAL,
        hex: "#a3e0df",
    },
    Swatch {
        id: "violet",
        label: texts::VIOLET,
        hex: "#b494f0",
    },
    Swatch {
        id: "pink",
        label: texts::PINK,
        hex: "#f094d0",
    },
    Swatch {
        id: "red",
        label: texts::RED,
        hex: "#f29191",
    },
    Swatch {
        id: "orange",
        label: texts::ORANGE,
        hex: "#f8c48d",
    },
    Swatch {
        id: "cyan",
        label: texts::CYAN,
        hex: "#91dcf2",
    },
    Swatch {
        id: "lime",
        label: texts::LIME,
        hex: "#d4ed95",
    },
    Swatch {
        id: "green",
        label: texts::GREEN,
        hex: "#a2e2bc",
    },
];

pub const DEFAULT_HEX: &str = "#f8c48d";

pub fn resolve_hex(raw: &str) -> String {
    let trimmed = raw.trim();
    if is_valid_hex(trimmed) {
        return trimmed.to_ascii_lowercase();
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "azul" | "blue" => SWATCHES[0].hex.into(),
        "menta" | "teal" => SWATCHES[1].hex.into(),
        "lavanda" | "violet" | "custom" => SWATCHES[2].hex.into(),
        "rosa" | "pink" => SWATCHES[3].hex.into(),
        "coral" | "red" => SWATCHES[4].hex.into(),
        "durazno" | "orange" | "" => SWATCHES[5].hex.into(),
        "celeste" | "cyan" => SWATCHES[6].hex.into(),
        "lima" | "lime" => SWATCHES[7].hex.into(),
        "salvia" | "green" => SWATCHES[8].hex.into(),
        _ => DEFAULT_HEX.into(),
    }
}

pub fn is_valid_hex(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(u8::is_ascii_hexdigit)
}

pub fn hex_to_rgb(hex: &str) -> [f32; 3] {
    let resolved = resolve_hex(hex);
    let parse =
        |at: usize| u8::from_str_radix(&resolved[at..at + 2], 16).unwrap_or(0) as f32 / 255.0;
    [parse(1), parse(3), parse(5)]
}

fn srgb_f32(r: f32, g: f32, b: f32, a: f32) -> Color {
    Color::srgba_u8(
        (r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (b.clamp(0.0, 1.0) * 255.0).round() as u8,
        (a.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

pub fn hex_to_color(hex: &str) -> Color {
    let [r, g, b] = hex_to_rgb(hex);
    srgb_f32(r, g, b, 1.0)
}

pub fn hex_to_hsl(hex: &str) -> (f32, f32, f32) {
    let [r, g, b] = hex_to_rgb(hex);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let l = (max + min) * 0.5;
    let h = if delta <= 1e-6 {
        0.0
    } else if (max - r).abs() < 1e-6 {
        ((g - b) / delta).rem_euclid(6.0) * 60.0
    } else if (max - g).abs() < 1e-6 {
        ((b - r) / delta + 2.0) * 60.0
    } else {
        ((r - g) / delta + 4.0) * 60.0
    };
    let s = if delta <= 1e-6 {
        0.0
    } else {
        delta / (1.0 - (2.0 * l - 1.0).abs())
    };
    (h.rem_euclid(360.0), s * 100.0, l * 100.0)
}

pub fn hsl_to_color(h: f32, s_pct: f32, l_pct: f32, alpha: f32) -> Color {
    let h = h.rem_euclid(360.0);
    let s = (s_pct / 100.0).clamp(0.0, 1.0);
    let l = (l_pct / 100.0).clamp(0.0, 1.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = l - c * 0.5;
    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    srgb_f32(r1 + m, g1 + m, b1 + m, alpha)
}

pub fn hex_to_hsb(hex: &str) -> (f32, f32, f32) {
    let [r, g, b] = hex_to_rgb(hex);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let h = if delta <= 1e-6 {
        0.0
    } else if (max - r).abs() < 1e-6 {
        ((g - b) / delta).rem_euclid(6.0) * 60.0
    } else if (max - g).abs() < 1e-6 {
        ((b - r) / delta + 2.0) * 60.0
    } else {
        ((r - g) / delta + 4.0) * 60.0
    };
    let s = if max <= 1e-6 { 0.0 } else { delta / max };
    (h.rem_euclid(360.0), s, max)
}

pub fn hsb_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h = h.rem_euclid(360.0);
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    [
        (r1 + m).clamp(0.0, 1.0),
        (g1 + m).clamp(0.0, 1.0),
        (b1 + m).clamp(0.0, 1.0),
    ]
}

pub fn hsb_to_color(h: f32, s: f32, v: f32) -> Color {
    let [r, g, b] = hsb_to_rgb(h, s, v);
    srgb_f32(r, g, b, 1.0)
}

pub fn hsb_to_hex(h: f32, s: f32, v: f32) -> String {
    let [r, g, b] = hsb_to_rgb(h, s, v);
    format!(
        "#{:02x}{:02x}{:02x}",
        (r * 255.0).round() as u8,
        (g * 255.0).round() as u8,
        (b * 255.0).round() as u8,
    )
}

#[derive(Clone, Copy, Debug)]
pub struct AvatarPose {
    pub phase: f32,
    pub blink: f32,
    pub gaze: [f32; 2],
    pub animated: bool,
    pub sleeping: bool,
}

impl Default for AvatarPose {
    fn default() -> Self {
        Self {
            phase: 0.0,
            blink: 1.0,
            gaze: [0.0, 0.0],
            animated: false,
            sleeping: false,
        }
    }
}

impl AvatarPose {
    pub const fn sleeping() -> Self {
        Self {
            phase: 0.0,
            blink: 0.22,
            gaze: [0.0, 0.16],
            animated: false,
            sleeping: true,
        }
    }

    pub fn at(clock: f64) -> Self {
        let t = clock as f32;
        let phase = (t * TAU / 8.0).rem_euclid(TAU);
        // Natural blink every ~3.8 seconds lasting ~0.16 seconds.
        let cycle = t.rem_euclid(3.8);
        let blink = if cycle < 0.16 {
            let p = cycle / 0.16;
            1.0 - (p * PI).sin().powf(1.4) * 0.92
        } else {
            1.0
        };
        // Gentle wandering gaze with natural resting holds.
        let gx = (t * 0.55).sin() * 0.48 + (t * 0.23 + 1.1).cos() * 0.22;
        let gy = (t * 0.41 + 0.7).sin() * 0.32 + (t * 0.19).cos() * 0.14;
        Self {
            phase,
            blink,
            gaze: [gx.clamp(-0.65, 0.65), gy.clamp(-0.45, 0.45)],
            animated: true,
            sleeping: false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct FaceRig {
    left_open: f32,
    right_open: f32,
    width: f32,
    smile: f32,
    left_angle: f32,
    right_angle: f32,
    brow: f32,
    brow_angle: f32,
    brow_lift: f32,
    brow_asymmetry: f32,
    look_x: f32,
    look_y: f32,
    head_tilt: f32,
    bounce: f32,
    tremble: f32,
    blink: f32,
}

const NEUTRAL_RIG: FaceRig = FaceRig {
    left_open: 1.0,
    right_open: 1.0,
    width: 0.45,
    smile: 0.0,
    left_angle: -0.08,
    right_angle: -0.08,
    brow: 0.0,
    brow_angle: 0.0,
    brow_lift: 0.0,
    brow_asymmetry: 0.0,
    look_x: 0.0,
    look_y: 0.0,
    head_tilt: 0.0,
    bounce: 0.0,
    tremble: 0.0,
    blink: 1.0,
};

fn expression_rig(eyes: Eyes, strength: f32) -> FaceRig {
    let mut target = NEUTRAL_RIG;
    match eyes {
        Eyes::Neutral => {}
        Eyes::Happy => {
            target.left_open = 0.75;
            target.right_open = 0.75;
            target.width = 0.53;
            target.smile = 1.0;
            target.bounce = 1.0;
        }
        Eyes::Angry => {
            target.left_open = 0.45;
            target.right_open = 0.45;
            target.width = 0.52;
            target.left_angle = 0.35;
            target.right_angle = -0.35;
            target.brow = 1.0;
            target.brow_angle = 0.45;
            target.brow_lift = -2.0;
            target.head_tilt = -0.07;
            target.look_y = 2.0;
        }
        Eyes::Thinking => {
            target.left_open = 0.7;
            target.right_open = 0.42;
            target.brow = 0.9;
            target.brow_angle = -0.1;
            target.brow_lift = 2.0;
            target.brow_asymmetry = 6.0;
            target.look_x = 8.0;
            target.look_y = -9.0;
            target.head_tilt = 0.15;
        }
        Eyes::Shook => {
            target.left_open = 1.55;
            target.right_open = 1.55;
            target.width = 0.57;
            target.brow = 1.0;
            target.brow_lift = 11.0;
            target.brow_angle = -0.15;
            target.look_y = -2.0;
            target.tremble = 1.0;
        }
        Eyes::Curious => {
            target.left_open = 1.15;
            target.right_open = 0.68;
            target.brow = 0.8;
            target.brow_lift = 4.0;
            target.brow_asymmetry = 8.0;
            target.look_x = 4.0;
            target.look_y = -3.0;
            target.head_tilt = -0.13;
        }
        Eyes::Wink => {
            target.left_open = 1.0;
            target.right_open = 0.08;
            target.width = 0.45;
            target.right_angle = -0.13;
            target.head_tilt = -0.1;
            target.bounce = 0.3;
        }
        Eyes::Sleepy => {
            target.left_open = 0.18;
            target.right_open = 0.18;
            target.width = 0.55;
            target.left_angle = 0.08;
            target.right_angle = -0.08;
            target.look_y = 5.0;
            target.head_tilt = 0.12;
        }
        Eyes::Sad => {
            target.left_open = 0.48;
            target.right_open = 0.48;
            target.width = 0.48;
            target.left_angle = -0.28;
            target.right_angle = 0.28;
            target.brow = 0.85;
            target.brow_angle = -0.65;
            target.brow_lift = -1.0;
            target.look_y = 7.0;
            target.head_tilt = 0.07;
        }
        Eyes::Worried => {
            target.left_open = 1.1;
            target.right_open = 1.1;
            target.width = 0.34;
            target.brow = 1.0;
            target.brow_angle = -0.85;
            target.brow_lift = 5.0;
            target.look_y = -3.0;
            target.tremble = 0.18;
        }
        Eyes::Skeptical => {
            target.left_open = 0.16;
            target.right_open = 0.65;
            target.width = 0.6;
            target.brow = 0.8;
            target.brow_angle = 0.06;
            target.brow_asymmetry = -12.0;
            target.brow_lift = 1.0;
            target.head_tilt = 0.1;
            target.look_x = -5.0;
        }
        Eyes::Focused => {
            target.left_open = 0.32;
            target.right_open = 0.32;
            target.width = 0.68;
            target.left_angle = 0.12;
            target.right_angle = -0.12;
            target.brow = 0.4;
            target.brow_angle = 0.15;
            target.brow_lift = -4.0;
            target.look_y = 1.0;
        }
        Eyes::Excited => {
            target.left_open = 1.3;
            target.right_open = 1.3;
            target.width = 0.68;
            target.smile = 1.0;
            target.brow = 0.65;
            target.brow_lift = 8.0;
            target.bounce = 1.3;
        }
        Eyes::Calm => {
            target.left_open = 0.25;
            target.right_open = 0.25;
            target.width = 0.62;
            target.smile = 1.0;
            target.left_angle = -0.1;
            target.right_angle = 0.1;
            target.head_tilt = -0.04;
        }
        Eyes::Shy => {
            target.left_open = 0.6;
            target.right_open = 0.6;
            target.width = 0.3;
            target.left_angle = -0.3;
            target.right_angle = 0.3;
            target.look_y = 10.0;
            target.look_x = -4.0;
            target.head_tilt = -0.18;
        }
        Eyes::Confused => {
            target.left_open = 0.45;
            target.right_open = 1.3;
            target.width = 0.5;
            target.left_angle = -0.2;
            target.right_angle = 0.14;
            target.brow = 0.9;
            target.brow_angle = -0.25;
            target.brow_asymmetry = -10.0;
            target.brow_lift = 3.0;
            target.head_tilt = 0.2;
            target.look_x = -4.0;
        }
    }
    let lerp = |a: f32, b: f32| a + (b - a) * strength;
    FaceRig {
        left_open: lerp(NEUTRAL_RIG.left_open, target.left_open),
        right_open: lerp(NEUTRAL_RIG.right_open, target.right_open),
        width: lerp(NEUTRAL_RIG.width, target.width),
        smile: lerp(NEUTRAL_RIG.smile, target.smile),
        left_angle: lerp(NEUTRAL_RIG.left_angle, target.left_angle),
        right_angle: lerp(NEUTRAL_RIG.right_angle, target.right_angle),
        brow: lerp(NEUTRAL_RIG.brow, target.brow),
        brow_angle: lerp(NEUTRAL_RIG.brow_angle, target.brow_angle),
        brow_lift: lerp(NEUTRAL_RIG.brow_lift, target.brow_lift),
        brow_asymmetry: lerp(NEUTRAL_RIG.brow_asymmetry, target.brow_asymmetry),
        look_x: lerp(NEUTRAL_RIG.look_x, target.look_x),
        look_y: lerp(NEUTRAL_RIG.look_y, target.look_y),
        head_tilt: lerp(NEUTRAL_RIG.head_tilt, target.head_tilt),
        bounce: lerp(NEUTRAL_RIG.bounce, target.bounce),
        tremble: lerp(NEUTRAL_RIG.tremble, target.tremble),
        blink: 1.0,
    }
}

#[derive(Clone, Copy)]
struct Mat2D {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}

impl Mat2D {
    const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    fn apply(self, [x, y]: [f32; 2]) -> [f32; 2] {
        [
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        ]
    }

    fn mul(self, rhs: Self) -> Self {
        Self {
            a: self.a * rhs.a + self.c * rhs.b,
            b: self.b * rhs.a + self.d * rhs.b,
            c: self.a * rhs.c + self.c * rhs.d,
            d: self.b * rhs.c + self.d * rhs.d,
            e: self.a * rhs.e + self.c * rhs.f + self.e,
            f: self.b * rhs.e + self.d * rhs.f + self.f,
        }
    }

    fn translate(tx: f32, ty: f32) -> Self {
        Self {
            e: tx,
            f: ty,
            ..Self::IDENTITY
        }
    }

    fn scale(sx: f32, sy: f32) -> Self {
        Self {
            a: sx,
            d: sy,
            ..Self::IDENTITY
        }
    }

    fn rotate(rad: f32) -> Self {
        let (s, c) = rad.sin_cos();
        Self {
            a: c,
            b: s,
            c: -s,
            d: c,
            e: 0.0,
            f: 0.0,
        }
    }
}

fn transform_path(path: &Path, m: Mat2D) -> Path {
    let mut out = Path::new();
    for sub in &path.subpaths {
        if sub.points.is_empty() {
            continue;
        }
        let mut pts = sub.points.iter().map(|&p| m.apply(p));
        if let Some(first) = pts.next() {
            out = out.move_to(first);
            for pt in pts {
                out = out.line_to(pt);
            }
            if sub.closed {
                out = out.close();
            }
        }
    }
    out
}

type Curve6 = [f32; 6];

const HEART_START: [f32; 2] = [0.0, -46.0];
const HEART_CURVES: &[Curve6] = &[
    [12.0, -46.0, 16.0, -73.0, 43.0, -73.0],
    [86.0, -73.0, 96.0, -29.0, 76.0, 2.0],
    [59.0, 34.0, 28.0, 64.0, 10.0, 78.0],
    [4.0, 84.0, -4.0, 84.0, -10.0, 78.0],
    [-28.0, 64.0, -59.0, 34.0, -76.0, 2.0],
    [-96.0, -29.0, -86.0, -73.0, -43.0, -73.0],
    [-16.0, -73.0, -12.0, -46.0, 0.0, -46.0],
];

const CLOUD_START: [f32; 2] = [0.0, -75.0];
const CLOUD_CURVES: &[Curve6] = &[
    [25.0, -75.0, 42.0, -54.0, 44.0, -32.0],
    [70.0, -45.0, 93.0, -23.0, 92.0, 0.0],
    [105.0, 30.0, 81.0, 62.0, 55.0, 62.0],
    [21.0, 64.0, -19.0, 64.0, -54.0, 62.0],
    [-84.0, 62.0, -100.0, 40.0, -96.0, 13.0],
    [-94.0, -10.0, -76.0, -24.0, -55.0, -23.0],
    [-59.0, -49.0, -35.0, -66.0, -15.0, -58.0],
    [-12.0, -68.0, -8.0, -75.0, 0.0, -75.0],
];

const DIAMOND_START: [f32; 2] = [0.0, -88.0];
const DIAMOND_CURVES: &[Curve6] = &[
    [8.0, -88.0, 14.0, -77.0, 24.0, -66.0],
    [42.0, -46.0, 61.0, -25.0, 76.0, -10.0],
    [84.0, -2.0, 84.0, 2.0, 76.0, 10.0],
    [61.0, 25.0, 42.0, 46.0, 24.0, 66.0],
    [14.0, 77.0, 8.0, 88.0, 0.0, 88.0],
    [-8.0, 88.0, -14.0, 77.0, -24.0, 66.0],
    [-42.0, 46.0, -61.0, 25.0, -76.0, 10.0],
    [-84.0, 2.0, -84.0, -2.0, -76.0, -10.0],
    [-61.0, -25.0, -42.0, -46.0, -24.0, -66.0],
    [-14.0, -77.0, -8.0, -88.0, 0.0, -88.0],
];

const SHIELD_START: [f32; 2] = [0.0, -86.0];
const SHIELD_CURVES: &[Curve6] = &[
    [7.0, -86.0, 16.0, -74.0, 33.0, -67.0],
    [48.0, -60.0, 63.0, -56.0, 73.0, -54.0],
    [80.0, -53.0, 81.0, -49.0, 81.0, -41.0],
    [81.0, -26.0, 81.0, -7.0, 80.0, 10.0],
    [79.0, 42.0, 51.0, 60.0, 10.0, 84.0],
    [4.0, 88.0, -4.0, 88.0, -10.0, 84.0],
    [-51.0, 60.0, -79.0, 42.0, -80.0, 10.0],
    [-81.0, -7.0, -81.0, -26.0, -81.0, -41.0],
    [-81.0, -49.0, -80.0, -53.0, -73.0, -54.0],
    [-63.0, -56.0, -48.0, -60.0, -33.0, -67.0],
    [-16.0, -74.0, -7.0, -86.0, 0.0, -86.0],
];

fn symbol_outline(shape: FoldShape) -> Option<([f32; 2], &'static [Curve6])> {
    match shape {
        FoldShape::Heart => Some((HEART_START, HEART_CURVES)),
        FoldShape::Cloud => Some((CLOUD_START, CLOUD_CURVES)),
        FoldShape::Diamond => Some((DIAMOND_START, DIAMOND_CURVES)),
        FoldShape::Shield => Some((SHIELD_START, SHIELD_CURVES)),
        _ => None,
    }
}

fn paper_symbol_point(shape: FoldShape, angle: f32) -> [f32; 2] {
    let (outline_start, curves) = symbol_outline(shape).unwrap();
    let turn = (angle + FRAC_PI_2) / TAU;
    let position = turn.rem_euclid(1.0) * curves.len() as f32;
    let index = (position.floor() as usize).min(curves.len() - 1);
    let t = position - index as f32;
    let u = 1.0 - t;
    let start = if index == 0 {
        outline_start
    } else {
        let prev = curves[index - 1];
        [prev[4], prev[5]]
    };
    let c = curves[index];
    [
        u * u * u * start[0] + 3.0 * u * u * t * c[0] + 3.0 * u * t * t * c[2] + t * t * t * c[4],
        u * u * u * start[1] + 3.0 * u * u * t * c[1] + 3.0 * u * t * t * c[3] + t * t * t * c[5],
    ]
}

fn project_eye_point(x: f32, y: f32, yaw: f32, pitch: f32) -> [f32; 2] {
    let radius = 86.0_f32;
    let z = (radius * radius - x * x - y * y).max(1.0).sqrt();
    let y1 = y * pitch.cos() + z * pitch.sin();
    let z1 = z * pitch.cos() - y * pitch.sin();
    let x2 = x * yaw.cos() + z1 * yaw.sin();
    let z2 = z1 * yaw.cos() - x * yaw.sin();
    let perspective = (360.0 - radius) / (360.0 - z2);
    [x2 * perspective, y1 * perspective]
}

struct FaceStyle {
    light_eyes: bool,
    css_size: f32,
    eye_size: f32,
    eye_gap: f32,
    sleeping: bool,
}

fn draw_face_into(
    mut out: Shape,
    rig: FaceRig,
    style: FaceStyle,
    angles: [f32; 2],
    xf: Mat2D,
) -> Shape {
    let FaceStyle {
        light_eyes,
        css_size,
        eye_size: eye_size_base,
        eye_gap: eye_gap_base,
        sleeping,
    } = style;
    let small = ((64.0 - css_size) / 40.0).clamp(0.0, 1.0);
    let eye_size = (eye_size_base * (1.0 + small * 0.22)).min(30.0);
    let eye_gap = eye_gap_base * (1.0 + small * 0.1);
    let [yaw, pitch] = angles;
    let tilt = rig.head_tilt + yaw * pitch * 0.8;
    let (sin_t, cos_t) = tilt.sin_cos();
    let project = |x: f32, y: f32| {
        let pt = project_eye_point(x * cos_t - y * sin_t, x * sin_t + y * cos_t, yaw, pitch);
        xf.apply(pt)
    };
    let ink = if light_eyes {
        hsl_to_color(40.0, 30.0, 98.0, 1.0)
    } else {
        hsl_to_color(240.0, 15.0, 8.0, 1.0)
    };
    let minimum_lid = if css_size <= 48.0 {
        (56.0 / css_size.max(16.0)).min(3.5)
    } else {
        1.2
    };
    for side in [-1.0_f32, 1.0_f32] {
        let center = side * eye_gap * 0.5;
        let open = if side < 0.0 {
            rig.left_open
        } else {
            rig.right_open
        };
        let h = (eye_size * 0.96 * open * rig.blink).max(minimum_lid);
        let w = eye_size * rig.width;
        let angle = if side < 0.0 {
            rig.left_angle
        } else {
            rig.right_angle
        };
        let (sin_a, cos_a) = angle.sin_cos();
        let eye_point =
            |x: f32, y: f32| project(center + x * cos_a - y * sin_a, x * sin_a + y * cos_a);
        let radius = w.min(h);
        let lid_radius = w.min((eye_size * 0.16).max(minimum_lid));
        let vertex = |corner: usize, a: f32| -> [f32; 4] {
            let dir = if corner == 0 || corner == 3 {
                1.0
            } else {
                -1.0
            };
            let sy = if corner < 2 { 1.0 } else { -1.0 };
            [
                dir * (w - radius) + a.cos() * radius,
                sy * (h - radius) + a.sin() * radius,
                dir * (w - lid_radius) + a.cos() * lid_radius,
                a.sin() * lid_radius,
            ]
        };
        let (corner_steps, edge_steps) = if css_size <= 32.0 {
            (3usize, 2usize)
        } else {
            (6usize, 4usize)
        };
        let mut pts = Vec::with_capacity(4 * (corner_steps + 1 + edge_steps));
        let mut push_plot = |v: [f32; 4]| {
            let [x, y, lid_x, lid_y] = v;
            let arch = 1.0 - (lid_x / w.max(0.01)).powi(2);
            let smile_y = lid_y - h * 0.6 * arch;
            let sleep_droop = if sleeping {
                eye_size * 0.18 * arch
            } else {
                0.0
            };
            pts.push(eye_point(
                x * (1.0 - rig.smile) + lid_x * rig.smile,
                y * (1.0 - rig.smile) + smile_y * rig.smile + sleep_droop,
            ));
        };
        for corner in 0..4 {
            for step in 0..=corner_steps {
                let a = (corner as f32 + step as f32 / corner_steps as f32) * FRAC_PI_2;
                push_plot(vertex(corner, a));
            }
            let end = vertex(corner, (corner + 1) as f32 * FRAC_PI_2);
            let next = vertex((corner + 1) % 4, (corner + 1) as f32 * FRAC_PI_2);
            for step in 1..=edge_steps {
                let f = step as f32 / edge_steps as f32;
                push_plot([
                    end[0] + (next[0] - end[0]) * f,
                    end[1] + (next[1] - end[1]) * f,
                    end[2] + (next[2] - end[2]) * f,
                    end[3] + (next[3] - end[3]) * f,
                ]);
            }
        }
        let eye_area = Area::new(&Path::new().polygon(pts), FillRule::NonZero);
        out = out.fill_area(&eye_area, ink);

        if rig.brow > 0.01 {
            let raw_alpha = rig.brow.clamp(0.0, 1.0);
            let linear_alpha = if light_eyes {
                raw_alpha.powf(2.2)
            } else {
                1.0 - (1.0 - raw_alpha).powf(2.2)
            };
            let brow_color = ink.alpha(linear_alpha);
            let y = -eye_size * 0.95 - 6.0 - rig.brow_lift + side * rig.brow_asymmetry * 0.5;
            let xf_scale = ((xf.a.hypot(xf.b) + xf.c.hypot(xf.d)) * 0.5).max(0.2);
            let half_t_face = ((eye_size * 0.2).max(2.5) * 0.5).min(3.2);
            let half_t = half_t_face * xf_scale;
            let brow_half_w = (w + 1.0).min((eye_gap * 0.5 - half_t_face - 1.5).max(w * 0.5));
            let samples = 12usize;
            let mut center_pts = Vec::with_capacity(samples + 1);
            for i in 0..=samples {
                let f = i as f32 / samples as f32;
                let x = (f * 2.0 - 1.0) * brow_half_w;
                center_pts.push(project(
                    center + x,
                    y - side * x * rig.brow_angle - (f * PI).sin() * 1.5,
                ));
            }
            let mut upper = Vec::with_capacity(samples + 1);
            let mut lower = Vec::with_capacity(samples + 1);
            for i in 0..=samples {
                let prev = center_pts[i.saturating_sub(1)];
                let next = center_pts[(i + 1).min(samples)];
                let dx = next[0] - prev[0];
                let dy = next[1] - prev[1];
                let len = dx.hypot(dy).max(1e-4);
                let nx = -dy / len * half_t;
                let ny = dx / len * half_t;
                let p = center_pts[i];
                upper.push([p[0] + nx, p[1] + ny]);
                lower.push([p[0] - nx, p[1] - ny]);
            }
            let mut poly = Vec::with_capacity((samples + 1) * 2 + 12);
            poly.extend(upper.iter().copied());
            let end_p = center_pts[samples];
            let end_prev = center_pts[samples - 1];
            let end_a = (end_p[1] - end_prev[1]).atan2(end_p[0] - end_prev[0]);
            for k in 1..6 {
                let a = end_a + FRAC_PI_2 - (k as f32 / 6.0) * PI;
                poly.push([end_p[0] + a.cos() * half_t, end_p[1] + a.sin() * half_t]);
            }
            poly.extend(lower.into_iter().rev());
            let start_p = center_pts[0];
            let start_next = center_pts[1];
            let start_a = (start_p[1] - start_next[1]).atan2(start_p[0] - start_next[0]);
            for k in 1..6 {
                let a = start_a + FRAC_PI_2 - (k as f32 / 6.0) * PI;
                poly.push([start_p[0] + a.cos() * half_t, start_p[1] + a.sin() * half_t]);
            }
            let brow_area = Area::new(&Path::new().polygon(poly), FillRule::NonZero);
            out = out.fill_area(&brow_area, brow_color);
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct StaticFoldKey {
    shape: FoldShape,
    eyes: Eyes,
    hex: String,
    size_bucket: u8,
    sleeping: bool,
    show_face: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct AnimatedFoldKey {
    shape: FoldShape,
    eyes: Eyes,
    hex: String,
    size_bucket: u8,
    show_face: bool,
}

#[derive(Default)]
struct AnimatedFoldCache {
    frame: i64,
    entries: HashMap<AnimatedFoldKey, Shape>,
}

const STATIC_FOLD_CACHE_LIMIT: usize = 512;

thread_local! {
    static STATIC_FOLD_CACHE: RefCell<HashMap<StaticFoldKey, Shape>> =
        RefCell::new(HashMap::new());
    static ANIMATED_FOLD_CACHE: RefCell<AnimatedFoldCache> =
        RefCell::new(AnimatedFoldCache::default());
}

fn size_bucket(css_size: f32) -> u8 {
    if css_size <= 32.0 {
        0
    } else if css_size <= 48.0 {
        1
    } else {
        2
    }
}

pub fn draw_fold_shape_animated(
    shape: FoldShape,
    eyes: Eyes,
    hex_color: &str,
    css_size: f32,
    clock: f64,
    show_face: bool,
) -> Shape {
    let frame = (clock / crate::app::ANIM_TICK_SECS).floor() as i64;
    let bucket = size_bucket(css_size);
    ANIMATED_FOLD_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.frame != frame {
            cache.frame = frame;
            cache.entries.clear();
        }
        let key = AnimatedFoldKey {
            shape,
            eyes,
            hex: hex_color.to_owned(),
            size_bucket: bucket,
            show_face,
        };
        if let Some(hit) = cache.entries.get(&key) {
            return hit.clone();
        }
        let pose = AvatarPose::at(clock);
        let built = build_fold_shape(shape, eyes, hex_color, css_size, pose, show_face);
        if cache.entries.len() < 128 {
            cache.entries.insert(key, built.clone());
        }
        built
    })
}

pub fn draw_fold_shape(
    shape: FoldShape,
    eyes: Eyes,
    hex_color: &str,
    css_size: f32,
    pose: AvatarPose,
    show_face: bool,
) -> Shape {
    let is_canonical_static = !pose.animated
        && ((pose.sleeping
            && (pose.blink - 0.22).abs() < 1e-4
            && pose.gaze[0].abs() < 1e-4
            && (pose.gaze[1] - 0.16).abs() < 1e-4)
            || (!pose.sleeping
                && pose.phase == 0.0
                && (pose.blink - 1.0).abs() < 1e-4
                && pose.gaze == [0.0, 0.0]));
    if is_canonical_static {
        let key = StaticFoldKey {
            shape,
            eyes,
            hex: hex_color.to_owned(),
            size_bucket: size_bucket(css_size),
            sleeping: pose.sleeping,
            show_face,
        };
        return STATIC_FOLD_CACHE.with(|cell| {
            let mut cache = cell.borrow_mut();
            if let Some(hit) = cache.get(&key) {
                return hit.clone();
            }
            let built = build_fold_shape(shape, eyes, hex_color, css_size, pose, show_face);
            if cache.len() >= STATIC_FOLD_CACHE_LIMIT {
                cache.clear();
            }
            cache.insert(key, built.clone());
            built
        });
    }
    build_fold_shape(shape, eyes, hex_color, css_size, pose, show_face)
}

fn build_fold_shape(
    shape: FoldShape,
    eyes: Eyes,
    hex_color: &str,
    css_size: f32,
    pose: AvatarPose,
    show_face: bool,
) -> Shape {
    let (hue, sat, light) = hex_to_hsl(hex_color);
    let light_eyes = light < 35.0;
    let mut rig = expression_rig(eyes, 0.85);
    rig.blink = if pose.animated || pose.sleeping {
        pose.blink
    } else {
        1.0
    };

    let motion = if pose.animated { 0.28 } else { 0.0 };
    let flutter =
        ((pose.phase - 0.5).sin() * 3.0 + rig.bounce * 4.0 + rig.head_tilt * 10.0) * motion;
    let fold_depth = 15.0_f32;
    let depth = (fold_depth - 45.0) * 0.35;
    let gaze_raw = if pose.animated {
        let eye_extent = 23.0 * rig.left_open.max(rig.right_open) + rig.brow_lift;
        let size_room = (1.0 - (eye_extent - 27.0).max(0.0) * 0.018).max(0.45);
        let travel = 0.68 * 0.68 * size_room;
        [
            pose.gaze[0] * 0.68 * travel + rig.look_x / 180.0,
            pose.gaze[1] * 0.62 * travel + rig.look_y / 180.0,
        ]
    } else {
        [
            pose.gaze[0] + rig.look_x / 180.0,
            pose.gaze[1] + rig.look_y / 180.0,
        ]
    };

    let curl = gaze_raw[0] * 6.0 + flutter;
    let seam_x = 49.0 - depth + curl;
    let yaw = gaze_raw[0] * 1.4;
    let pitch = gaze_raw[1] * 1.2;
    let cross = yaw.sin() * pitch.sin();
    let face_turn = Mat2D {
        a: yaw.cos(),
        b: -cross * 0.36,
        c: cross * 0.18,
        d: pitch.cos(),
        e: yaw.sin() * 22.0,
        f: pitch.sin() * 17.0,
    };
    let back_turn = Mat2D {
        a: (yaw * 0.7).cos(),
        b: -cross * 0.14,
        c: cross * 0.08,
        d: (pitch * 0.7).cos(),
        e: -yaw.sin() * 15.0,
        f: -pitch.sin() * 10.0,
    };

    let symbol = symbol_outline(shape).is_some();
    let shaped = matches!(shape, FoldShape::Star | FoldShape::Flower) || symbol;
    let (paper, back, crease) = if shaped {
        let petals = if shape == FoldShape::Flower { 6.0 } else { 5.0 };
        let is_flower = shape == FoldShape::Flower;
        let tuck = 8.0 + fold_depth * 0.16 - curl * 0.35;
        let point = |angle: f32, front: bool| -> [f32; 2] {
            let [x, y] = if symbol {
                paper_symbol_point(shape, angle)
            } else {
                let wave = (petals * (angle + FRAC_PI_2)).cos();
                let r = if is_flower {
                    58.0 + 28.0 * (0.08 + 0.92 * (wave + 1.0) * 0.5).sqrt()
                } else {
                    73.0 + 17.0 * wave
                };
                [r * angle.cos(), r * angle.sin()]
            };
            let bearing = if symbol { y.atan2(x) } else { angle };
            let edge = (bearing - 0.3).cos().max(0.0);
            let fold = if front { tuck * edge * edge } else { 0.0 };
            [x - fold * bearing.cos(), y - fold * 0.45 * bearing.sin()]
        };
        let trace = |front: bool, start: f32, end: f32, closed: bool| -> Path {
            let steps = if css_size <= 32.0 { 32usize } else { 72usize };
            let mut p = Path::new();
            for i in 0..=steps {
                let a = start + (end - start) * (i as f32 / steps as f32);
                let pt = point(a, front);
                p = if i == 0 { p.move_to(pt) } else { p.line_to(pt) };
            }
            if closed { p.close() } else { p }
        };
        (
            trace(true, -FRAC_PI_2, PI * 1.5, true),
            trace(false, -FRAC_PI_2, PI * 1.5, true),
            trace(true, -0.65, 1.3, false),
        )
    } else if shape == FoldShape::Pocket {
        let tuck = 48.0 - depth * 0.6 + curl * 0.65;
        let paper = Path::new()
            .move_to([-56.0, -68.0])
            .cubic_to([-12.0, -73.0], [38.0, -73.0], [61.0, -64.0])
            .cubic_to([79.0, -57.0], [83.0, -31.0], [78.0, 0.0])
            .cubic_to([75.0, 24.0], [tuck - 2.0, 31.0], [tuck, 48.0])
            .cubic_to([tuck + 2.0, 64.0], [12.0, 70.0], [-40.0, 68.0])
            .cubic_to([-69.0, 67.0], [-81.0, 53.0], [-81.0, 25.0])
            .cubic_to([-83.0, -3.0], [-84.0, -39.0], [-75.0, -56.0])
            .cubic_to([-71.0, -64.0], [-64.0, -67.0], [-56.0, -68.0])
            .close();
        let back = Path::new()
            .move_to([-56.0, -68.0])
            .cubic_to([-12.0, -73.0], [38.0, -73.0], [61.0, -64.0])
            .cubic_to([84.0, -56.0], [87.0, -32.0], [86.0, 1.0])
            .cubic_to([85.0, 36.0], [84.0 + curl * 0.3, 61.0], [63.0, 73.0])
            .cubic_to([41.0, 85.0], [-12.0, 80.0], [-43.0, 76.0])
            .cubic_to([-75.0, 72.0], [-83.0, 52.0], [-83.0, 23.0])
            .cubic_to([-85.0, -7.0], [-84.0, -42.0], [-75.0, -56.0])
            .cubic_to([-71.0, -64.0], [-64.0, -67.0], [-56.0, -68.0])
            .close();
        let crease = Path::new()
            .move_to([78.0, 0.0])
            .cubic_to([75.0, 24.0], [tuck - 2.0, 31.0], [tuck, 48.0])
            .cubic_to([tuck + 2.0, 64.0], [12.0, 70.0], [-40.0, 68.0]);
        (paper, back, crease)
    } else if shape == FoldShape::Petal {
        let tuck = 45.0 - depth * 0.65 + curl * 0.7;
        let paper = Path::new()
            .move_to([10.0, -86.0])
            .cubic_to([33.0, -91.0], [68.0, -51.0], [73.0, -20.0])
            .cubic_to([80.0, 11.0], [tuck - 5.0, 27.0], [tuck, 47.0])
            .cubic_to([tuck + 3.0, 66.0], [18.0, 78.0], [-15.0, 78.0])
            .cubic_to([-54.0, 78.0], [-78.0, 52.0], [-77.0, 17.0])
            .cubic_to([-76.0, -19.0], [-38.0, -74.0], [10.0, -86.0])
            .close();
        let back = Path::new()
            .move_to([10.0, -86.0])
            .cubic_to([35.0, -92.0], [71.0, -55.0], [82.0, -19.0])
            .cubic_to([94.0, 18.0], [81.0 + curl * 0.3, 61.0], [51.0, 79.0])
            .cubic_to([25.0, 95.0], [-15.0, 90.0], [-42.0, 72.0])
            .cubic_to([-69.0, 54.0], [-81.0, 28.0], [-77.0, 6.0])
            .cubic_to([-74.0, -27.0], [-36.0, -75.0], [10.0, -86.0])
            .close();
        let crease = Path::new()
            .move_to([73.0, -20.0])
            .cubic_to([80.0, 11.0], [tuck - 5.0, 27.0], [tuck, 47.0])
            .cubic_to([tuck + 3.0, 66.0], [18.0, 78.0], [-15.0, 78.0]);
        (paper, back, crease)
    } else {
        // Slender (default)
        let paper = Path::new()
            .move_to([-65.0, -61.0])
            .cubic_to([-43.0, -84.0], [16.0, -85.0], [55.0, -73.0])
            .cubic_to([80.0, -65.0], [86.0, -41.0], [77.0, -13.0])
            .cubic_to([69.0, 12.0], [seam_x - 6.0, 18.0], [seam_x + 1.0, 43.0])
            .cubic_to([seam_x + 7.0, 66.0], [27.0, 79.0], [-9.0, 77.0])
            .cubic_to([-56.0, 76.0], [-79.0, 53.0], [-83.0, 15.0])
            .cubic_to([-87.0, -19.0], [-83.0, -42.0], [-65.0, -61.0])
            .close();
        let back = Path::new()
            .move_to([-65.0, -61.0])
            .cubic_to([-43.0, -84.0], [16.0, -85.0], [55.0, -73.0])
            .cubic_to([89.0, -62.0], [96.0, -29.0], [80.0, 8.0])
            .cubic_to([67.0, 39.0], [98.0 + curl, 49.0], [73.0, 72.0])
            .cubic_to([48.0, 94.0], [-11.0, 88.0], [-43.0, 68.0])
            .cubic_to([-78.0, 51.0], [-86.0, 12.0], [-83.0, -15.0])
            .cubic_to([-85.0, -37.0], [-77.0, -51.0], [-65.0, -61.0])
            .close();
        let crease = Path::new()
            .move_to([77.0, -13.0])
            .cubic_to([69.0, 12.0], [seam_x - 6.0, 18.0], [seam_x + 1.0, 43.0])
            .cubic_to([seam_x + 7.0, 66.0], [27.0, 79.0], [-9.0, 77.0]);
        (paper, back, crease)
    };

    let sx = if shape == FoldShape::Slender {
        0.86
    } else {
        1.0
    };
    let breath = 1.0 + pose.phase.sin() * motion * 0.025;
    let tx = 100.0 + (pose.phase * 23.0).sin() * rig.tremble * motion * 3.5;
    let ty = 100.0 + pose.phase.sin() * motion * 3.5
        - (pose.phase * 2.0).cos() * rig.bounce * motion * 8.0;
    let root = Mat2D::translate(tx, ty)
        .mul(Mat2D::rotate(pose.phase.sin() * motion * 0.04))
        .mul(Mat2D::scale(breath, breath))
        .mul(Mat2D::scale(sx, 1.0))
        .mul(Mat2D::rotate(-0.06 + flutter * 0.002));

    let front_color = hsl_to_color(hue, sat, light, 1.0);
    let back_color = hsl_to_color(hue + 5.6, sat * 0.85, (light - 28.0).max(0.0), 1.0);

    let back_xf = root.mul(back_turn);
    let front_xf = root.mul(face_turn);

    let mut out = Shape::new().view_box(200.0, 200.0);
    let back_area = Area::new(&transform_path(&back, back_xf), FillRule::NonZero);
    let paper_area = Area::new(&transform_path(&paper, front_xf), FillRule::NonZero);
    out = out.fill_area(&back_area, back_color);
    out = out.fill_area(&paper_area, front_color);
    if css_size > 48.0 {
        let crease_color = hsl_to_color(hue, sat * 0.65, 27.0, 0.18);
        out = out.stroke_path(
            &transform_path(&crease, front_xf),
            1.4,
            LineCap::Round,
            crease_color,
        );
    }

    if show_face {
        let taper = if shape == FoldShape::Petal {
            ((-gaze_raw[1]) / 0.3).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (gaze_x, gaze_y) = match shape {
            FoldShape::Diamond => (0.65, 0.65),
            FoldShape::Heart => (1.45, 0.95),
            FoldShape::Cloud => (1.45, 0.8),
            FoldShape::Shield => (1.45, 1.4),
            FoldShape::Star => (1.5, 1.05),
            _ => (1.85 - taper * 0.55, 1.9 - taper * 0.35),
        };
        let face_inset = match shape {
            FoldShape::Diamond => 0.0,
            FoldShape::Petal => -4.0,
            FoldShape::Flower
            | FoldShape::Star
            | FoldShape::Heart
            | FoldShape::Cloud
            | FoldShape::Shield => -6.0,
            _ => -12.0,
        } - (gaze_raw[0] - 0.23).max(0.0) * 28.0;
        let face_y = match shape {
            FoldShape::Cloud => 8.0,
            FoldShape::Star => 2.0,
            _ => -4.0,
        };
        let wrap = |angle: f32, gain: f32| 0.62 * (angle * gain / 0.62).tanh();
        let eye_gaze = [wrap(gaze_raw[0], gaze_x), wrap(gaze_raw[1], gaze_y)];
        let face_xf = front_xf.mul(Mat2D::translate(face_inset, face_y));
        out = draw_face_into(
            out,
            rig,
            FaceStyle {
                light_eyes,
                css_size,
                eye_size: 23.0,
                eye_gap: 42.0,
                sleeping: pose.sleeping,
            },
            eye_gaze,
            face_xf,
        );
    }
    out
}

pub fn draw_chip_face(eyes: Eyes, hex_color: &str) -> Shape {
    let (_, _, light) = hex_to_hsl(hex_color);
    let light_eyes = light < 35.0;
    let rig = expression_rig(eyes, 0.85);
    let xf = Mat2D::translate(17.0, 19.0).mul(Mat2D::scale(0.36, 0.36));
    let out = Shape::new().view_box(34.0, 34.0);
    draw_face_into(
        out,
        rig,
        FaceStyle {
            light_eyes,
            css_size: 200.0,
            eye_size: 24.0,
            eye_gap: 36.0,
            sleeping: false,
        },
        [0.0, 0.0],
        xf,
    )
}
