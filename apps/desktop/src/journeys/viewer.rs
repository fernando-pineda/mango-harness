use mh_i18n::{Lang, Text, Units, ago};
use mh_protocol::journeys::{Comment, Journey, Reply, Screen};
use rune::{
    Color, Cursor, Cx, Drag, El, Icon, Key, KeyEvent, LineCap, MagnifyEvent, Phase, PointerButton,
    ScrollSpec, Shape, TextEdit, Tx, TxHandler, WheelEvent, auto_grow, canvas, canvas_with, col,
    el, icon, row, spacer, text, text_input,
};

use super::layout::{self, BoardLayout, NodeLayout};
use super::{DraftComment, ToolMode, actions, open_comments, preview, recipient_name, shot, texts};
use crate::app::{self, AppState};
use crate::panel;
use crate::theme::Tokens;
use crate::ui::{
    Button, ButtonKind, ButtonSize, ContextEntry, caption_1_medium, context_menu, icons, kbd, mono,
    sans, segment, segmented_control, shadowed,
};

pub const BACK_KEY: &str = "journey-back";
pub const REPLY_KEY: &str = "journey-reply";
pub const DRAFT_KEY: &str = "journey-comment-draft";

const BAR_H: f32 = 52.0;
const COMMENTS_W: f32 = 320.0;
const GRID: f32 = 24.0;
const MINIMAP_W: f32 = 160.0;
const MINIMAP_H: f32 = 96.0;
const COMPOSER_W: f32 = 296.0;
const COMPOSER_H: f32 = 176.0;

pub fn comment_key(comment: &str) -> String {
    format!("journey-comment-{comment}")
}

pub fn reply_button_key(comment: &str) -> String {
    format!("journey-reply-{comment}")
}

pub fn enlarge_key(screen: &str) -> String {
    format!("journey-enlarge-{screen}")
}

struct Stage {
    dark: bool,
    fill: Color,
    grid: Color,
    text: Color,
    muted: Color,
    border: Color,
    frame: Color,
    connector: Color,
    region_fill: Color,
    region_border: Color,
    chrome_bg: Color,
    chrome_border: Color,
    chrome_text: Color,
    chrome_muted: Color,
    active_pill_bg: Color,
    active_pill_fg: Color,
    shadow: (f32, f32, Color),
}

fn stage(s: &AppState) -> Stage {
    let dark = canvas_is_dark(s);
    if dark {
        Stage {
            dark,
            fill: Color::srgb(0x151515),
            grid: Color::WHITE.alpha(0.075),
            text: Color::srgb(0xe4e4e4),
            muted: Color::srgb(0x8d8d8d),
            border: Color::srgb(0x343434),
            frame: Color::srgb(0x1c1c1d),
            connector: Color::srgb(0x68686d),
            region_fill: Color::WHITE.alpha(0.03),
            region_border: Color::WHITE.alpha(0.11),
            chrome_bg: Color::srgb(0x232325),
            chrome_border: Color::WHITE.alpha(0.12),
            chrome_text: Color::srgb(0xf2f2f3),
            chrome_muted: Color::srgb(0x9b9ba0),
            active_pill_bg: Color::srgb(0xf5f5f5),
            active_pill_fg: Color::srgb(0x141416),
            shadow: (12.0, 28.0, Color::BLACK.alpha(0.32)),
        }
    } else {
        Stage {
            dark,
            fill: Color::srgb(0xf2f2f3),
            grid: Color::srgb(0x171717).alpha(0.075),
            text: Color::srgb(0x171717),
            muted: Color::srgb(0x6e6e73),
            border: Color::srgb(0xd8d8dc),
            frame: Color::WHITE,
            connector: Color::srgb(0xb0b0b8),
            region_fill: Color::BLACK.alpha(0.025),
            region_border: Color::BLACK.alpha(0.1),
            chrome_bg: Color::WHITE,
            chrome_border: Color::srgb(0xe2e2e6),
            chrome_text: Color::srgb(0x171717),
            chrome_muted: Color::srgb(0x6e6e73),
            active_pill_bg: Color::srgb(0x171719),
            active_pill_fg: Color::WHITE,
            shadow: (10.0, 24.0, Color::srgb(0x141419).alpha(0.1)),
        }
    }
}

pub fn view(s: &AppState, journey: &Journey, cx: &mut Cx<AppState>) -> El {
    let t = s.tokens();
    let window = cx.window_size();
    let comments_w = if s.journeys.comments_open {
        COMMENTS_W
    } else {
        0.0
    };
    let top_h = app::top_inset(s, cx);
    let size = (
        (window.0 - comments_w).max(240.0),
        (window.1 - top_h - BAR_H).max(200.0),
    );
    s.journeys.viewport.set(size);

    let st = stage(s);
    let board_layout = layout::build(s, journey, st.dark);
    if s.journeys.camera_journey.borrow().as_deref() != Some(journey.id.as_str()) {
        let mut cam = s.journeys.camera.get();
        cam.fit((board_layout.width, board_layout.height), size);
        s.journeys.camera.set(cam);
        *s.journeys.camera_journey.borrow_mut() = Some(journey.id.clone());
    }

    let preview_portal = s
        .journeys
        .preview
        .as_deref()
        .and_then(|screen_id| preview::view(&t, s, journey, screen_id, window));

    let mut content =
        row()
            .grow(1.0)
            .min_h(0.0)
            .child(board(&t, s, journey, &st, &board_layout, size));
    if s.journeys.comments_open {
        content = content.child(comments(&t, s, journey, s.now_ms(cx)));
    }

    col()
        .key("journey-viewer")
        .grow(1.0)
        .min_h(0.0)
        .on_key(handle_viewer_key)
        .child(bar(&t, s, journey))
        .child(content)
        .children(preview_portal)
}

fn handle_viewer_key(s: &mut AppState, e: &KeyEvent, _tx: &mut Tx) -> bool {
    if s.journeys.preview.is_some() || s.journeys.draft.is_some() || s.journeys.replying.is_some() {
        return false;
    }
    if e.mods.ctrl || e.mods.cmd || e.mods.alt {
        return false;
    }
    match &e.key {
        Key::Text(ch) if ch.eq_ignore_ascii_case("c") => {
            actions::set_mode(s, ToolMode::Comment);
            true
        }
        Key::Text(ch) if ch.eq_ignore_ascii_case("v") => {
            actions::set_mode(s, ToolMode::Select);
            true
        }
        Key::Text(ch) if ch.eq_ignore_ascii_case("h") => {
            actions::go_to_start(s);
            true
        }
        Key::Text(ch) if ch == "0" => {
            actions::fit(s);
            true
        }
        Key::Text(ch) if ch == "1" => {
            actions::reset_zoom(s);
            true
        }
        Key::Text(ch) if ch == "+" || ch == "=" => {
            actions::zoom(s, 1);
            true
        }
        Key::Text(ch) if ch == "-" => {
            actions::zoom(s, -1);
            true
        }
        _ => false,
    }
}

fn handle_board_key(s: &mut AppState, e: &KeyEvent, _tx: &mut Tx) -> bool {
    if s.journeys.preview.is_some() || s.journeys.draft.is_some() || s.journeys.replying.is_some() {
        return false;
    }
    if e.mods.ctrl || e.mods.cmd || e.mods.alt {
        return false;
    }
    let step = if e.mods.shift { 240.0 } else { 80.0 };
    match &e.key {
        Key::Text(ch) if ch == " " => {
            s.journeys.space_pan = true;
            true
        }
        Key::Left => {
            let mut cam = s.journeys.camera.get();
            cam.pan_by(step, 0.0);
            s.journeys.camera.set(cam);
            true
        }
        Key::Right => {
            let mut cam = s.journeys.camera.get();
            cam.pan_by(-step, 0.0);
            s.journeys.camera.set(cam);
            true
        }
        Key::Up => {
            let mut cam = s.journeys.camera.get();
            cam.pan_by(0.0, step);
            s.journeys.camera.set(cam);
            true
        }
        Key::Down => {
            let mut cam = s.journeys.camera.get();
            cam.pan_by(0.0, -step);
            s.journeys.camera.set(cam);
            true
        }
        _ => false,
    }
}

fn handle_key_up(s: &mut AppState, e: &KeyEvent, _tx: &mut Tx) -> bool {
    if matches!(&e.key, Key::Text(ch) if ch == " ") {
        s.journeys.space_pan = false;
        return true;
    }
    false
}

