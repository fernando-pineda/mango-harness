use std::f32::consts::{FRAC_PI_2, PI, TAU};

use mh_protocol::settings::{Chief, Command, ProviderConfig};
use rune::{
    Align, Color, Cursor, Cx, Drag, El, Key, KeyEvent, Phase, Shadow, Side, TextEdit, Tx, col, el,
    row,
};

use super::drafts::{self, Field};
use super::parts::{
    area, field, group, head, help, input, line, named_by_id, page, primary, select, toggle,
    two_columns,
};
use super::texts;
use crate::app::{AppState, SettingsSection};
use crate::avatar::{
    self, AvatarPose, Eyes, FoldShape, SWATCHES, hex_to_color, hex_to_hsb, hsb_to_color,
    hsb_to_hex, is_preset_hex, is_valid_hex, resolve_hex,
};
use crate::theme::Tokens;
use crate::ui::{self, body_2_medium, body_2_regular, body_regular, field_label, mono, shadowed};

const ORBIT: f32 = 268.0;
const ORBIT_RADIUS: f32 = 116.0;
const CHIP: f32 = 34.0;
const PREVIEW: f32 = 156.0;
const STAGE_W: f32 = 340.0;
const STAGE_H: f32 = 368.0;
const ARC_W: f32 = 340.0;
const ARC_H: f32 = 104.0;
const ARC_ITEM: f32 = 54.0;
const ARC_REACH: f32 = 2.25;
const FRAME_SECS: f64 = 1.0 / 60.0;
const ORBIT_DEG_PER_SEC: f32 = 10.0;

const COLOR_WELL_KEY: &str = "chief-color-custom";
const COLOR_PICKER_KEY: &str = "chief-color-picker";
const AREA_W: f32 = 228.0;
const AREA_H: f32 = 152.0;
const SLIDER_H: f32 = 14.0;

pub struct AvatarCreatorState {
    pub clock: f64,
    pub last_tick: Option<f64>,
    pub orbit_deg: f32,
    pub orbit_hovered: bool,
    pub orbit_dragging: bool,
    pub orbit_drag_angle: f32,
    pub arc_pos: f32,
    pub arc_target: f32,
    pub arc_dragging: bool,
    pub arc_drag_start: f32,
    pub arc_moved: bool,
    pub color_open: bool,
    pub hsb: (f32, f32, f32),
    pub hex_input: TextEdit,
}

impl Default for AvatarCreatorState {
    fn default() -> Self {
        let hsb = hex_to_hsb(avatar::DEFAULT_HEX);
        Self {
            clock: 0.0,
            last_tick: None,
            orbit_deg: 0.0,
            orbit_hovered: false,
            orbit_dragging: false,
            orbit_drag_angle: 0.0,
            arc_pos: 0.0,
            arc_target: 0.0,
            arc_dragging: false,
            arc_drag_start: 0.0,
            arc_moved: false,
            color_open: false,
            hsb,
            hex_input: TextEdit::new(avatar::DEFAULT_HEX.to_uppercase()),
        }
    }
}

pub fn sync_state(s: &mut AppState) {
    let avatar = s.client.state().settings.chief.avatar.clone();
    let idx = FoldShape::from_id(&avatar.shape).index() as f32;
    let hex = resolve_hex(&avatar.color);
    let anim = &mut s.settings.avatar_anim;
    anim.arc_pos = idx;
    anim.arc_target = idx;
    anim.hsb = hex_to_hsb(&hex);
    anim.hex_input = TextEdit::new(hex.to_uppercase());
    anim.last_tick = None;
}

