use mh_i18n::{Lang, Text, Units, ago};
use mh_protocol::journeys::{Comment, Journey, Platform, Reply, Screen};
use rune::{
    Color, Cursor, Cx, El, Icon, LineCap, ScrollSpec, Shape, TextEdit, Tx, auto_grow, canvas,
    canvas_with, col, el, icon, row, spacer, text, text_input,
};

use super::{actions, open_comments, shot, texts};
use crate::app::AppState;
use crate::panel;
use crate::theme::{TOPBAR_H, Tokens};
use crate::ui::{Button, ButtonKind, ButtonSize, icons, mono, sans};

pub const BACK_KEY: &str = "journey-back";
pub const REPLY_KEY: &str = "journey-reply";
const BAR_H: f32 = 52.0;
const COMMENTS_W: f32 = 316.0;
const GRID: f32 = 22.0;
const CONNECTOR: (f32, f32) = (52.0, 14.0);
const META_H: f32 = 26.0;

pub fn comment_key(comment: &str) -> String {
    format!("journey-comment-{comment}")
}

pub fn reply_button_key(comment: &str) -> String {
    format!("journey-reply-{comment}")
}

struct Stage {
    dark: bool,
    zoom: f32,
    frame_size: (f32, f32),
    fill: Color,
    grid: Color,
    text: Color,
    muted: Color,
    border: Color,
    frame: Color,
    connector: Color,
    shadow: (f32, f32, Color),
}

fn stage(s: &AppState, journey: &Journey) -> Stage {
    let dark = canvas_is_dark(s);
    let zoom = s.journeys.zoom as f32 / 100.0;
    let frame_size = if journey.platform == Platform::Mobile {
        (148.0, 248.0)
    } else {
        (206.0, 130.0)
    };
    if dark {
        Stage {
            dark,
            zoom,
            frame_size,
            fill: Color::srgb(0x151515),
            grid: Color::WHITE.alpha(0.075),
            text: Color::srgb(0xe4e4e4),
            muted: Color::srgb(0x8d8d8d),
            border: Color::srgb(0x343434),
            frame: Color::srgb(0x1c1c1d),
            connector: Color::srgb(0x5f5f5f),
            shadow: (12.0, 28.0, Color::BLACK.alpha(0.3)),
        }
    } else {
        Stage {
            dark,
            zoom,
            frame_size,
            fill: Color::srgb(0xf2f2f3),
            grid: Color::srgb(0x171717).alpha(0.075),
            text: Color::srgb(0x171717),
            muted: Color::srgb(0x6e6e73),
            border: Color::srgb(0xd8d8dc),
            frame: Color::WHITE,
            connector: Color::srgb(0xb3b3b9),
            shadow: (10.0, 24.0, Color::srgb(0x141419).alpha(0.1)),
        }
    }
}