fn canvas_is_dark(s: &AppState) -> bool {
    s.journeys.dark.unwrap_or(s.dark())
}

fn bar(t: &Tokens, s: &AppState, journey: &Journey) -> El {
    let dark = canvas_is_dark(s);
    let back = row()
        .key(BACK_KEY)
        .role("button")
        .label(texts::BACK.get(t.lang))
        .h(30.0)
        .pl(6.0)
        .pr(9.0)
        .gap(6.0)
        .center_y()
        .radius(8.0)
        .hover(t.hover)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 2.0, t.blue)
        .on_press(actions::back)
        .child(
            icon(&icons::BACK, 18.0)
                .color(t.text_2)
                .group_color(t.text)
                .a11y_hidden(),
        )
        .child(
            text(texts::BACK.get(t.lang))
                .font(sans(11.5, 500.0, 16.7, 0.0))
                .color(t.text_2)
                .group_color(t.text)
                .a11y_hidden(),
        );
    let recipient = recipient_name(s, journey);
    let subtitle = [
        texts::platform(journey.platform).get(t.lang).into(),
        texts::screens(t.lang, journey.screens.len()),
        texts::status(journey.status).get(t.lang).into(),
        texts::to_recipient(t.lang, &recipient),
    ]
    .join(" · ");
    let heading = col()
        .gap(1.0)
        .shrink()
        .child(
            text(journey.title.clone())
                .role("heading")
                .font(sans(13.5, 600.0, 18.0, -0.01))
                .color(t.text)
                .truncate(),
        )
        .child(
            text(subtitle)
                .font(sans(10.5, 400.0, 14.0, 0.0))
                .color(t.muted)
                .truncate(),
        );
    let theme = |key: &str, label: Text, glyph, dark| {
        segment(
            t,
            format!("journey-theme-{key}"),
            label.get(t.lang),
            glyph,
            dark == canvas_is_dark(s),
        )
        .on_press(move |s: &mut AppState| s.journeys.dark = Some(dark))
    };
    let themes = segmented_control(
        t,
        "journey-theme",
        texts::THEME.get(t.lang),
        usize::from(!dark),
        vec![
            theme("dark", texts::DARK, &icons::MOON, true),
            theme("light", texts::LIGHT, &icons::SUN, false),
        ],
    );

    let open = open_comments(journey);
    let comments_toggle = row()
        .key("journey-comments-toggle")
        .role("button")
        .label(texts::COMMENTS.get(t.lang))
        .h(30.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(8.0)
        .fill(if s.journeys.comments_open {
            t.chip
        } else {
            Color::TRANSPARENT
        })
        .border(1.0, t.board.border_button_default)
        .hover(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 2.0, t.blue)
        .on_press(|s: &mut AppState| s.journeys.comments_open = !s.journeys.comments_open)
        .child(icon(&icons::CHAT, 15.0).color(t.text_2).a11y_hidden())
        .child(
            text(texts::COMMENTS.get(t.lang))
                .font(sans(11.5, 500.0, 16.0, 0.0))
                .color(t.text),
        )
        .children((open > 0).then(|| {
            el().h(18.0)
                .min_w(18.0)
                .px(5.0)
                .center()
                .radius(9.0)
                .fill(t.blue)
                .child(
                    text(open.to_string())
                        .font(mono(9.5, 600.0, 12.0, 0.0))
                        .color(Color::WHITE),
                )
        }));

    row()
        .h(BAR_H)
        .px(20.0)
        .gap(13.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.line)
        .child(back)
        .child(el().size(1.0, 20.0).fill(t.line).a11y_hidden())
        .child(heading)
        .child(spacer())
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(themes)
                .child(comments_toggle),
        )
}

