use rune::{Anim, Color, Cursor, Curve, Easing, El, Icon, Shadow, TextStyle, el, icon, row, text};

use super::{body_medium, caption_1_semibold};
use crate::theme::{Board, ButtonGradient, Gradient, Tokens};

const LINK_RADIUS: f32 = 4.0;
const ACTIVE_FACE_INSET: f32 = 1.0;
const STANDARD: Easing = Easing::cubic(0.4, 0.0, 0.2, 1.0);
const BUTTON_COLOR: Curve = Curve::tween(0.15, Easing::EASE);
pub(super) const COLOR: Curve = Curve::tween(0.15, STANDARD);
pub(super) const SLIDE: Curve = Curve::tween(0.2, STANDARD);
const PRESS_DOWN: Curve = Curve::tween(0.22, STANDARD);
const PRESS_UP: Curve = Curve::tween(0.42, STANDARD);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonKind {
    #[default]
    Primary,
    Secondary,
    Ghost,
    Danger,
}

#[allow(non_upper_case_globals)]
impl ButtonKind {
    pub const Outline: Self = Self::Secondary;
    pub const Success: Self = Self::Primary;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonSize {
    #[default]
    Medium,
    Small,
    Xs,
}

impl ButtonSize {
    fn height(self) -> f32 {
        match self {
            Self::Medium => 36.0,
            Self::Small => 32.0,
            Self::Xs => 24.0,
        }
    }

    fn radius(self) -> f32 {
        match self {
            Self::Medium => 10.0,
            Self::Small => 8.0,
            Self::Xs => 4.0,
        }
    }

    fn label_padding(self) -> f32 {
        match self {
            Self::Medium => 4.0,
            Self::Small | Self::Xs => 2.0,
        }
    }

    fn icon(self) -> f32 {
        match self {
            Self::Medium => 20.0,
            Self::Small => 18.0,
            Self::Xs => 14.0,
        }
    }

    fn font(self) -> TextStyle {
        match self {
            Self::Medium | Self::Small => body_medium(),
            Self::Xs => caption_1_semibold(),
        }
    }
}

pub struct Button {
    key: String,
    label: String,
    kind: ButtonKind,
    size: ButtonSize,
    leading: Option<&'static Icon>,
    trailing: Option<&'static Icon>,
    icon_only: bool,
    disabled: bool,
}

impl Button {
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            kind: ButtonKind::default(),
            size: ButtonSize::default(),
            leading: None,
            trailing: None,
            icon_only: false,
            disabled: false,
        }
    }

    pub fn icon_only(
        key: impl Into<String>,
        label: impl Into<String>,
        glyph: &'static Icon,
    ) -> Self {
        Self {
            icon_only: true,
            ..Self::new(key, label).leading_icon(glyph)
        }
    }

    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    pub fn leading_icon(mut self, glyph: &'static Icon) -> Self {
        self.leading = Some(glyph);
        self
    }

    pub fn trailing_icon(mut self, glyph: &'static Icon) -> Self {
        self.trailing = Some(glyph);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn small(self) -> Self {
        self.size(ButtonSize::Xs)
    }

    pub fn large(self) -> Self {
        self.size(ButtonSize::Small)
    }

    pub fn padding(self, _: f32) -> Self {
        self
    }

    pub fn icon(self, glyph: &'static Icon, _: f32) -> Self {
        self.leading_icon(glyph)
    }

    pub fn build(self, t: &Tokens) -> El {
        let b = t.board;
        let height = self.size.height();
        let ink = self.ink(b);
        let glyph = |glyph: &'static Icon| icon(glyph, self.size.icon()).color(ink).a11y_hidden();
        let mut button = row()
            .h(height)
            .radius(self.size.radius())
            .gap(2.0)
            .center()
            .children(self.faces(b))
            .children(self.leading.map(glyph));
        if self.icon_only {
            button = button.w(height).help(self.label.clone());
        } else {
            let border = if self.kind == ButtonKind::Secondary {
                1.0
            } else {
                0.0
            };
            button = button.px(8.0 + border).child(
                text(self.label.clone())
                    .font(self.size.font())
                    .color(ink)
                    .px(self.size.label_padding())
                    .a11y_hidden(),
            );
            button = button.children(self.trailing.map(glyph));
        }
        if !self.disabled {
            button = with_offset_ring(button, self.size.radius(), b);
            if self.kind != ButtonKind::Ghost {
                button = shadowed(button, &b.shadow_xs).shadow_outside();
            }
        }
        pressable(button, self.key, self.label, self.disabled)
            .press_group()
            .press_scale(if self.disabled { 1.0 } else { 0.98 })
            .press_motion(PRESS_DOWN, PRESS_UP)
    }

    fn ink(&self, b: &Board) -> Color {
        match (self.kind, self.disabled) {
            (ButtonKind::Primary | ButtonKind::Danger, false) => b.text_white,
            (ButtonKind::Primary, true) => b.button_primary_disabled_foreground,
            (ButtonKind::Danger, true) => b.foreground_disabled_danger,
            (ButtonKind::Secondary, false) => b.text_primary,
            (ButtonKind::Secondary, true) => b.text_tertiary,
            (ButtonKind::Ghost, false) => b.button_ghost_foreground,
            (ButtonKind::Ghost, true) => b.button_ghost_disabled_foreground,
        }
    }

    fn faces(&self, b: &Board) -> Vec<El> {
        let radius = self.size.radius();
        match self.kind {
            ButtonKind::Primary => gradient_faces(&b.button_primary, radius, self.disabled),
            ButtonKind::Danger => gradient_faces(&b.button_danger, radius, self.disabled),
            ButtonKind::Secondary if self.disabled => vec![
                face(radius)
                    .fill(b.background_primary_disabled)
                    .border(1.0, b.border_button_default),
            ],
            ButtonKind::Secondary => vec![
                face(radius)
                    .fill(b.background_primary_default)
                    .group_fill(b.background_primary_hover)
                    .press_fill(b.background_primary_active)
                    .border(1.0, b.border_button_default)
                    .group_border(b.border_button_hover)
                    .press_border(b.border_button_active),
            ],
            ButtonKind::Ghost if self.disabled => {
                vec![face(radius).fill(b.button_ghost_disabled)]
            }
            ButtonKind::Ghost => vec![
                face(radius)
                    .fill(b.button_ghost_background)
                    .group_fill(b.button_ghost_hover)
                    .press_fill(b.button_ghost_active),
            ],
        }
    }
}