pub fn tick(s: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    if s.nav.settings != Some(SettingsSection::Chief) || s.frozen_now.is_some() {
        s.settings.avatar_anim.last_tick = None;
        return false;
    }
    let anim = &mut s.settings.avatar_anim;
    let dt = match anim.last_tick {
        Some(prev) => (clock - prev).clamp(0.0, 0.064) as f32,
        None => 0.0,
    };
    anim.last_tick = Some(clock);
    anim.clock = clock;
    if !anim.orbit_hovered && !anim.orbit_dragging && !anim.color_open {
        anim.orbit_deg = (anim.orbit_deg + dt * ORBIT_DEG_PER_SEC).rem_euclid(360.0);
    }
    let diff = anim.arc_target - anim.arc_pos;
    if diff.abs() > 0.002 {
        let ease = 1.0 - (-dt * 14.0).exp();
        anim.arc_pos += diff * ease;
    } else {
        anim.arc_pos = anim.arc_target;
    }
    tx.wake_at(clock + FRAME_SECS);
    true
}

pub fn view(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> El {
    let chief = &s.client.state().settings.chief;
    let save = primary(t, "chief-save", texts::SAVE.get(t.lang)).on_press(
        |s: &mut AppState, tx: &mut Tx| {
            drafts::save(s, drafts::CHIEF, texts::SAVED, tx);
        },
    );
    page(
        "settings-chief",
        head(
            t,
            texts::CHIEF.get(t.lang),
            texts::CHIEF_ABOUT.get(t.lang),
            Some(save),
        ),
        row()
            .items_start()
            .gap(24.0)
            .child(picker(s, t, chief))
            .child(form(s, cx, t, chief)),
    )
}

fn update(s: &mut AppState, change: impl FnOnce(&mut Chief)) {
    let mut chief = s.client.state().settings.chief.clone();
    change(&mut chief);
    drafts::send(s, Command::SetChief(chief));
}

fn set_provider_config(s: &mut AppState, provider: &str, change: impl FnOnce(&mut ProviderConfig)) {
    let mut config = s
        .client
        .state()
        .settings
        .providers
        .iter()
        .find(|p| p.id == provider)
        .cloned()
        .unwrap_or_else(|| ProviderConfig {
            id: provider.to_owned(),
            enabled: true,
            ..ProviderConfig::default()
        });
    change(&mut config);
    drafts::send(s, Command::SetProvider(config));
}

fn picker(s: &AppState, t: &Tokens, chief: &Chief) -> El {
    let name = drafts::shown(s, Field::ChiefName, &chief.name);
    let hex = resolve_hex(&chief.avatar.color);
    let pose = if s.frozen_now.is_some() {
        AvatarPose::default()
    } else {
        AvatarPose::at(s.settings.avatar_anim.clock)
    };
    let stage = el()
        .size(STAGE_W, STAGE_H)
        .clip_rounded(0.0)
        .child(
            el().absolute((STAGE_W - PREVIEW) / 2.0, 74.0)
                .child(avatar::chief_posed(&chief.avatar, PREVIEW, pose)),
        )
        .child(
            el().absolute(0.0, STAGE_H - ARC_H)
                .child(shape_arc(s, t, chief, &hex)),
        )
        .child(
            el().absolute((STAGE_W - ORBIT) / 2.0, 18.0)
                .child(orbit(s, t, chief, &hex)),
        );
    let provider_id = if chief.provider.is_empty() {
        "anthropic"
    } else {
        chief.provider.as_str()
    };
    let model_label = active_model_label(s, provider_id);
    let meta = if chief.effort.is_empty() {
        model_label
    } else {
        format!(
            "{model_label} · {}",
            ui::effort_label(t.lang, &chief.effort)
        )
    };
    col()
        .key("chief-picker")
        .role("group")
        .label(texts::AVATAR.get(t.lang))
        .w(STAGE_W)
        .items_center()
        .child(stage)
        .child(colors(s, t, &hex))
        .child(
            row()
                .mt(8.0)
                .center_y()
                .gap(5.0)
                .child(line(name, body_2_medium(), t.board.text_primary))
                .child(line("·", body_2_regular(), t.board.text_tertiary).a11y_hidden())
                .child(ui::provider_icon(t, provider_id, 13.0))
                .child(line(meta, body_2_regular(), t.board.text_secondary)),
        )
}

fn option(key: String, label: String, name: &str, active: bool) -> El {
    el().key(key)
        .role("radio")
        .label(label)
        .help(name)
        .checked(active)
        .center()
        .cursor(Cursor::Pointer)
        .focusable(true)
}

fn orbit(s: &AppState, t: &Tokens, chief: &Chief, hex: &str) -> El {
    let current = Eyes::from_id(&chief.avatar.expression);
    let center = ORBIT / 2.0;
    let rot_rad = s.settings.avatar_anim.orbit_deg.to_radians();
    let chip_bg = hex_to_color(hex);
    let mut ring = el()
        .key("chief-orbit")
        .size(ORBIT, ORBIT)
        .radius(ORBIT / 2.0)
        .on_hover_change(|s: &mut AppState, inside, _| {
            s.settings.avatar_anim.orbit_hovered = inside;
        })
        .on_drag(|s: &mut AppState, drag: &mut Drag, _| {
            let cx = drag.w * 0.5;
            let cy = drag.h * 0.5;
            let angle = (drag.y - cy).atan2(drag.x - cx).to_degrees();
            let anim = &mut s.settings.avatar_anim;
            match drag.phase {
                Phase::Down => {
                    anim.orbit_dragging = true;
                    anim.orbit_drag_angle = angle;
                }
                Phase::Move => {
                    let delta = ((angle - anim.orbit_drag_angle + 540.0).rem_euclid(360.0)) - 180.0;
                    anim.orbit_drag_angle = angle;
                    anim.orbit_deg = (anim.orbit_deg + delta).rem_euclid(360.0);
                }
                Phase::Up => {
                    anim.orbit_dragging = false;
                }
            }
        });
    for (at, &eyes) in Eyes::ALL.iter().enumerate() {
        let angle = TAU * at as f32 / Eyes::ALL.len() as f32 - FRAC_PI_2 + rot_rad;
        let active = eyes == current;
        let name = eyes.label().get(t.lang);
        let border = if active {
            t.board.foreground_icon_secondary
        } else {
            Color::TRANSPARENT
        };
        let chip = option(
            format!("chief-expression-{}", eyes.id()),
            texts::expression(t.lang, name),
            name,
            active,
        )
        .size(CHIP, CHIP)
        .absolute(
            center + ORBIT_RADIUS * angle.cos() - CHIP / 2.0,
            center + ORBIT_RADIUS * angle.sin() - CHIP / 2.0,
        )
        .radius(CHIP / 2.0)
        .fill(chip_bg)
        .border(2.0, border)
        .hover_scale(1.08)
        .focus_ring(2.0, 1.0, t.board.border_focus_ring)
        .child(avatar::chip_face(eyes, hex, CHIP))
        .on_press(move |s: &mut AppState| {
            update(s, |chief| chief.avatar.expression = eyes.id().into());
        });
        ring = ring.child(chip);
    }
    ring
}

fn wrap_shape(index: i32) -> usize {
    index.rem_euclid(FoldShape::ALL.len() as i32) as usize
}

fn shape_arc_point(distance: f32) -> (f32, f32) {
    let angle = distance * 0.34;
    (angle.sin() * 210.0, angle.cos() * 210.0 - 176.0)
}

fn shape_arc_opacity(distance: f32) -> f32 {
    ((ARC_REACH - distance.abs()) * 4.0).clamp(0.0, 1.0)
}

fn shape_arc(s: &AppState, t: &Tokens, chief: &Chief, hex: &str) -> El {
    let current = FoldShape::from_id(&chief.avatar.shape);
    let pos = if s.frozen_now.is_some() {
        current.index() as f32
    } else {
        s.settings.avatar_anim.arc_pos
    };
    let center_slot = pos.round() as i32;
    let mut track = el()
        .key("chief-shape-arc")
        .role("radiogroup")
        .label(texts::AVATAR_SHAPE.get(t.lang))
        .size(ARC_W, ARC_H)
        .cursor(Cursor::Grab)
        .focusable(true)
        .focus_ring(2.0, -2.0, t.board.border_focus_ring)
        .on_key(|s: &mut AppState, ev: &KeyEvent, _| {
            let step = match ev.key {
                Key::Right | Key::Down => 1,
                Key::Left | Key::Up => -1,
                _ => return false,
            };
            let next = s.settings.avatar_anim.arc_target.round() as i32 + step;
            s.settings.avatar_anim.arc_target = next as f32;
            if s.frozen_now.is_some() {
                s.settings.avatar_anim.arc_pos = next as f32;
            }
            let shape = FoldShape::ALL[wrap_shape(next)];
            update(s, |chief| chief.avatar.shape = shape.id().into());
            true
        })
        .on_drag(|s: &mut AppState, drag: &mut Drag, _| {
            let anim = &mut s.settings.avatar_anim;
            match drag.phase {
                Phase::Down => {
                    anim.arc_dragging = true;
                    anim.arc_drag_start = anim.arc_target;
                    anim.arc_moved = false;
                }
                Phase::Move => {
                    if drag.dx.abs() > 5.0 {
                        anim.arc_moved = true;
                        let next = anim.arc_drag_start - drag.dx / 70.0;
                        anim.arc_target = next;
                        anim.arc_pos = next;
                    }
                }
                Phase::Up => {
                    anim.arc_dragging = false;
                    if anim.arc_moved {
                        let snapped = anim.arc_target.round();
                        anim.arc_target = snapped;
                        let shape = FoldShape::ALL[wrap_shape(snapped as i32)];
                        update(s, |chief| chief.avatar.shape = shape.id().into());
                    }
                }
            }
        });
    for offset in -2..=2 {
        let slot = center_slot + offset;
        let shape = FoldShape::ALL[wrap_shape(slot)];
        let dist = slot as f32 - pos;
        let opacity = shape_arc_opacity(dist);
        if opacity <= 0.01 {
            continue;
        }
        let (dx, dy) = shape_arc_point(dist);
        let active = shape == current;
        let name = shape.label().get(t.lang);
        let bg = if active {
            t.board.background_secondary_default
        } else {
            Color::TRANSPARENT
        };
        let border = if active {
            t.board.border_button_default
        } else {
            Color::TRANSPARENT
        };
        let x = ARC_W * 0.5 + dx - ARC_ITEM * 0.5;
        let y = 16.0 + dy;
        track = track.child(
            option(
                format!("chief-shape-{}", shape.id()),
                texts::shape(t.lang, name),
                name,
                active,
            )
            .size(ARC_ITEM, ARC_ITEM)
            .absolute(x, y)
            .radius(14.0)
            .fill(bg)
            .border(1.0, border)
            .hover_fill(t.board.background_secondary_default)
            .opacity(opacity)
            .focus_ring(2.0, 0.0, t.board.border_focus_ring)
            .child(avatar::silhouette(shape, hex, 46.0))
            .on_press(move |s: &mut AppState| {
                s.settings.avatar_anim.arc_target = slot as f32;
                if s.frozen_now.is_some() {
                    s.settings.avatar_anim.arc_pos = slot as f32;
                }
                update(s, |chief| chief.avatar.shape = shape.id().into());
            }),
        );
    }
    track
}

fn colors(s: &AppState, t: &Tokens, current_hex: &str) -> El {
    let b = t.board;
    let is_custom = !is_preset_hex(current_hex);
    let mut swatches = row()
        .role("radiogroup")
        .label(texts::AVATAR_COLOR.get(t.lang))
        .center_y()
        .gap(4.0);
    for swatch in &SWATCHES {
        let active = swatch.hex.eq_ignore_ascii_case(current_hex);
        let name = swatch.label.get(t.lang);
        let hex = swatch.hex;
        let btn = option(
            format!("chief-color-{}", swatch.id),
            texts::color(t.lang, name),
            name,
            active,
        )
        .size(26.0, 26.0)
        .radius(13.0)
        .fill(hex_to_color(hex))
        .box_shadow(Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 1.0,
            color: Color::BLACK.alpha(0.08),
            inset: true,
        })
        .hover_scale(1.1)
        .on_press(move |s: &mut AppState| {
            s.settings.avatar_anim.color_open = false;
            s.settings.avatar_anim.hsb = hex_to_hsb(hex);
            s.settings.avatar_anim.hex_input = TextEdit::new(hex.to_uppercase());
            update(s, |chief| chief.avatar.color = hex.into());
        });
        swatches = swatches.child(marked(btn, active, t));
    }

    let custom_label = texts::CUSTOM_COLOR.get(t.lang);
    let custom_open = s.settings.avatar_anim.color_open;
    let well_base = el()
        .key(COLOR_WELL_KEY)
        .role("button")
        .label(custom_label)
        .help(custom_label)
        .expanded(custom_open)
        .size(26.0, 26.0)
        .radius(13.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hover_scale(1.1)
        .on_press(|s: &mut AppState| {
            let opening = !s.settings.avatar_anim.color_open;
            s.settings.avatar_anim.color_open = opening;
            if opening {
                let hex = resolve_hex(&s.client.state().settings.chief.avatar.color);
                s.settings.avatar_anim.hsb = hex_to_hsb(&hex);
                s.settings.avatar_anim.hex_input = TextEdit::new(hex.to_uppercase());
            }
        });
    let well = if is_custom {
        marked(well_base.fill(hex_to_color(current_hex)), true, t)
    } else {
        avatar::rainbow_fill(well_base.focus_ring(2.0, 2.0, b.border_focus_ring))
    };
    let well = if custom_open {
        well.portal(ui::POPOVERS, color_picker_popover(s, t, current_hex))
    } else {
        well
    };

    shadowed(
        row()
            .mt(4.0)
            .h(38.0)
            .px(6.0)
            .gap(4.0)
            .center_y()
            .radius(19.0)
            .fill(b.background_primary_default)
            .border(1.0, b.border_button_default)
            .child(swatches)
            .child(well),
        &b.shadow_xs,
    )
}

fn apply_hsb(s: &mut AppState, h: f32, sat: f32, bri: f32) {
    let h = h.rem_euclid(360.0);
    let sat = sat.clamp(0.0, 1.0);
    let bri = bri.clamp(0.0, 1.0);
    let hex = hsb_to_hex(h, sat, bri);
    s.settings.avatar_anim.hsb = (h, sat, bri);
    s.settings.avatar_anim.hex_input = TextEdit::new(hex.to_uppercase());
    update(s, |chief| chief.avatar.color = hex);
}

fn color_picker_popover(s: &AppState, t: &Tokens, current_hex: &str) -> El {
    let b = t.board;
    let (h, sat, bri) = s.settings.avatar_anim.hsb;
    let pure_hue = hsb_to_color(h, 1.0, 1.0);
    let current = hex_to_color(current_hex);

    let thumb = |fill: Color| {
        shadowed(
            el().size(16.0, 16.0)
                .radius(8.0)
                .fill(fill)
                .border(2.0, Color::WHITE),
            &[Shadow {
                x: 0.0,
                y: 2.0,
                blur: 4.0,
                spread: 0.0,
                color: Color::BLACK.alpha(0.22),
                inset: false,
            }],
        )
    };

    let area = el()
        .key("chief-color-area")
        .size(AREA_W, AREA_H)
        .radius(14.0)
        .clip_rounded(14.0)
        .fill(pure_hue)
        .cursor(Cursor::Crosshair)
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .linear_gradient(
                    FRAC_PI_2,
                    [(0.0, Color::WHITE), (1.0, Color::WHITE.alpha(0.0))],
                ),
        )
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .linear_gradient(PI, [(0.0, Color::BLACK.alpha(0.0)), (1.0, Color::BLACK)]),
        )
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(14.0)
                .border(1.0, Color::BLACK.alpha(0.08))
                .a11y_hidden(),
        )
        .child(
            thumb(current)
                .absolute(
                    (sat * AREA_W - 8.0).clamp(0.0, AREA_W - 16.0),
                    ((1.0 - bri) * AREA_H - 8.0).clamp(0.0, AREA_H - 16.0),
                )
                .a11y_hidden(),
        )
        .on_drag(|s: &mut AppState, drag: &mut Drag, _| {
            let sat = (drag.x / drag.w.max(1.0)).clamp(0.0, 1.0);
            let bri = (1.0 - drag.y / drag.h.max(1.0)).clamp(0.0, 1.0);
            let h = s.settings.avatar_anim.hsb.0;
            apply_hsb(s, h, sat, bri);
        });

    let hue_stops = [
        (0.0, hsb_to_color(0.0, 1.0, 1.0)),
        (1.0 / 6.0, hsb_to_color(60.0, 1.0, 1.0)),
        (2.0 / 6.0, hsb_to_color(120.0, 1.0, 1.0)),
        (3.0 / 6.0, hsb_to_color(180.0, 1.0, 1.0)),
        (4.0 / 6.0, hsb_to_color(240.0, 1.0, 1.0)),
        (5.0 / 6.0, hsb_to_color(300.0, 1.0, 1.0)),
        (1.0, hsb_to_color(360.0, 1.0, 1.0)),
    ];
    let hue_slider = el()
        .key("chief-color-hue")
        .size(AREA_W, SLIDER_H)
        .radius(SLIDER_H / 2.0)
        .linear_gradient(FRAC_PI_2, hue_stops)
        .cursor(Cursor::Pointer)
        .child(
            thumb(pure_hue)
                .absolute(
                    ((h / 360.0) * AREA_W - 8.0).clamp(0.0, AREA_W - 16.0),
                    (SLIDER_H - 16.0) * 0.5,
                )
                .a11y_hidden(),
        )
        .on_drag(|s: &mut AppState, drag: &mut Drag, _| {
            let hue = ((drag.x / drag.w.max(1.0)).clamp(0.0, 0.9999)) * 360.0;
            let (_, sat, bri) = s.settings.avatar_anim.hsb;
            apply_hsb(s, hue, sat, bri);
        });

    let hex_field = ui::input(
        t,
        &s.settings.avatar_anim.hex_input,
        mono(13.0, 500.0, 18.0, 0.02),
        texts::HEX_COLOR.get(t.lang),
        "#F8C48D",
    )
    .key("chief-color-hex")
    .w_full()
    .h(32.0)
    .px(10.0)
    .radius(10.0)
    .fill(b.background_tertiary_default)
    .on_edit(|s: &mut AppState| &mut s.settings.avatar_anim.hex_input)
    .on_input_change(|s: &mut AppState, _| commit_hex_input(s))
    .on_submit(|s: &mut AppState, _| commit_hex_input(s));

    let footer = row()
        .w_full()
        .center_y()
        .gap(8.0)
        .child(
            el().size(32.0, 32.0)
                .radius(16.0)
                .fill(current)
                .border(1.0, Color::BLACK.alpha(0.08))
                .a11y_hidden(),
        )
        .child(el().grow(1.0).min_w(0.0).child(hex_field));

    let pop = ui::popover(t, COLOR_PICKER_KEY, texts::CUSTOM_COLOR.get(t.lang))
        .w(248.0)
        .padding(10.0)
        .gap(10.0)
        .radius(20.0)
        .child(area)
        .child(hue_slider)
        .child(footer);
    let pop = ui::attach(
        pop,
        COLOR_WELL_KEY,
        Side::Bottom,
        Align::End,
        ui::POPOVER_GAP,
    );
    ui::dismissable(pop, COLOR_WELL_KEY, |s: &mut AppState, _| {
        s.settings.avatar_anim.color_open = false;
    })
}