fn board(
    t: &Tokens,
    s: &AppState,
    journey: &Journey,
    stage: &Stage,
    board_layout: &BoardLayout,
    size: (f32, f32),
) -> El {
    let cam = s.journeys.camera.get();
    let grid_color = stage.grid;
    let cam_x = cam.x;
    let cam_y = cam.y;
    let cam_scale = cam.scale;

    let bg_dots = canvas_with(move |[w, h], _| dots(w, h, cam_x, cam_y, cam_scale, grid_color))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .a11y_hidden();

    let edge_paths: Vec<Vec<[f32; 2]>> = board_layout
        .edges
        .iter()
        .map(|edge| {
            edge.points
                .iter()
                .map(|[wx, wy]| {
                    let (sx, sy) = cam.to_screen(*wx, *wy);
                    [sx, sy]
                })
                .collect()
        })
        .collect();
    let conn_color = stage.connector;
    let edges_layer = canvas_with(move |_, _| draw_edges(&edge_paths, cam_scale, conn_color))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .a11y_hidden();

    let regions_layer: Vec<El> = board_layout
        .regions
        .iter()
        .map(|region| {
            let [rx, ry, rw, rh] = region.rect;
            let (sx, sy) = cam.to_screen(rx, ry);
            let sw = rw * cam.scale;
            let sh = rh * cam.scale;
            let branch_id = region.branch_id.clone();
            el().key(format!("journey-region-{}", region.branch_id))
                .absolute(sx, sy)
                .size(sw, sh)
                .radius(14.0 * cam.scale.clamp(0.5, 1.2))
                .fill(stage.region_fill)
                .border(1.0, stage.region_border)
                .child(
                    row()
                        .w_full()
                        .px(12.0)
                        .pt(8.0)
                        .gap(8.0)
                        .center_y()
                        .child(
                            text(region.title.clone())
                                .font(sans(11.5, 600.0, 15.0, -0.01))
                                .color(stage.text)
                                .truncate(),
                        )
                        .child(
                            text(texts::screens(t.lang, region.screens))
                                .font(sans(10.5, 400.0, 14.0, 0.0))
                                .color(stage.muted),
                        )
                        .child(spacer())
                        .child(
                            el().key(format!("journey-region-close-{}", region.branch_id))
                                .role("button")
                                .label(texts::COLLAPSE_BRANCH.get(t.lang))
                                .size(22.0, 22.0)
                                .center()
                                .radius(6.0)
                                .hover(t.hover)
                                .cursor(Cursor::Pointer)
                                .on_press(move |s: &mut AppState| {
                                    actions::toggle_branch(s, branch_id.clone());
                                })
                                .child(icon(&icons::CLOSE, 13.0).color(stage.muted).a11y_hidden()),
                        ),
                )
        })
        .collect();

    let edge_labels: Vec<El> = board_layout
        .edges
        .iter()
        .enumerate()
        .filter_map(|(idx, edge)| {
            let label = edge.label.as_ref()?;
            let [wx, wy] = edge.label_at?;
            if cam.scale < 0.35 {
                return None;
            }
            let (sx, sy) = cam.to_screen(wx, wy);
            Some(
                row()
                    .key(format!("journey-edge-label-{idx}"))
                    .absolute((sx - 64.0).round(), (sy - 20.0).round())
                    .w(128.0)
                    .justify_center()
                    .a11y_hidden()
                    .child(
                        el().h(19.0)
                            .px(7.0)
                            .center()
                            .radius(10.0)
                            .fill(stage.chrome_bg)
                            .border(1.0, stage.chrome_border)
                            .child(
                                text(label.clone())
                                    .font(sans(9.5, 500.0, 12.0, 0.0))
                                    .color(stage.muted),
                            ),
                    ),
            )
        })
        .collect();

    let node_els: Vec<El> = board_layout
        .nodes
        .iter()
        .filter_map(|node_layout| {
            let screen = journey.screens.get(node_layout.index)?;
            Some(screen_node(t, s, journey, screen, node_layout, stage, cam))
        })
        .collect();

    let pin_composer = match &s.journeys.draft {
        Some(DraftComment::Pinned {
            screen,
            pin_x,
            pin_y,
        }) => board_layout
            .nodes
            .iter()
            .find(|n| n.id == *screen)
            .map(|node_layout| {
                let title = journey
                    .screens
                    .get(node_layout.index)
                    .map(|sc| sc.title.as_str())
                    .unwrap_or(screen.as_str());
                let (px, py) = cam.to_screen(
                    node_layout.x + *pin_x * node_layout.w,
                    node_layout.y + *pin_y * node_layout.frame_h,
                );
                let left = if px + 24.0 + COMPOSER_W <= size.0 - 12.0 {
                    px + 20.0
                } else {
                    (px - COMPOSER_W - 20.0).max(12.0)
                };
                let top = (py - 20.0).clamp(12.0, (size.1 - COMPOSER_H - 84.0).max(12.0));
                el().absolute(left, top)
                    .child(floating_composer(t, s, journey, title.to_string()))
            }),
        _ => None,
    };

    let marquee_el = s.journeys.marquee.map(|[mx, my, mw, mh]| {
        el().key("journey-marquee")
            .absolute(mx, my)
            .size(mw, mh)
            .radius(4.0)
            .fill(t.blue.alpha(0.12))
            .border(1.0, t.blue.alpha(0.75))
            .a11y_hidden()
    });

    let layout_nodes_for_drag = board_layout.nodes.clone();
    let cursor = if s.journeys.space_pan || s.journeys.drag_origin.is_some() {
        Cursor::Grabbing
    } else if s.journeys.mode == ToolMode::Select {
        Cursor::Default
    } else {
        Cursor::Grab
    };

    let jid_board = journey.id.clone();
    let lang_board = t.lang;
    let is_dark_board = stage.dark;
    el().key("journey-board")
        .w(size.0)
        .h_full()
        .clip_rounded(0.0)
        .fill(stage.fill)
        .cursor(cursor)
        .pointer_buttons([PointerButton::Middle])
        .on_secondary_press(move |s: &mut AppState, press, tx| {
            let jid = jid_board.clone();
            let entries = vec![
                ContextEntry::item("fit", texts::CTX_FIT.get(lang_board))
                    .icon(&icons::FULLSCREEN)
                    .symbol("arrow.up.left.and.arrow.down.right"),
                ContextEntry::item("home", texts::CTX_HOME.get(lang_board))
                    .icon(&icons::HOME)
                    .symbol("house"),
                ContextEntry::item("theme", texts::CTX_THEME.get(lang_board))
                    .icon(if is_dark_board {
                        &icons::SUN
                    } else {
                        &icons::MOON
                    })
                    .symbol("circle.lefthalf.filled"),
                ContextEntry::Separator,
                ContextEntry::item("delete", texts::DELETE_JOURNEY.get(lang_board))
                    .icon(&icons::DELETE)
                    .symbol("trash")
                    .destructive(),
            ];
            context_menu::open(
                s,
                press,
                entries,
                move |s, picked, _| match picked {
                    "fit" => actions::fit(s),
                    "home" => actions::go_to_start(s),
                    "theme" => {
                        let next = !canvas_is_dark(s);
                        s.journeys.dark = Some(next);
                    }
                    "delete" => {
                        s.nav.journeys = Some(crate::app::JourneysView::List);
                        s.client.send(mh_protocol::Command::Journeys(
                            mh_protocol::journeys::Command::Remove {
                                journey: jid.clone(),
                            },
                        ));
                    }
                    _ => {}
                },
                tx,
            );
        })
        .on_key(handle_board_key)
        .on_key_up(handle_key_up)
        .on_wheel(|s: &mut AppState, e: WheelEvent, _tx: &mut Tx| {
            let mut cam = s.journeys.camera.get();
            if e.mods.ctrl || e.mods.cmd {
                let factor = (-e.dy * 0.008).clamp(-0.6, 0.6).exp();
                cam.zoom_around(cam.scale * factor, e.x, e.y);
            } else {
                cam.pan_by(e.dx, e.dy);
            }
            s.journeys.camera.set(cam);
            true
        })
        .on_magnify(|s: &mut AppState, e: MagnifyEvent, _tx: &mut Tx| {
            let mut cam = s.journeys.camera.get();
            cam.zoom_around(cam.scale * (1.0 + e.delta), e.x, e.y);
            s.journeys.camera.set(cam);
            true
        })
        .on_drag(move |s: &mut AppState, d: &mut Drag, tx: &mut Tx| {
            let pan_mode = s.journeys.space_pan
                || tx.button() == PointerButton::Middle
                || s.journeys.mode == ToolMode::Comment;
            match d.phase {
                Phase::Down => {
                    if pan_mode {
                        let cam = s.journeys.camera.get();
                        s.journeys.drag_origin = Some((cam.x, cam.y));
                    } else {
                        s.journeys.marquee = Some([d.start_x, d.start_y, 0.0, 0.0]);
                    }
                }
                Phase::Move => {
                    if let Some((ox, oy)) = s.journeys.drag_origin {
                        let mut cam = s.journeys.camera.get();
                        cam.x = ox + d.dx;
                        cam.y = oy + d.dy;
                        s.journeys.camera.set(cam);
                    } else if s.journeys.marquee.is_some() {
                        let x0 = d.start_x.min(d.x);
                        let y0 = d.start_y.min(d.y);
                        let w = (d.x - d.start_x).abs();
                        let h = (d.y - d.start_y).abs();
                        s.journeys.marquee = Some([x0, y0, w, h]);
                        let cam = s.journeys.camera.get();
                        let (wx0, wy0) = cam.to_world(x0, y0);
                        let area = [wx0, wy0, w / cam.scale, h / cam.scale];
                        s.journeys.selected = layout::frames_in(&layout_nodes_for_drag, area);
                    }
                }
                Phase::Up => {
                    let was_click = !d.cancelled && d.dx.hypot(d.dy) < 4.0;
                    s.journeys.drag_origin = None;
                    s.journeys.marquee = None;
                    if was_click {
                        if s.journeys.mode == ToolMode::Select {
                            s.journeys.selected.clear();
                        }
                        s.journeys.draft = None;
                    }
                }
            }
        })
        .child(bg_dots)
        .children(regions_layer)
        .child(edges_layer)
        .children(node_els)
        .children(edge_labels)
        .children(marquee_el)
        .children(pin_composer)
        .child(minimap(t, s, stage, board_layout, size))
        .child(dock(t, s, journey, stage))
        .child(nav_controls(t, s, stage))
}

fn dots(width: f32, height: f32, cam_x: f32, cam_y: f32, scale: f32, ink: Color) -> Shape {
    let step = (GRID * scale).clamp(14.0, 44.0);
    let ox = cam_x.rem_euclid(step);
    let oy = cam_y.rem_euclid(step);
    let cols = ((width - ox) / step).ceil().max(0.0) as u32 + 1;
    let rows = ((height - oy) / step).ceil().max(0.0) as u32 + 1;
    let mut shape = Shape::with_capacity((cols * rows) as usize);
    for r in 0..rows {
        let y = oy + r as f32 * step;
        if y < -2.0 || y > height + 2.0 {
            continue;
        }
        for c in 0..cols {
            let x = ox + c as f32 * step;
            if x < -2.0 || x > width + 2.0 {
                continue;
            }
            shape = shape.rounded_rect([x - 1.0, y - 1.0, 2.0, 2.0], 1.0, ink);
        }
    }
    shape
}

fn draw_edges(paths: &[Vec<[f32; 2]>], scale: f32, ink: Color) -> Shape {
    let stroke_w = (1.5 * scale).clamp(1.0, 2.4);
    let head = (6.0 * scale).clamp(4.0, 9.0);
    let mut shape = Shape::new();
    for pts in paths {
        if pts.len() < 2 {
            continue;
        }
        shape = shape.stroke(pts.clone(), stroke_w, ink);
        let prev = pts[pts.len() - 2];
        let last = pts[pts.len() - 1];
        let dx = last[0] - prev[0];
        let dy = last[1] - prev[1];
        let len = dx.hypot(dy).max(0.001);
        let ux = dx / len;
        let uy = dy / len;
        let px = -uy;
        let py = ux;
        let tip = last;
        let left = [
            tip[0] - ux * head + px * head * 0.65,
            tip[1] - uy * head + py * head * 0.65,
        ];
        let right = [
            tip[0] - ux * head - px * head * 0.65,
            tip[1] - uy * head - py * head * 0.65,
        ];
        shape = shape.line(left, tip, stroke_w, LineCap::Round, ink).line(
            right,
            tip,
            stroke_w,
            LineCap::Round,
            ink,
        );
    }
    shape
}