pub fn view(s: &AppState, journey: &Journey, cx: &mut Cx<AppState>) -> El {
    let t = s.tokens();
    let window = cx.window_size();
    let size = (window.0 - COMMENTS_W, window.1 - TOPBAR_H - BAR_H);
    col()
        .key("journey-viewer")
        .grow(1.0)
        .min_h(0.0)
        .child(bar(&t, s, journey))
        .child(
            row()
                .grow(1.0)
                .min_h(0.0)
                .child(board(&t, s, journey, &stage(s, journey), size))
                .child(comments(&t, s, journey, s.now_ms(cx))),
        )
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
    let subtitle = [
        texts::platform(journey.platform).get(t.lang).into(),
        texts::screens(t.lang, journey.screens.len()),
        texts::status(journey.status).get(t.lang).into(),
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
    let themes = segment(t, texts::THEME)
        .child(theme_button(
            t,
            ("dark", texts::DARK),
            &icons::MOON,
            true,
            dark,
        ))
        .child(theme_button(
            t,
            ("light", texts::LIGHT),
            &icons::SUN,
            false,
            dark,
        ));
    let zoom = segment(t, texts::ZOOM)
        .child(zoom_button(t, "journey-zoom-out", texts::ZOOM_OUT, "−", -1))
        .child(
            row().h(24.0).min_w(38.0).center().child(
                text(format!("{}%", s.journeys.zoom))
                    .key("journey-zoom")
                    .font(mono(10.0, 400.0, 14.5, -0.02))
                    .color(t.text_2),
            ),
        )
        .child(zoom_button(t, "journey-zoom-in", texts::ZOOM_IN, "+", 1));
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
        .child(row().gap(10.0).child(themes).child(zoom))
}

fn segment(t: &Tokens, label: Text) -> El {
    row()
        .role("group")
        .label(label.get(t.lang))
        .h(30.0)
        .padding(3.0)
        .gap(2.0)
        .center_y()
        .radius(8.0)
        .fill(t.search_bg)
}

fn theme_button(
    t: &Tokens,
    (key, label): (&str, Text),
    glyph: &'static Icon,
    dark: bool,
    current: bool,
) -> El {
    let label = label.get(t.lang);
    let active = dark == current;
    let ink = if active { t.text } else { t.muted };
    let button = row()
        .key(format!("journey-theme-{key}"))
        .role("button")
        .label(label)
        .checked(active)
        .h(24.0)
        .px(9.0)
        .gap(5.0)
        .center_y()
        .radius(6.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, t.blue)
        .on_press(move |s: &mut AppState| s.journeys.dark = Some(dark))
        .child(
            icon(glyph, 14.0)
                .color(ink)
                .group_color(t.text)
                .a11y_hidden(),
        )
        .child(
            text(label)
                .font(sans(11.0, 500.0, 16.0, 0.0))
                .color(ink)
                .group_color(t.text)
                .a11y_hidden(),
        );
    if active {
        button
            .fill(t.canvas)
            .shadow(1.0, 2.0, Color::BLACK.alpha(0.12))
    } else {
        button
    }
}

fn zoom_button(t: &Tokens, key: &str, label: Text, sign: &str, steps: i32) -> El {
    el().key(key.to_string())
        .role("button")
        .label(label.get(t.lang))
        .size(24.0, 24.0)
        .center()
        .radius(6.0)
        .hover(t.hover)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, t.blue)
        .on_press(move |s: &mut AppState| actions::zoom(s, steps))
        .child(
            text(sign.to_string())
                .font(sans(14.0, 400.0, 14.0, 0.0))
                .color(t.muted)
                .group_color(t.text)
                .a11y_hidden(),
        )
}

fn board(t: &Tokens, s: &AppState, journey: &Journey, stage: &Stage, size: (f32, f32)) -> El {
    let mut nodes = Vec::new();
    for (index, screen) in journey.screens.iter().enumerate() {
        if index > 0 {
            nodes.push(connector(stage));
        }
        nodes.push(node(t, s, journey, screen, index, stage));
    }
    let grid = stage.grid;
    el().key("journey-board")
        .w(size.0)
        .h_full()
        .fill(stage.fill)
        .child(
            canvas_with(move |[w, h], _| dots(w, h, grid))
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .a11y_hidden(),
        )
        .child(
            el().key("journey-canvas")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .scroll_xy()
                .child(
                    row()
                        .min_w(size.0)
                        .min_h(size.1)
                        .padding(40.0)
                        .items_center()
                        .justify_center()
                        .child(row().items_start().children(nodes)),
                ),
        )
}

fn dots(width: f32, height: f32, ink: Color) -> Shape {
    let (columns, rows) = ((width / GRID).ceil() as u32, (height / GRID).ceil() as u32);
    let centre = |i: u32| (i as f32 + 0.5) * GRID;
    let mut shape = Shape::with_capacity((columns * rows) as usize);
    for y in 0..rows {
        for x in 0..columns {
            shape = shape.rounded_rect([centre(x) - 1.0, centre(y) - 1.0, 2.0, 2.0], 1.0, ink);
        }
    }
    shape
}

fn connector(stage: &Stage) -> El {
    let (ink, k) = (stage.connector, stage.zoom);
    let at = |x: f32, y: f32| [x * k, y * k];
    let shape = Shape::new()
        .line(at(1.0, 7.0), at(42.0, 7.0), 1.2 * k, LineCap::Butt, ink)
        .stroke(
            vec![at(39.0, 3.2), at(43.6, 7.0), at(39.0, 10.8)],
            1.2 * k,
            ink,
        );
    row()
        .h(stage.frame_size.1 * k)
        .center_y()
        .a11y_hidden()
        .child(canvas(shape).size(CONNECTOR.0 * k, CONNECTOR.1 * k))
}