fn commit_hex_input(s: &mut AppState) {
    let raw = s.settings.avatar_anim.hex_input.text.trim().to_string();
    let candidate = if raw.starts_with('#') {
        raw
    } else {
        format!("#{raw}")
    };
    if is_valid_hex(&candidate) {
        let lower = candidate.to_ascii_lowercase();
        s.settings.avatar_anim.hsb = hex_to_hsb(&lower);
        update(s, |chief| chief.avatar.color = lower);
    }
}

fn marked(option: El, active: bool, t: &Tokens) -> El {
    if active {
        option.outline(2.0, 2.0, t.board.border_focus_ring)
    } else {
        option.focus_ring(2.0, 2.0, t.board.border_focus_ring)
    }
}

fn provider_name(s: &AppState, id: &str) -> String {
    if let Some(p) = s
        .client
        .state()
        .providers
        .providers
        .iter()
        .find(|p| p.id == id)
        .filter(|p| !p.label.is_empty())
    {
        return ui::provider_label(&p.label);
    }
    ui::provider_label(id)
}

fn active_model_label(s: &AppState, id: &str) -> String {
    let state = s.client.state();
    if let Some(model) = state
        .settings
        .providers
        .iter()
        .find(|p| p.id == id)
        .map(|p| p.default_model.trim())
        .filter(|m| !m.is_empty())
    {
        return model.to_owned();
    }
    if let Some(model) = state
        .providers
        .providers
        .iter()
        .find(|p| p.id == id)
        .and_then(|p| p.models.first())
        .map(|m| m.trim())
        .filter(|m| !m.is_empty())
    {
        return model.to_owned();
    }
    provider_name(s, id)
}