fn screen_node(
    t: &Tokens,
    s: &AppState,
    journey: &Journey,
    screen: &Screen,
    node_layout: &NodeLayout,
    stage: &Stage,
    cam: super::camera::Camera,
) -> El {
    let k = cam.scale;
    let (sx, sy) = cam.to_screen(node_layout.x, node_layout.y);
    let frame_w = (node_layout.w * k).max(24.0);
    let frame_h = (node_layout.frame_h * k).max(24.0);
    let path = shot(screen, stage.dark);
    let selected = s.journeys.selected.iter().any(|id| id == &screen.id);

    let inner_w = (frame_w - 2.0).max(16.0);
    let inner_h = (frame_h - 2.0).max(16.0);
    let art = path.map(|p| panel::image(s, p, inner_w, inner_h).radius(9.0));

    let mut pinned_comments: Vec<(usize, &Comment)> = Vec::new();
    let mut bulk_comments: Vec<(usize, &Comment)> = Vec::new();
    for (num_idx, c) in journey.comments.iter().enumerate() {
        if c.resolved {
            continue;
        }
        let number = num_idx + 1;
        if !c.bulk && c.screen == screen.id {
            pinned_comments.push((number, c));
        } else if c.target_screens().contains(&screen.id.as_str()) {
            bulk_comments.push((number, c));
        }
    }

    let draft_pin = match &s.journeys.draft {
        Some(DraftComment::Pinned {
            screen: draft_screen,
            pin_x,
            pin_y,
        }) if draft_screen == &screen.id => Some((*pin_x, *pin_y)),
        _ => None,
    };

    let screen_id_drag = screen.id.clone();
    let frame_cursor = if s.journeys.space_pan {
        Cursor::Grab
    } else if s.journeys.mode == ToolMode::Comment {
        Cursor::Crosshair
    } else {
        Cursor::Pointer
    };
    let (sy_sh, blur_sh, shade) = stage.shadow;
    let border_color = if selected { t.blue } else { stage.border };
    let border_w = if selected { 2.0 } else { 1.0 };

    let sid_ctx = screen.id.clone();
    let lang_scr = t.lang;
    let is_dark_scr = stage.dark;
    let mut frame = el()
        .key(format!("journey-screen-frame-{}", screen.id))
        .size(frame_w, frame_h)
        .radius(10.0)
        .fill(stage.frame)
        .border(border_w, border_color)
        .border_layout()
        .shadow(sy_sh * k.min(1.2), blur_sh * k.min(1.2), shade)
        .cursor(frame_cursor)
        .on_secondary_press(move |s: &mut AppState, press, tx| {
            let sid = sid_ctx.clone();
            let entries = vec![
                ContextEntry::item("preview", texts::CTX_PREVIEW.get(lang_scr))
                    .icon(&icons::EXPAND)
                    .symbol("eye"),
                ContextEntry::item("comment", texts::CTX_COMMENT.get(lang_scr))
                    .icon(&icons::CHAT)
                    .symbol("plus.bubble"),
                ContextEntry::item("theme", texts::CTX_THEME.get(lang_scr))
                    .icon(if is_dark_scr {
                        &icons::SUN
                    } else {
                        &icons::MOON
                    })
                    .symbol("circle.lefthalf.filled"),
                ContextEntry::Separator,
                ContextEntry::item("copy_id", texts::CTX_COPY_SCREEN.get(lang_scr))
                    .icon(&icons::COPY)
                    .symbol("doc.on.doc"),
            ];
            context_menu::open(
                s,
                press,
                entries,
                move |s, picked, tx| match picked {
                    "preview" => s.journeys.preview = Some(sid.clone()),
                    "comment" => {
                        s.journeys.draft = Some(DraftComment::Pinned {
                            screen: sid.clone(),
                            pin_x: 0.5,
                            pin_y: 0.5,
                        });
                    }
                    "theme" => {
                        let next = !canvas_is_dark(s);
                        s.journeys.dark = Some(next);
                    }
                    "copy_id" => {
                        tx.copy_then(sid.clone(), |_: &mut AppState, _, _| {});
                    }
                    _ => {}
                },
                tx,
            );
        })
        .on_drag(
            move |s: &mut AppState, d: &mut Drag, tx: &mut Tx| match d.phase {
                Phase::Down => {
                    let cam = s.journeys.camera.get();
                    s.journeys.drag_origin = Some((cam.x, cam.y));
                }
                Phase::Move => {
                    if let Some((ox, oy)) = s.journeys.drag_origin
                        && d.dx.hypot(d.dy) >= 4.0
                    {
                        let mut cam = s.journeys.camera.get();
                        cam.x = ox + d.dx;
                        cam.y = oy + d.dy;
                        s.journeys.camera.set(cam);
                    }
                }
                Phase::Up => {
                    let was_click = !d.cancelled && d.dx.hypot(d.dy) < 4.0;
                    s.journeys.drag_origin = None;
                    if !was_click {
                        return;
                    }
                    if d.clicks >= 2 {
                        actions::open_preview(s, screen_id_drag.clone(), tx);
                    } else if s.journeys.mode == ToolMode::Select {
                        let additive = d.press_mods.shift || d.press_mods.cmd || d.press_mods.ctrl;
                        actions::toggle_select_screen(s, screen_id_drag.clone(), additive);
                    } else {
                        let px = (d.x / d.w.max(1.0)).clamp(0.0, 1.0);
                        let py = (d.y / d.h.max(1.0)).clamp(0.0, 1.0);
                        actions::start_pin(s, screen_id_drag.clone(), px, py, tx);
                    }
                }
            },
        )
        .children(art);

    if selected {
        frame = frame.child(
            el().absolute(8.0, 8.0)
                .size(20.0, 20.0)
                .center()
                .radius(10.0)
                .fill(t.blue)
                .a11y_hidden()
                .child(icon(&icons::CHECK, 12.0).color(Color::WHITE)),
        );
    }

    if path.is_some() && frame_w >= 80.0 {
        let preview_id = screen.id.clone();
        let enlarge = el()
            .key(enlarge_key(&screen.id))
            .role("button")
            .label(format!(
                "{} {}",
                texts::ENLARGE_SCREEN.get(t.lang),
                screen.title
            ))
            .absolute((frame_w - 32.0).max(4.0), 6.0)
            .size(24.0, 24.0)
            .center()
            .radius(7.0)
            .fill(stage.chrome_bg.alpha(0.92))
            .border(1.0, stage.chrome_border)
            .hover(t.hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 2.0, t.blue)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                actions::open_preview(s, preview_id.clone(), tx);
            })
            .child(
                icon(&icons::EXPAND, 13.0)
                    .color(stage.chrome_text)
                    .a11y_hidden(),
            );
        frame = frame.child(enlarge);
    }

    if !bulk_comments.is_empty() {
        let badges: Vec<El> = bulk_comments
            .iter()
            .map(|(num, c)| {
                let cid = c.id.clone();
                let focused = s.journeys.focused.as_deref() == Some(c.id.as_str());
                el().key(format!("journey-bulk-pin-{}-{}", screen.id, c.id))
                    .role("button")
                    .label(texts::pin(t.lang, &screen.title, &c.body))
                    .size(20.0, 20.0)
                    .center()
                    .radius(10.0)
                    .fill(if focused {
                        t.blue
                    } else {
                        Color::srgb(0x2b7fff)
                    })
                    .border(1.5, stage.frame)
                    .cursor(Cursor::Pointer)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        actions::focus_comment(s, cid.clone(), None, tx);
                    })
                    .child(
                        text(num.to_string())
                            .font(mono(9.0, 600.0, 10.0, 0.0))
                            .color(Color::WHITE),
                    )
            })
            .collect();
        frame = frame.child(
            row()
                .absolute(8.0, (frame_h - 28.0).max(4.0))
                .gap(4.0)
                .children(badges),
        );
    }

    for (num, c) in pinned_comments {
        frame = frame.child(pin(t, s, stage, screen, c, num, (inner_w, inner_h)));
    }

    if let Some((px, py)) = draft_pin {
        let next_num = journey.comments.len() + 1;
        frame = frame.child(
            el().key("journey-draft-pin")
                .absolute(px * inner_w - 11.0, py * inner_h - 11.0)
                .size(22.0, 22.0)
                .center()
                .radius(11.0)
                .fill(t.blue)
                .border(2.0, Color::WHITE)
                .shadow(4.0, 12.0, Color::BLACK.alpha(0.35))
                .a11y_hidden()
                .child(
                    text(next_num.to_string())
                        .font(mono(9.5, 600.0, 10.0, 0.0))
                        .color(Color::WHITE),
                ),
        );
    }

    let branch_pills: Vec<El> = journey
        .branches
        .iter()
        .filter(|b| b.from == screen.id)
        .map(|branch| {
            let expanded = s.journeys.expanded_branches.contains(&branch.id);
            let bid = branch.id.clone();
            let label = if branch.action.trim().is_empty() {
                branch.title.clone()
            } else {
                branch.action.clone()
            };
            row()
                .key(format!("journey-branch-{}", branch.id))
                .role("button")
                .label(label.clone())
                .mt(6.0)
                .h(26.0)
                .px(9.0)
                .gap(5.0)
                .center_y()
                .radius(13.0)
                .fill(if expanded {
                    t.blue.alpha(0.14)
                } else {
                    stage.chrome_bg
                })
                .border(
                    1.0,
                    if expanded {
                        t.blue.alpha(0.5)
                    } else {
                        stage.chrome_border
                    },
                )
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(move |s: &mut AppState| actions::toggle_branch(s, bid.clone()))
                .child(
                    icon(&icons::BRANCH, 12.0)
                        .color(if expanded { t.blue } else { stage.muted })
                        .a11y_hidden(),
                )
                .child(
                    text(format!("{label} ({})", branch.screens.len()))
                        .font(sans(10.5, 500.0, 14.0, 0.0))
                        .color(if expanded { t.blue } else { stage.text })
                        .truncate(),
                )
        })
        .collect();

    let title_font = (11.5 * k.clamp(0.75, 1.15)).round();
    let num_font = (9.5 * k.clamp(0.75, 1.15)).round();

    col()
        .key(format!("journey-screen-{}", screen.id))
        .role("group")
        .label(screen.title.clone())
        .absolute(sx.round(), sy.round())
        .w(frame_w)
        .child(frame)
        .child(
            row()
                .pt(7.0)
                .px(2.0)
                .gap(6.0)
                .center_y()
                .child(
                    text(format!("{:02}", node_layout.index + 1))
                        .font(mono(num_font, 400.0, num_font + 4.0, -0.02))
                        .color(stage.muted)
                        .opacity(0.82),
                )
                .child(
                    text(screen.title.clone())
                        .font(sans(title_font, 500.0, title_font + 5.0, -0.004))
                        .color(stage.text)
                        .truncate(),
                ),
        )
        .children(branch_pills)
}