fn node(
    t: &Tokens,
    s: &AppState,
    journey: &Journey,
    screen: &Screen,
    index: usize,
    stage: &Stage,
) -> El {
    let (y, blur, shade) = stage.shadow;
    let (k, (width, height)) = (stage.zoom, stage.frame_size);
    let path = shot(screen, stage.dark);
    let inner = (width * k - 2.0, height * k - 2.0);
    let ratio = path.and_then(|path| panel::aspect(s, path, inner.0, inner.1));
    let inner = (inner.0, ratio.map_or(inner.1, |ratio| inner.0 * ratio));
    let art = path.map(|path| panel::image(s, path, inner.0, inner.1).radius(9.0));
    let open: Vec<&Comment> = journey
        .comments
        .iter()
        .filter(|c| c.screen == screen.id && !c.resolved)
        .collect();
    let frame = el()
        .size(inner.0 + 2.0, inner.1 + 2.0)
        .radius(10.0)
        .fill(stage.frame)
        .border(1.0, stage.border)
        .border_layout()
        .shadow(y * k, blur * k, shade)
        .children(art);
    let frame = match open.first() {
        Some(comment) => frame.child(pin(t, stage, screen, comment, open.len(), inner)),
        None => frame,
    };
    col()
        .key(format!("journey-screen-{}", screen.id))
        .role("group")
        .label(screen.title.clone())
        .w(width * k)
        .child(frame)
        .child(
            row()
                .h(META_H * k)
                .pt(7.0 * k)
                .px(3.0 * k)
                .gap(6.0 * k)
                .center_y()
                .child(
                    text(format!("{:02}", index + 1))
                        .font(mono(9.0 * k, 400.0, 13.0 * k, -0.02))
                        .color(stage.muted)
                        .opacity(0.82),
                )
                .child(
                    text(screen.title.clone())
                        .font(sans(11.5 * k, 500.0, 19.0 * k, -0.004))
                        .color(stage.text)
                        .truncate(),
                ),
        )
}

fn pin(
    t: &Tokens,
    stage: &Stage,
    screen: &Screen,
    comment: &Comment,
    open: usize,
    inner: (f32, f32),
) -> El {
    let id = comment.id.clone();
    let tail = Shape::new().fill(vec![[0.0, 0.0], [8.0, 0.0], [4.0, 6.0]], t.blue);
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
        .fill(t.blue)
        .border(2.0, stage.frame)
        .shadow(4.0, 10.0, Color::BLACK.alpha(0.3))
        .hover_scale(1.08)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 2.0, t.blue)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            actions::focus_comment(s, id.clone(), tx);
        })
        .child(
            text(open.to_string())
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
        col().pt(26.0).px(12.0).items_center().children(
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
                .map(|c| comment(t, s, journey, c, now)),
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

fn comment(t: &Tokens, s: &AppState, journey: &Journey, comment: &Comment, now: i64) -> El {
    let focused = s.journeys.focused.as_ref() == Some(&comment.id);
    let replying = s.journeys.replying.as_ref() == Some(&comment.id);
    let target = journey
        .screens
        .iter()
        .find(|screen| screen.id == comment.screen)
        .map(|screen| screen.title.as_str());
    let signer = signer(t.lang, &comment.author, comment.by_agent);
    let initial: String = signer.chars().take(1).collect();
    let top = row()
        .gap(8.0)
        .center_y()
        .child(
            el().size(24.0, 24.0)
                .center()
                .radius(12.0)
                .fill(t.chip)
                .a11y_hidden()
                .child(
                    text(initial)
                        .font(sans(10.0, 600.0, 14.5, 0.0))
                        .color(t.text_2),
                ),
        )
        .child(
            col()
                .shrink()
                .child(
                    text(signer.to_string())
                        .font(sans(11.5, 600.0, 15.0, 0.0))
                        .color(t.text)
                        .truncate(),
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
            text(texts::on_screen(t.lang, target))
                .font(mono(9.0, 400.0, 13.0, -0.02))
                .color(t.muted)
                .max_w(120.0)
                .shrink()
                .truncate(),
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
    col()
        .gap(2.0)
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(line(signer.into(), 600.0, t.text_2))
                .child(line(byline, 400.0, t.muted)),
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
                small_button(t, "journey-reply-send", texts::SEND, ButtonKind::Primary).on_press(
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
        .child(settle(texts::RESOLVE))
}