fn form(s: &AppState, cx: &Cx<AppState>, t: &Tokens, chief: &Chief) -> El {
    let name = input(
        s,
        t,
        Field::ChiefName,
        "chief-name",
        texts::NAME.get(t.lang),
        false,
    );
    let provider_options: Vec<(String, String)> = provider_ids(s)
        .into_iter()
        .map(|id| {
            let label = provider_name(s, &id);
            (id, label)
        })
        .collect();
    let provider = select(
        s,
        cx,
        "chief-provider",
        texts::DEFAULT_PROVIDER.get(t.lang),
        &chief.provider,
        provider_options,
        |s, id| update(s, |chief| chief.provider = id.into()),
    )
    .leading_icon(|id, t| ui::provider_icon(t, id, 14.0))
    .build(t);

    let chosen_model = chosen_model(s, chief).to_owned();
    let mut model_choices = models_of(s, &chief.provider);
    if !chosen_model.is_empty() && !model_choices.contains(&chosen_model) {
        model_choices.push(chosen_model.clone());
    }
    let own_model = (String::new(), texts::OWN_MODEL.get(t.lang).into());
    let pid_for_model = chief.provider.clone();
    let model_select = select(
        s,
        cx,
        "chief-model",
        texts::DEFAULT_MODEL.get(t.lang),
        &chosen_model,
        std::iter::once(own_model).chain(named_by_id(model_choices)),
        move |s, model| {
            set_provider_config(s, &pid_for_model, |cfg| {
                cfg.default_model = model.to_owned()
            });
        },
    )
    .build(t);

    let reported_efforts = s
        .client
        .state()
        .providers
        .providers
        .iter()
        .find(|p| p.id == chief.provider)
        .map(|p| p.efforts.as_slice())
        .unwrap_or(&[]);
    let effort_options: Vec<(String, String)> =
        std::iter::once((String::new(), ui::effort_label(t.lang, "")))
            .chain(ui::effort_levels(reported_efforts).into_iter().map(|id| {
                let label = ui::effort_label(t.lang, &id);
                (id, label)
            }))
            .collect();
    let pid_for_effort = chief.provider.clone();
    let effort_select = select(
        s,
        cx,
        "chief-effort",
        texts::DEFAULT_EFFORT.get(t.lang),
        &chief.effort,
        effort_options,
        move |s, effort| {
            update(s, |chief| chief.effort = effort.into());
            set_provider_config(s, &pid_for_effort, |cfg| {
                cfg.default_effort = effort.to_owned()
            });
        },
    )
    .build(t);

    let instructions = area(
        s,
        t,
        Field::ChiefInstructions,
        "chief-instructions",
        texts::INSTRUCTIONS.get(t.lang),
        body_regular(),
        152.0,
    );
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(14.0)
        .child(two_columns(
            field(t, texts::NAME.get(t.lang), name),
            field(t, texts::DEFAULT_PROVIDER.get(t.lang), provider),
            190.0,
            12.0,
        ))
        .child(two_columns(
            field(t, texts::DEFAULT_MODEL.get(t.lang), model_select),
            field(t, texts::DEFAULT_EFFORT.get(t.lang), effort_select),
            190.0,
            12.0,
        ))
        .child(
            field(t, texts::INSTRUCTIONS.get(t.lang), instructions)
                .child(help(texts::INSTRUCTIONS_ABOUT.get(t.lang), t)),
        )
        .child(learning(s, cx, t, chief))
}