fn pin(
    t: &Tokens,
    s: &AppState,
    stage: &Stage,
    screen: &Screen,
    comment: &Comment,
    number: usize,
    inner: (f32, f32),
) -> El {
    let id = comment.id.clone();
    let focused = s.journeys.focused.as_deref() == Some(comment.id.as_str());
    let pending = !comment.by_agent && !comment.delivered;
    let fill = if focused {
        Color::srgb(0x155dfc)
    } else {
        t.blue
    };
    let tail = Shape::new().fill(vec![[0.0, 0.0], [8.0, 0.0], [4.0, 6.0]], fill);
    el().key(format!("journey-pin-{}", comment.id))
        .role("button")
        .label(texts::pin(t.lang, &screen.title, &comment.body))
        .absolute(
            comment.pin_x * inner.0 - 11.0,
            comment.pin_y * inner.1 - 11.0,
        )
        .size(22.0, 22.0)
        .center()
        .radius(11.0)
        .fill(fill)
        .border(
            2.0,
            if pending {
                Color::srgb(0xffb703)
            } else {
                stage.frame
            },
        )
        .shadow(4.0, 10.0, Color::BLACK.alpha(0.3))
        .hover_scale(1.08)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 2.0, t.blue)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            actions::focus_comment(s, id.clone(), None, tx);
        })
        .child(
            text(number.to_string())
                .font(mono(9.5, 600.0, 9.5, 0.0))
                .color(Color::WHITE)
                .a11y_hidden(),
        )
        .child(
            canvas(tail)
                .size(8.0, 6.0)
                .absolute(7.0, 20.0)
                .a11y_hidden(),
        )
}

fn minimap(
    t: &Tokens,
    s: &AppState,
    stage: &Stage,
    board_layout: &BoardLayout,
    viewport: (f32, f32),
) -> El {
    let cam = s.journeys.camera.get();
    let world_w = board_layout.width.max(1.0);
    let world_h = board_layout.height.max(1.0);
    let pad = 8.0;
    let map_scale = ((MINIMAP_W - pad * 2.0) / world_w).min((MINIMAP_H - pad * 2.0) / world_h);
    let ox = (MINIMAP_W - world_w * map_scale) * 0.5;
    let oy = (MINIMAP_H - world_h * map_scale) * 0.5;

    let regions: Vec<[f32; 4]> = board_layout.regions.iter().map(|r| r.rect).collect();
    let nodes: Vec<[f32; 4]> = board_layout
        .nodes
        .iter()
        .map(|n| [n.x, n.y, n.w, n.frame_h])
        .collect();
    let edges: Vec<Vec<[f32; 2]>> = board_layout
        .edges
        .iter()
        .map(|e| e.points.clone())
        .collect();
    let dark = stage.dark;

    let map_canvas = canvas_with(move |_, _| {
        let mut shape = Shape::new();
        let reg_col = if dark {
            Color::WHITE.alpha(0.06)
        } else {
            Color::BLACK.alpha(0.04)
        };
        let edge_col = if dark {
            Color::WHITE.alpha(0.18)
        } else {
            Color::BLACK.alpha(0.12)
        };
        let node_col = if dark {
            Color::WHITE.alpha(0.24)
        } else {
            Color::BLACK.alpha(0.16)
        };
        let vp_fill = if dark {
            Color::WHITE.alpha(0.08)
        } else {
            Color::BLACK.alpha(0.05)
        };
        let vp_stroke = if dark {
            Color::WHITE.alpha(0.45)
        } else {
            Color::BLACK.alpha(0.32)
        };
        for [rx, ry, rw, rh] in &regions {
            shape = shape.rounded_rect(
                [
                    ox + rx * map_scale,
                    oy + ry * map_scale,
                    (rw * map_scale).max(4.0),
                    (rh * map_scale).max(4.0),
                ],
                3.0,
                reg_col,
            );
        }
        for pts in &edges {
            if pts.len() >= 2 {
                let mapped: Vec<[f32; 2]> = pts
                    .iter()
                    .map(|[x, y]| [ox + x * map_scale, oy + y * map_scale])
                    .collect();
                shape = shape.stroke(mapped, 0.8, edge_col);
            }
        }
        for [nx, ny, nw, nh] in &nodes {
            shape = shape.rounded_rect(
                [
                    ox + nx * map_scale,
                    oy + ny * map_scale,
                    (nw * map_scale).max(2.5),
                    (nh * map_scale).max(2.5),
                ],
                2.0,
                node_col,
            );
        }
        let vx = ox + (-cam.x / cam.scale) * map_scale;
        let vy = oy + (-cam.y / cam.scale) * map_scale;
        let vw = ((viewport.0 / cam.scale) * map_scale).max(8.0);
        let vh = ((viewport.1 / cam.scale) * map_scale).max(8.0);
        let vx = vx.clamp(2.0, MINIMAP_W - 10.0);
        let vy = vy.clamp(2.0, MINIMAP_H - 10.0);
        let vw = vw.min(MINIMAP_W - vx - 2.0).max(8.0);
        let vh = vh.min(MINIMAP_H - vy - 2.0).max(8.0);
        shape = shape.rounded_rect([vx, vy, vw, vh], 3.0, vp_fill);
        shape = shape.stroke(
            vec![
                [vx, vy],
                [vx + vw, vy],
                [vx + vw, vy + vh],
                [vx, vy + vh],
                [vx, vy],
            ],
            1.0,
            vp_stroke,
        );
        shape
    })
    .size(MINIMAP_W, MINIMAP_H);

    let container = el()
        .key("journey-minimap")
        .role("region")
        .label(texts::MINIMAP.get(t.lang))
        .pin(Some(16.0), None, None, Some(16.0))
        .size(MINIMAP_W, MINIMAP_H)
        .radius(14.0)
        .clip_rounded(14.0)
        .fill(stage.chrome_bg)
        .border(1.0, stage.chrome_border)
        .cursor(Cursor::Pointer)
        .on_press(TxHandler::any(|tx| tx.live_only()))
        .on_drag(move |s: &mut AppState, d: &mut Drag, _tx: &mut Tx| {
            if matches!(d.phase, Phase::Down | Phase::Move) {
                let wx = (d.x - ox) / map_scale.max(0.0001);
                let wy = (d.y - oy) / map_scale.max(0.0001);
                let mut cam = s.journeys.camera.get();
                cam.center_on(wx, wy, s.journeys.viewport.get());
                s.journeys.camera.set(cam);
            }
        })
        .child(map_canvas);

    shadowed(container, &t.board.shadow_dropdown)
}