fn face(radius: f32) -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(radius)
        .a11y_hidden()
        .group_press()
        .group_motion(BUTTON_COLOR, BUTTON_COLOR)
        .press_motion(BUTTON_COLOR, BUTTON_COLOR)
}

pub(super) fn gradient_faces(g: &ButtonGradient, radius: f32, disabled: bool) -> Vec<El> {
    let painted = |g: Gradient| face(radius).gradient(g.top, g.bottom);
    let edge = Some(ACTIVE_FACE_INSET);
    if disabled {
        return vec![painted(g.disabled)];
    }
    vec![
        painted(g.active)
            .pin(edge, edge, edge, edge)
            .radius(radius - ACTIVE_FACE_INSET)
            .press_scale_inset(-ACTIVE_FACE_INSET, -ACTIVE_FACE_INSET)
            .press_scale_snap_reduced_motion(true)
            .press_motion(Anim::INSTANT, Anim::INSTANT),
        painted(g.default)
            .press_fill(Color::TRANSPARENT)
            .press_motion(Anim::INSTANT, Anim::INSTANT),
        painted(g.hover)
            .press_fill(Color::TRANSPARENT)
            .group_opacity(0.0, 1.0),
    ]
}

pub fn shadowed(face: El, layers: &[Shadow]) -> El {
    layers
        .iter()
        .fold(face, |face, layer| face.box_shadow(*layer))
}

pub(super) fn with_offset_ring(control: El, radius: f32, b: &Board) -> El {
    control
        .focus_ring(2.0, 2.0, b.border_focus_ring)
        .child(face(radius).focus_ring(2.0, 0.0, Color::WHITE))
}