fn chosen_model<'a>(s: &'a AppState, chief: &Chief) -> &'a str {
    let mut providers = s.client.state().settings.providers.iter();
    let provider = providers.find(|p| p.id == chief.provider);
    provider.map_or("", |p| &p.default_model)
}

fn learning(s: &AppState, cx: &Cx<AppState>, t: &Tokens, chief: &Chief) -> El {
    let toggle_name = texts::LEARNING_TOGGLE.get(t.lang);
    let learning = &chief.self_learning;
    let off = !learning.enabled;
    let learning_providers: Vec<(String, String)> = provider_ids(s)
        .into_iter()
        .filter(|id| !models_of(s, id).is_empty())
        .map(|id| {
            let label = provider_name(s, &id);
            (id, label)
        })
        .collect();
    let provider = select(
        s,
        cx,
        "learning-provider",
        texts::LEARNING_PROVIDER.get(t.lang),
        &learning.provider,
        learning_providers,
        |s, id| {
            let models = models_of(s, id);
            update(s, |chief| {
                let learning = &mut chief.self_learning;
                learning.provider = id.into();
                if !models.contains(&learning.model) {
                    learning.model = models.into_iter().next().unwrap_or_default();
                }
            });
        },
    )
    .leading_icon(|id, t| ui::provider_icon(t, id, 14.0))
    .disabled(off)
    .build(t);
    let model = select(
        s,
        cx,
        "learning-model",
        texts::LEARNING_MODEL.get(t.lang),
        &learning.model,
        named_by_id(models_of(s, &learning.provider)),
        |s, id| update(s, |chief| chief.self_learning.model = id.into()),
    )
    .disabled(off)
    .build(t);
    let flip = toggle(t, "learning-toggle", toggle_name, !off, |s| {
        update(s, |chief| {
            chief.self_learning.enabled = !chief.self_learning.enabled
        });
    });
    let control = row()
        .center_y()
        .gap(8.0)
        .child(help(toggle_name, t).shrink().a11y_hidden())
        .child(flip);
    group(field_label(t, texts::LEARNING.get(t.lang)), control)
        .pt(16.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.board.separator_border)
        .border_layout()
        .child(two_columns(
            field(t, texts::PROVIDER.get(t.lang), provider),
            field(t, texts::MODEL.get(t.lang), model),
            190.0,
            12.0,
        ))
        .child(help(texts::LEARNING_ABOUT.get(t.lang), t).opacity(if off { 0.5 } else { 1.0 }))
}

fn provider_ids(s: &AppState) -> Vec<String> {
    s.client
        .state()
        .settings
        .providers
        .iter()
        .filter(|p| p.enabled)
        .map(|p| p.id.clone())
        .collect()
}

fn models_of(s: &AppState, provider: &str) -> Vec<String> {
    let listed = s.client.state().providers.providers.iter();
    let listed = listed
        .filter(|p| p.id == provider)
        .flat_map(|p| p.models.clone());
    let models: Vec<String> = listed.collect();
    if !models.is_empty() {
        return models;
    }
    let settings = &s.client.state().settings;
    let configured = settings.providers.iter().filter(|p| p.id == provider);
    configured
        .map(|p| p.default_model.clone())
        .filter(|model| !model.is_empty())
        .collect()
}