fn dock(t: &Tokens, s: &AppState, journey: &Journey, stage: &Stage) -> El {
    let mode = s.journeys.mode;
    let pending = journey.pending_owner_updates();
    let selected_len = s.journeys.selected.len();
    let journey_id = journey.id.clone();

    let bulk_overlay = match &s.journeys.draft {
        Some(DraftComment::Bulk { screens }) => Some(floating_composer(
            t,
            s,
            journey,
            texts::screens(t.lang, screens.len()),
        )),
        _ if selected_len > 0 => {
            let bar = row()
                .key("journey-selection-bar")
                .h(38.0)
                .px(10.0)
                .gap(8.0)
                .center_y()
                .radius(19.0)
                .fill(stage.chrome_bg)
                .border(1.0, stage.chrome_border)
                .on_press(TxHandler::any(|tx| tx.live_only()))
                .child(
                    text(texts::selected_count(t.lang, selected_len))
                        .font(sans(11.5, 500.0, 16.0, 0.0))
                        .color(stage.chrome_muted),
                )
                .child(
                    row()
                        .key("journey-bulk-start")
                        .role("button")
                        .label(texts::comment_on_frames(t.lang, selected_len))
                        .h(28.0)
                        .px(10.0)
                        .gap(6.0)
                        .center_y()
                        .radius(14.0)
                        .fill(t.blue)
                        .cursor(Cursor::Pointer)
                        .focusable(true)
                        .on_press(actions::start_bulk)
                        .child(icon(&icons::CHAT, 14.0).color(Color::WHITE).a11y_hidden())
                        .child(
                            text(texts::comment_on_frames(t.lang, selected_len))
                                .font(sans(11.5, 500.0, 15.0, 0.0))
                                .color(Color::WHITE),
                        ),
                )
                .child(
                    el().key("journey-bulk-clear")
                        .role("button")
                        .label(texts::CLEAR_SELECTION.get(t.lang))
                        .size(26.0, 26.0)
                        .center()
                        .radius(13.0)
                        .hover(t.hover)
                        .cursor(Cursor::Pointer)
                        .on_press(|s: &mut AppState| s.journeys.selected.clear())
                        .child(
                            icon(&icons::CLOSE, 14.0)
                                .color(stage.chrome_muted)
                                .a11y_hidden(),
                        ),
                );
            Some(shadowed(bar, &t.board.shadow_dropdown))
        }
        _ => None,
    };

    let tool_pill = |key: &str,
                     label: &str,
                     glyph: &'static Icon,
                     shortcut: &str,
                     active: bool,
                     target: ToolMode| {
        let fg = if active {
            stage.active_pill_fg
        } else {
            stage.chrome_text
        };
        let mut pill = row()
            .key(key.to_string())
            .role("button")
            .label(label.to_string())
            .h(34.0)
            .px(12.0)
            .gap(7.0)
            .center_y()
            .radius(17.0)
            .fill(if active {
                stage.active_pill_bg
            } else {
                Color::TRANSPARENT
            })
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 2.0, t.blue)
            .on_press(move |s: &mut AppState| actions::set_mode(s, target))
            .child(icon(glyph, 15.0).color(fg).a11y_hidden())
            .child(
                text(label.to_string())
                    .font(sans(12.0, 500.0, 16.0, 0.0))
                    .color(fg),
            )
            .child(if active {
                el().px(5.0)
                    .py(1.5)
                    .center()
                    .radius(5.0)
                    .fill(stage.active_pill_fg.alpha(0.16))
                    .child(
                        text(shortcut.to_string())
                            .font(mono(9.5, 600.0, 12.0, 0.0))
                            .color(stage.active_pill_fg.alpha(0.85)),
                    )
            } else {
                kbd(t, shortcut)
            });
        if !active {
            pill = pill.hover(t.hover);
        }
        pill
    };

    let send_enabled = pending > 0;
    let send_fg = if send_enabled {
        Color::WHITE
    } else {
        stage.chrome_muted
    };
    let send_btn = row()
        .key("journey-send-comments")
        .role("button")
        .label(texts::SEND_COMMENTS.get(t.lang))
        .h(34.0)
        .px(12.0)
        .gap(7.0)
        .center_y()
        .radius(17.0)
        .fill(if send_enabled {
            t.blue
        } else {
            Color::TRANSPARENT
        })
        .opacity(if send_enabled { 1.0 } else { 0.55 })
        .cursor(if send_enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .disabled(!send_enabled)
        .focusable(send_enabled)
        .focus_ring(2.0, 2.0, t.blue)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            actions::send_comments(s, journey_id.clone(), tx);
        })
        .child(icon(&icons::SEND_PLANE, 15.0).color(send_fg).a11y_hidden())
        .child(
            text(texts::SEND_COMMENTS.get(t.lang))
                .font(sans(12.0, 500.0, 16.0, 0.0))
                .color(send_fg),
        )
        .children(send_enabled.then(|| {
            el().h(18.0)
                .min_w(18.0)
                .px(5.0)
                .center()
                .radius(9.0)
                .fill(Color::WHITE.alpha(0.24))
                .child(
                    text(pending.to_string())
                        .font(mono(9.5, 700.0, 12.0, 0.0))
                        .color(Color::WHITE),
                )
        }));

    let toolbar = shadowed(
        row()
            .key("journey-dock")
            .role("toolbar")
            .label(texts::CANVAS_TOOLS.get(t.lang))
            .h(44.0)
            .px(5.0)
            .gap(4.0)
            .center_y()
            .radius(22.0)
            .fill(stage.chrome_bg)
            .border(1.0, stage.chrome_border)
            .on_press(TxHandler::any(|tx| tx.live_only()))
            .child(tool_pill(
                "journey-tool-comment",
                texts::TOOL_COMMENT.get(t.lang),
                &icons::CHAT,
                "C",
                mode == ToolMode::Comment,
                ToolMode::Comment,
            ))
            .child(tool_pill(
                "journey-tool-select",
                texts::TOOL_SELECT.get(t.lang),
                &icons::POINTER,
                "V",
                mode == ToolMode::Select,
                ToolMode::Select,
            ))
            .child(
                el().mx(2.0)
                    .size(1.0, 20.0)
                    .fill(stage.chrome_border)
                    .a11y_hidden(),
            )
            .child(send_btn),
        &t.board.shadow_dropdown,
    );

    row()
        .pin(Some(0.0), None, Some(0.0), Some(16.0))
        .justify_center()
        .child(
            col()
                .gap(8.0)
                .items_center()
                .children(bulk_overlay)
                .child(toolbar),
        )
}