pub(super) fn pressable(button: El, key: String, label: String, disabled: bool) -> El {
    let button = button.key(key).role("button").label(label);
    if disabled {
        return button.cursor(Cursor::NotAllowed).disabled(true);
    }
    button
        .hover_group_pointer()
        .press_on_space_release()
        .cursor(Cursor::Pointer)
        .focusable(true)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinkKind {
    #[default]
    Primary,
    Secondary,
}

pub struct LinkButton {
    key: String,
    label: String,
    kind: LinkKind,
    size: ButtonSize,
    leading: Option<&'static Icon>,
    trailing: Option<&'static Icon>,
    disabled: bool,
}

impl LinkButton {
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            kind: LinkKind::default(),
            size: ButtonSize::default(),
            leading: None,
            trailing: None,
            disabled: false,
        }
    }

    pub fn kind(mut self, kind: LinkKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    pub fn leading_icon(mut self, glyph: &'static Icon) -> Self {
        self.leading = Some(glyph);
        self
    }

    pub fn trailing_icon(mut self, glyph: &'static Icon) -> Self {
        self.trailing = Some(glyph);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn build(self, t: &Tokens) -> El {
        let b = t.board;
        let (rest, active) = match self.kind {
            _ if self.disabled => (b.text_tertiary, b.text_tertiary),
            LinkKind::Primary => (b.accent_600, b.accent_800),
            LinkKind::Secondary => (b.text_secondary, b.text_primary),
        };
        let glyph = |glyph: &'static Icon| icon(glyph, self.size.icon()).color(rest).a11y_hidden();
        let mut label = el().child(
            text(self.label.clone())
                .font(self.size.font())
                .color(rest)
                .a11y_hidden(),
        );
        if !self.disabled {
            label = label.child(
                el().key("underline")
                    .pin(Some(0.0), None, Some(0.0), Some(self.underline_bottom()))
                    .h(1.0)
                    .fill(rest)
                    .group_press()
                    .press_fill(active)
                    .press_motion(COLOR, COLOR)
                    .group_opacity(0.0, 1.0)
                    .group_motion(Anim::INSTANT, Anim::INSTANT)
                    .a11y_hidden(),
            );
        }
        let mut link = row()
            .center()
            .gap(4.0)
            .radius(LINK_RADIUS)
            .children(self.leading.map(glyph))
            .child(label)
            .children(self.trailing.map(glyph))
            .press_group()
            .press_color(active)
            .press_motion(COLOR, COLOR);
        if !self.disabled {
            link = with_offset_ring(link, LINK_RADIUS, b);
        }
        pressable(link, self.key, self.label, self.disabled)
    }

    fn underline_bottom(&self) -> f32 {
        match self.size {
            ButtonSize::Medium | ButtonSize::Small => 1.0,
            ButtonSize::Xs => 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CloseSize {
    Xxs,
    #[default]
    Xs,
    Sm,
    Md,
}

macro_rules! close_glyph {
    ($id:literal, $view:literal, $from:literal, $to:literal, $stroke:literal) => {
        Icon::svg(
            $id,
            concat!(
                "<svg viewBox=\"0 0 ",
                $view,
                " ",
                $view,
                "\" fill=\"none\" stroke=\"currentColor\"",
                " stroke-width=\"",
                $stroke,
                "\" stroke-linecap=\"round\"><path d=\"M",
                $from,
                " ",
                $from,
                "L",
                $to,
                " ",
                $to,
                "M",
                $to,
                " ",
                $from,
                "L",
                $from,
                " ",
                $to,
                "\"/></svg>"
            ),
        )
    };
}

static CLOSE_XXS: Icon = close_glyph!("close-button-2xs", "6.8", "0.57", "6.23", "1.6");
static CLOSE_XS: Icon = close_glyph!("close-button-xs", "10.8", "2", "8.8", "2");
static CLOSE_SM: Icon = close_glyph!("close-button-sm", "12.6", "2", "10.6", "2");
static CLOSE_MD: Icon = close_glyph!("close-button-md", "16.2", "2", "14.2", "2.5");

pub fn close_button(
    t: &Tokens,
    key: impl Into<String>,
    label: impl Into<String>,
    size: CloseSize,
) -> El {
    let b = t.board;
    let (side, glyph_size, glyph) = match size {
        CloseSize::Xxs => (16.0, 6.8, &CLOSE_XXS),
        CloseSize::Xs => (20.0, 10.8, &CLOSE_XS),
        CloseSize::Sm => (24.0, 12.6, &CLOSE_SM),
        CloseSize::Md => (32.0, 16.2, &CLOSE_MD),
    };
    let button = el()
        .size(side, side)
        .center()
        .radius(side / 2.0)
        .fill(b.background_tertiary_default)
        .hover_motion(COLOR, COLOR)
        .child(
            icon(glyph, glyph_size)
                .color(b.foreground_icon_secondary)
                .group_color(b.text_primary)
                .a11y_hidden(),
        );
    let button = with_offset_ring(button, side / 2.0, b);
    pressable(button, key.into(), label.into(), false)
}

pub fn icon_button(
    t: &Tokens,
    key: impl Into<String>,
    label: impl Into<String>,
    glyph: &'static Icon,
    icon_size: f32,
    size: f32,
) -> El {
    let b = t.board;
    let label = label.into();
    let button = el()
        .help(label.clone())
        .size(size, size)
        .center()
        .radius(6.0)
        .hover_fill(b.background_primary_hover)
        .hover_motion(COLOR, COLOR)
        .child(
            icon(glyph, icon_size)
                .color(b.foreground_icon_secondary)
                .group_color(b.foreground_icon_primary)
                .a11y_hidden(),
        );
    pressable(button, key.into(), label, false).focus_ring(2.0, 0.0, b.border_focus_ring)
}

pub fn text_button(t: &Tokens, key: impl Into<String>, label: impl Into<String>, _: f32) -> El {
    LinkButton::new(key, label)
        .kind(LinkKind::Secondary)
        .size(ButtonSize::Xs)
        .build(t)
}