fn nav_controls(t: &Tokens, s: &AppState, stage: &Stage) -> El {
    let zoom_pct = s.journeys.zoom();

    let start_btn = shadowed(
        row()
            .key("journey-go-start")
            .role("button")
            .label(texts::GO_START_TIP.get(t.lang))
            .help(texts::GO_START_TIP.get(t.lang))
            .h(36.0)
            .px(11.0)
            .gap(6.0)
            .center_y()
            .radius(18.0)
            .fill(stage.chrome_bg)
            .border(1.0, stage.chrome_border)
            .hover(t.hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 2.0, t.blue)
            .on_press(actions::go_to_start)
            .child(
                icon(&icons::HOME, 14.0)
                    .color(stage.chrome_text)
                    .a11y_hidden(),
            )
            .child(
                text(texts::GO_START.get(t.lang))
                    .font(sans(11.5, 500.0, 15.0, 0.0))
                    .color(stage.chrome_text),
            ),
        &t.board.shadow_dropdown,
    );

    let zoom_pill = shadowed(
        row()
            .role("group")
            .label(texts::ZOOM.get(t.lang))
            .h(36.0)
            .px(4.0)
            .gap(2.0)
            .center_y()
            .radius(18.0)
            .fill(stage.chrome_bg)
            .border(1.0, stage.chrome_border)
            .on_press(TxHandler::any(|tx| tx.live_only()))
            .child(
                el().key("journey-zoom-out")
                    .role("button")
                    .label(texts::ZOOM_OUT.get(t.lang))
                    .size(28.0, 28.0)
                    .center()
                    .radius(14.0)
                    .hover(t.hover)
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .on_press(|s: &mut AppState| actions::zoom(s, -1))
                    .child(
                        icon(&icons::MINUS, 14.0)
                            .color(stage.chrome_text)
                            .a11y_hidden(),
                    ),
            )
            .child(
                el().key("journey-zoom")
                    .role("button")
                    .label(texts::ZOOM_RESET.get(t.lang))
                    .h(28.0)
                    .min_w(46.0)
                    .px(6.0)
                    .center()
                    .radius(14.0)
                    .hover(t.hover)
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .on_press(actions::reset_zoom)
                    .child(
                        text(format!("{zoom_pct}%"))
                            .font(caption_1_medium())
                            .color(stage.chrome_text),
                    ),
            )
            .child(
                el().key("journey-zoom-in")
                    .role("button")
                    .label(texts::ZOOM_IN.get(t.lang))
                    .size(28.0, 28.0)
                    .center()
                    .radius(14.0)
                    .hover(t.hover)
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .on_press(|s: &mut AppState| actions::zoom(s, 1))
                    .child(
                        icon(&icons::PLUS, 14.0)
                            .color(stage.chrome_text)
                            .a11y_hidden(),
                    ),
            ),
        &t.board.shadow_dropdown,
    );

    let fit_btn = shadowed(
        el().key("journey-fit")
            .role("button")
            .label(texts::FIT_SCREEN.get(t.lang))
            .help(texts::FIT_SCREEN.get(t.lang))
            .size(36.0, 36.0)
            .center()
            .radius(18.0)
            .fill(stage.chrome_bg)
            .border(1.0, stage.chrome_border)
            .hover(t.hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 2.0, t.blue)
            .on_press(actions::fit)
            .child(
                icon(&icons::FULLSCREEN, 15.0)
                    .color(stage.chrome_text)
                    .a11y_hidden(),
            ),
        &t.board.shadow_dropdown,
    );

    row()
        .pin(None, None, Some(16.0), Some(16.0))
        .gap(8.0)
        .center_y()
        .child(start_btn)
        .child(zoom_pill)
        .child(fit_btn)
}

fn floating_composer(t: &Tokens, s: &AppState, journey: &Journey, heading: String) -> El {
    let journey_submit = journey.id.clone();
    let journey_save = journey.id.clone();
    let recipient = recipient_name(s, journey);
    let can_save = !s.journeys.draft_body.text.trim().is_empty();

    let input = text_input(&s.journeys.draft_body, sans(12.0, 400.0, 17.5, 0.0))
        .key(DRAFT_KEY)
        .label(texts::TOOL_COMMENT.get(t.lang))
        .placeholder(texts::COMMENT_PLACEHOLDER.get(t.lang), t.muted)
        .color(t.text)
        .caret_color(t.blue)
        .selection_color(t.blue.alpha(0.28))
        .w_full()
        .no_focus_ring()
        .on_edit(|s: &mut AppState| &mut s.journeys.draft_body)
        .on_submit(move |s: &mut AppState, tx: &mut Tx| {
            actions::save_draft(s, journey_submit.clone(), tx);
        });

    let field = el()
        .px(10.0)
        .py(8.0)
        .radius(9.0)
        .fill(t.composer)
        .border(1.0, t.line_strong)
        .focus_within_ring(3.0, 0.0, t.focus_ring)
        .child(auto_grow(input, 3, 7).w_full());

    let card = col()
        .key("journey-comment-composer")
        .role("dialog")
        .label(heading.clone())
        .w(COMPOSER_W)
        .padding(12.0)
        .gap(10.0)
        .radius(14.0)
        .fill(t.board.background_primary_default)
        .border(1.0, t.board.border_button_default)
        .on_press(TxHandler::any(|tx| tx.live_only()))
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    text(heading)
                        .font(sans(12.0, 600.0, 16.0, -0.005))
                        .color(t.text)
                        .truncate(),
                )
                .child(spacer())
                .child(
                    el().key("journey-comment-cancel")
                        .role("button")
                        .label(texts::CANCEL.get(t.lang))
                        .size(24.0, 24.0)
                        .center()
                        .radius(7.0)
                        .hover(t.hover)
                        .cursor(Cursor::Pointer)
                        .on_press(actions::cancel_draft)
                        .child(icon(&icons::CLOSE, 14.0).color(t.muted).a11y_hidden()),
                ),
        )
        .child(field)
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    text(texts::to_recipient(t.lang, &recipient))
                        .font(sans(10.5, 500.0, 14.0, 0.0))
                        .color(t.muted)
                        .truncate(),
                )
                .child(spacer())
                .child(
                    Button::new("journey-comment-save", texts::SAVE.get(t.lang))
                        .kind(ButtonKind::Primary)
                        .size(ButtonSize::Xs)
                        .disabled(!can_save)
                        .build(t)
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            actions::save_draft(s, journey_save.clone(), tx);
                        }),
                ),
        );

    shadowed(card, &t.board.shadow_dropdown)
}

fn comments(t: &Tokens, s: &AppState, journey: &Journey, now: i64) -> El {
    let badge = texts::open(t.lang, open_comments(journey));
    let head = row()
        .px(2.0)
        .pb(12.0)
        .gap(10.0)
        .items_start()
        .justify_between()
        .child(
            col()
                .shrink()
                .gap(2.0)
                .child(
                    text(texts::COMMENTS.get(t.lang))
                        .font(sans(13.0, 600.0, 18.0, -0.006))
                        .color(t.text),
                )
                .child(
                    text(journey.title.clone())
                        .font(sans(10.5, 400.0, 15.0, 0.0))
                        .color(t.muted)
                        .truncate(),
                ),
        )
        .child(
            row()
                .h(22.0)
                .px(8.0)
                .center_y()
                .radius(6.0)
                .fill(t.chip)
                .child(
                    text(badge)
                        .font(sans(10.5, 500.0, 15.2, 0.0))
                        .color(t.text_2),
                ),
        );
    let list = if journey.comments.is_empty() {
        col().pt(26.0).px(12.0).items_center().gap(4.0).children(
            [texts::NO_COMMENTS, texts::NO_COMMENTS_ABOUT].map(|line| {
                text(line.get(t.lang))
                    .font(sans(11.5, 400.0, 18.4, 0.0))
                    .color(t.muted)
                    .align(rune::Align::Center)
                    .wrap()
            }),
        )
    } else {
        col().gap(14.0).children(
            journey
                .comments
                .iter()
                .enumerate()
                .map(|(idx, c)| comment(t, s, journey, c, idx + 1, now)),
        )
    };
    col()
        .key("journey-comments")
        .role("complementary")
        .label(texts::COMMENTS_LABEL.get(t.lang))
        .w(COMMENTS_W)
        .h_full()
        .pt(18.0)
        .px(16.0)
        .pb(16.0)
        .fill(t.panel)
        .border_sides([0.0, 0.0, 0.0, 1.0], t.line)
        .border_layout()
        .scroll(ScrollSpec::default())
        .child(head)
        .child(list)
}

fn role(lang: Lang, by_agent: bool) -> &'static str {
    if by_agent { texts::AGENT } else { texts::OWNER }.get(lang)
}

fn signer(lang: Lang, author: &str, by_agent: bool) -> &str {
    if author.is_empty() {
        role(lang, by_agent)
    } else {
        author
    }
}

fn byline(lang: Lang, author: &str, by_agent: bool, at: i64, now: i64) -> String {
    let when = ago(lang, Units::Long, at, now);
    if author.is_empty() {
        when
    } else {
        format!("{} · {when}", role(lang, by_agent))
    }
}

fn comment(
    t: &Tokens,
    s: &AppState,
    journey: &Journey,
    comment: &Comment,
    number: usize,
    now: i64,
) -> El {
    let focused = s.journeys.focused.as_ref() == Some(&comment.id);
    let replying = s.journeys.replying.as_ref() == Some(&comment.id);
    let targets = comment.target_screens();
    let target_label = if comment.bulk || targets.len() > 1 {
        texts::on_screens(t.lang, targets.len())
    } else {
        let title = journey
            .screens
            .iter()
            .find(|screen| screen.id == comment.screen)
            .map(|screen| screen.title.as_str());
        texts::on_screen(t.lang, title)
    };
    let focus_target_screen = targets.first().map(|id| (*id).to_string());
    let focus_cid = comment.id.clone();
    let signer = signer(t.lang, &comment.author, comment.by_agent);

    let delivery_chip = (!comment.by_agent && !comment.resolved).then(|| {
        let (label, bg, fg) = if comment.delivered {
            (texts::SENT.get(t.lang), t.chip, t.muted)
        } else {
            (
                texts::PENDING.get(t.lang),
                t.board.status_yellow_background,
                t.board.status_yellow_text,
            )
        };
        el().h(18.0)
            .px(6.0)
            .center()
            .radius(5.0)
            .fill(bg)
            .child(text(label).font(sans(9.5, 500.0, 12.0, 0.0)).color(fg))
    });

    let top = row()
        .gap(8.0)
        .center_y()
        .child(
            el().size(22.0, 22.0)
                .center()
                .radius(11.0)
                .fill(if comment.resolved { t.chip } else { t.blue })
                .a11y_hidden()
                .child(
                    text(format!("{number}"))
                        .font(mono(9.5, 600.0, 11.0, 0.0))
                        .color(if comment.resolved {
                            t.muted
                        } else {
                            Color::WHITE
                        }),
                ),
        )
        .child(
            col()
                .shrink()
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(
                            text(signer.to_string())
                                .font(sans(11.5, 600.0, 15.0, 0.0))
                                .color(t.text)
                                .truncate(),
                        )
                        .children(delivery_chip),
                )
                .child(
                    text(byline(
                        t.lang,
                        &comment.author,
                        comment.by_agent,
                        comment.at,
                        now,
                    ))
                    .font(sans(10.0, 400.0, 14.0, 0.0))
                    .color(t.muted)
                    .truncate(),
                ),
        )
        .child(spacer())
        .child(
            el().role("button")
                .label(target_label.clone())
                .px(5.0)
                .py(2.0)
                .radius(5.0)
                .hover(t.hover)
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    actions::focus_comment(s, focus_cid.clone(), focus_target_screen.clone(), tx);
                })
                .child(
                    text(target_label)
                        .font(mono(9.0, 400.0, 13.0, -0.02))
                        .color(t.muted)
                        .max_w(110.0)
                        .shrink()
                        .truncate(),
                ),
        );
    let mut article = col()
        .key(comment_key(&comment.id))
        .role("article")
        .label(texts::comment_by(t.lang, signer))
        .gap(9.0)
        .py(12.0)
        .pr(2.0)
        .pl(if focused { 10.0 } else { 2.0 })
        .opacity(if comment.resolved { 0.74 } else { 1.0 })
        .child(top)
        .child(
            text(comment.body.clone())
                .font(sans(12.0, 400.0, 18.6, 0.0))
                .color(t.text_2)
                .wrap(),
        );
    if focused {
        article = article.border_sides([0.0, 0.0, 0.0, 2.0], t.blue);
    }
    if !comment.replies.is_empty() {
        article = article.child(
            col()
                .key(format!("journey-replies-{}", comment.id))
                .gap(8.0)
                .pl(11.0)
                .border_sides([0.0, 0.0, 0.0, 1.0], t.line)
                .border_layout()
                .children(comment.replies.iter().map(|r| reply(t, r, now))),
        );
    }
    if replying {
        article = article.child(composer(t, s, journey, comment).key("journey-reply-box"));
    }
    article.child(comment_actions(t, journey, comment, replying))
}

fn reply(t: &Tokens, reply: &Reply, now: i64) -> El {
    let signer = signer(t.lang, &reply.author, reply.by_agent);
    let byline = byline(t.lang, &reply.author, reply.by_agent, reply.at, now);
    let line =
        |content: String, weight, ink| text(content).font(sans(10.5, weight, 15.2, 0.0)).color(ink);
    let pending = (!reply.by_agent && !reply.delivered).then(|| {
        el().h(16.0)
            .px(5.0)
            .center()
            .radius(4.0)
            .fill(t.board.status_yellow_background)
            .child(
                text(texts::PENDING.get(t.lang))
                    .font(sans(9.0, 500.0, 11.0, 0.0))
                    .color(t.board.status_yellow_text),
            )
    });
    col()
        .gap(2.0)
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(line(signer.into(), 600.0, t.text_2))
                .child(line(byline, 400.0, t.muted))
                .children(pending),
        )
        .child(
            text(reply.body.clone())
                .font(sans(11.5, 400.0, 17.25, 0.0))
                .color(t.muted)
                .wrap(),
        )
}

fn small_button(t: &Tokens, key: impl Into<String>, label: Text, kind: ButtonKind) -> El {
    Button::new(key, label.get(t.lang))
        .kind(kind)
        .size(ButtonSize::Xs)
        .build(t)
}

fn composer(t: &Tokens, s: &AppState, journey: &Journey, comment: &Comment) -> El {
    let (editing, submitting, sending) = (
        comment.id.clone(),
        (journey.id.clone(), comment.id.clone()),
        (journey.id.clone(), comment.id.clone()),
    );
    let signer = signer(t.lang, &comment.author, comment.by_agent);
    let empty = TextEdit::default();
    let draft = s.journeys.drafts.get(&comment.id).unwrap_or(&empty);
    let input = text_input(draft, sans(11.5, 400.0, 17.25, 0.0))
        .key(REPLY_KEY)
        .label(texts::reply_to(t.lang, signer))
        .placeholder(texts::write_reply(t.lang, signer), t.muted)
        .color(t.text)
        .caret_color(t.blue)
        .selection_color(t.blue.alpha(0.28))
        .w_full()
        .no_focus_ring()
        .on_edit(move |s: &mut AppState| s.journeys.drafts.entry(editing.clone()).or_default())
        .on_submit(move |s: &mut AppState, tx: &mut Tx| {
            actions::send_reply(s, submitting.0.clone(), submitting.1.clone(), tx);
        });
    let field = el()
        .px(10.0)
        .py(9.0)
        .radius(8.0)
        .fill(t.composer)
        .border(1.0, t.line_strong)
        .focus_within_ring(3.0, 0.0, t.focus_ring)
        .child(auto_grow(input, 3, 8).w_full());
    col().gap(7.0).child(field).child(
        row()
            .gap(6.0)
            .justify_end()
            .child(
                small_button(
                    t,
                    "journey-reply-cancel",
                    texts::CANCEL,
                    ButtonKind::Secondary,
                )
                .on_press(actions::cancel_reply),
            )
            .child(
                small_button(t, "journey-reply-send", texts::SAVE, ButtonKind::Primary).on_press(
                    move |s: &mut AppState, tx: &mut Tx| {
                        actions::send_reply(s, sending.0.clone(), sending.1.clone(), tx);
                    },
                ),
            ),
    )
}

fn comment_actions(t: &Tokens, journey: &Journey, comment: &Comment, replying: bool) -> El {
    let line = row()
        .key(format!("journey-actions-{}", comment.id))
        .pt(1.0)
        .gap(6.0)
        .center_y();
    let settle = |label: Text| {
        let (journey, id, resolved) = (journey.id.clone(), comment.id.clone(), !comment.resolved);
        small_button(
            t,
            format!("journey-settle-{id}"),
            label,
            ButtonKind::Secondary,
        )
        .on_press(move |s: &mut AppState| {
            actions::settle(s, journey.clone(), id.clone(), resolved);
        })
    };
    let delete = (!comment.by_agent).then(|| {
        let (jid, cid) = (journey.id.clone(), comment.id.clone());
        Button::icon_only(
            format!("journey-delete-{cid}"),
            texts::DELETE_COMMENT.get(t.lang),
            &icons::DELETE,
        )
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Xs)
        .build(t)
        .on_press(move |s: &mut AppState| {
            actions::delete_comment(s, jid.clone(), cid.clone());
        })
    });
    if comment.resolved {
        let status = row()
            .gap(5.0)
            .center_y()
            .child(icon(&icons::CHECK, 14.0).color(t.green).a11y_hidden())
            .child(
                text(texts::RESOLVED.get(t.lang))
                    .font(sans(10.5, 400.0, 15.2, 0.0))
                    .color(t.green),
            );
        return line
            .child(spacer())
            .child(status)
            .child(spacer())
            .children(delete)
            .child(settle(texts::REOPEN));
    }
    let answering = comment.id.clone();
    let answer = (!replying).then(|| {
        small_button(
            t,
            reply_button_key(&comment.id),
            texts::REPLY,
            ButtonKind::Secondary,
        )
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            actions::start_reply(s, answering.clone(), tx);
        })
    });
    line.children(answer)
        .child(spacer())
        .children(delete)
        .child(settle(texts::RESOLVE))
}
