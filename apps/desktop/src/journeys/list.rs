use std::cmp::Reverse;

use mh_i18n::{Lang, Units, ago};
use mh_protocol::Command as Workspace;
use mh_protocol::journeys::{Command as JourneysCommand, Journey, Screen};
use rune::{
    Color, Cursor, Cx, El, LineCap, ScrollSpec, Shape, Tx, canvas, col, el, icon, row, text,
};

use super::{actions, open_comments, shot, status_tone, texts};
use crate::app::AppState;
use crate::panel;
use crate::theme::Tokens;
use crate::ui::{self, ContextEntry, context_menu, icons, mono, sans, skeleton_text};

const FRAME: (f32, f32) = (106.0, 78.0);
const LINK_W: f32 = 26.0;
const PREVIEWED: usize = 3;

pub fn card_key(journey: &str) -> String {
    format!("journey-{journey}")
}

fn matching<'a>(query: &str, journeys: &'a [Journey], lang: Lang) -> Vec<&'a Journey> {
    let query = query.trim().to_lowercase();
    let mut found: Vec<_> = journeys
        .iter()
        .filter(|j| {
            format!(
                "{} {} {}",
                j.title,
                texts::platform(j.platform).get(lang),
                texts::status(j.status).get(lang)
            )
            .to_lowercase()
            .contains(&query)
        })
        .collect();
    found.sort_by_key(|j| Reverse(j.updated_at));
    found
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let t = s.tokens();
    let now = s.now_ms(cx);
    let every = &s.client.state().journeys.journeys;
    let journeys = matching(&s.journeys.query.text, every, t.lang);
    let muted = |content: &str, style| text(content.to_string()).font(style).color(t.muted);
    let close_btn = s.nav.bots_v2.then(|| {
        ui::Button::new("journeys-close", texts::BACK_TO_CHAT.get(t.lang))
            .kind(ui::ButtonKind::Secondary)
            .size(ui::ButtonSize::Small)
            .leading_icon(&icons::BACK)
            .build(&t)
            .on_press(|s: &mut AppState| {
                s.nav.journeys = None;
            })
    });
    let head = row()
        .gap(24.0)
        .items_start()
        .justify_between()
        .child(
            col()
                .child(
                    text(texts::JOURNEYS.get(t.lang))
                        .role("heading")
                        .font(sans(22.0, 600.0, 28.0, -0.022))
                        .color(t.text),
                )
                .child(muted(texts::ABOUT.get(t.lang), sans(12.0, 400.0, 18.0, 0.0)).mt(5.0)),
        )
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(
                    ui::search_field(
                        &t,
                        "journeys-search",
                        &s.journeys.query,
                        texts::SEARCH.get(t.lang),
                        ui::FieldSize::Medium,
                        |s: &mut AppState| &mut s.journeys.query,
                    )
                    .w(296.0)
                    .px(10.0)
                    .radius(9.0),
                )
                .children(close_btn),
        );
    let meta = row()
        .mt(20.0)
        .h(14.0)
        .center_y()
        .justify_between()
        .child(muted(
            texts::RECENT.get(t.lang),
            sans(9.5, 600.0, 14.0, 0.09),
        ))
        .children(s.ready.then(|| {
            muted(
                &texts::journeys(t.lang, journeys.len()),
                mono(10.0, 400.0, 14.0, -0.02),
            )
        }));
    let content = if !s.ready {
        col().children(s.startup_notice.is_none().then(|| placeholders(&t)))
    } else if journeys.is_empty() {
        let (title, about) = if every.is_empty() {
            (texts::EMPTY, texts::EMPTY_ABOUT)
        } else {
            (texts::NO_MATCHES, texts::NO_MATCHES_ABOUT)
        };
        col()
            .mt(54.0)
            .items_center()
            .child(
                text(title.get(t.lang))
                    .font(sans(12.5, 600.0, 20.0, 0.0))
                    .color(t.text)
                    .mb(3.0),
            )
            .child(muted(about.get(t.lang), sans(12.0, 400.0, 19.2, 0.0)))
    } else {
        col()
            .key("journeys-grid")
            .role("list")
            .mt(10.0)
            .gap(16.0)
            .children(journeys.chunks(2).map(|pair| {
                let mut cells: Vec<El> = pair
                    .iter()
                    .map(|j| card(&t, s, j, now).grow(1.0).min_w(0.0))
                    .collect();
                cells.resize_with(2, || el().grow(1.0));
                row().gap(16.0).items_start().children(cells)
            }))
    };
    col()
        .key("journeys-list")
        .grow(1.0)
        .min_h(0.0)
        .pt(28.0)
        .px(40.0)
        .pb(26.0)
        .items_center()
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .max_w(1080.0)
                .child(head)
                .child(meta)
                .child(content),
        )
}

fn placeholders(t: &Tokens) -> El {
    let card = || {
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(12.0)
            .child(ui::skeleton(t).h(122.0))
            .child(skeleton_text(t, 168.0, 14.0))
            .child(skeleton_text(t, 240.0, 12.0))
    };
    col()
        .key("journeys-loading")
        .role("status")
        .label(texts::LOADING.get(t.lang))
        .busy(true)
        .mt(10.0)
        .gap(24.0)
        .children([(); 2].map(|()| row().gap(16.0).children([card(), card()])))
}

fn card(t: &Tokens, s: &AppState, journey: &Journey, now: i64) -> El {
    let id = journey.id.clone();
    let details = [
        texts::platform(journey.platform).get(t.lang).into(),
        texts::screens(t.lang, journey.screens.len()),
        texts::open_comments(t.lang, open_comments(journey)),
    ]
    .join(" · ");
    let updated = ago(t.lang, Units::Long, journey.updated_at, now);
    let action = row()
        .gap(4.0)
        .center_y()
        .child(
            text(texts::OPEN.get(t.lang))
                .font(sans(11.0, 600.0, 16.0, 0.0))
                .color(t.text_2)
                .group_color(t.text),
        )
        .child(
            icon(&icons::ARROW_RIGHT, 14.0)
                .color(t.text_2)
                .group_color(t.text)
                .a11y_hidden(),
        );
    col()
        .key(card_key(&journey.id))
        .role("button")
        .label(texts::open_journey(t.lang, &journey.title))
        .pb(10.0)
        .radius(12.0)
        .hover(t.hover)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 2.0, t.blue)
        .on_press({
            let open_id = id.clone();
            move |s: &mut AppState, tx: &mut Tx| actions::open(s, open_id.clone(), tx)
        })
        .on_secondary_press({
            let ctx_id = id.clone();
            let lang = t.lang;
            move |s: &mut AppState, press, tx| {
                let jid = ctx_id.clone();
                let entries = vec![
                    ContextEntry::item("open", texts::OPEN.get(lang))
                        .icon(&icons::ARROW_RIGHT)
                        .symbol("arrow.right"),
                    ContextEntry::item("copy_id", texts::COPY_JOURNEY_ID.get(lang))
                        .icon(&icons::COPY)
                        .symbol("doc.on.doc"),
                    ContextEntry::Separator,
                    ContextEntry::item("delete", texts::DELETE_JOURNEY.get(lang))
                        .icon(&icons::DELETE)
                        .symbol("trash")
                        .destructive(),
                ];
                context_menu::open(
                    s,
                    press,
                    entries,
                    move |s, picked, tx| match picked {
                        "open" => actions::open(s, jid.clone(), tx),
                        "copy_id" => {
                            tx.copy_then(jid.clone(), |_: &mut AppState, _, _| {});
                        }
                        "delete" => {
                            s.client.send(Workspace::Journeys(JourneysCommand::Remove {
                                journey: jid.clone(),
                            }));
                        }
                        _ => {}
                    },
                    tx,
                );
            }
        })
        .child(preview(t, s, journey))
        .child(
            col()
                .pt(12.0)
                .px(10.0)
                .pb(2.0)
                .gap(8.0)
                .child(
                    row()
                        .gap(12.0)
                        .center_y()
                        .justify_between()
                        .child(
                            text(journey.title.clone())
                                .font(sans(13.5, 600.0, 19.0, -0.01))
                                .color(t.text)
                                .shrink()
                                .truncate(),
                        )
                        .child(badge(t, journey)),
                )
                .child(
                    text(details)
                        .font(sans(11.5, 400.0, 17.0, 0.0))
                        .color(t.muted)
                        .truncate(),
                )
                .child(
                    row()
                        .mt(1.0)
                        .center_y()
                        .justify_between()
                        .child(
                            text(texts::updated(t.lang, &updated))
                                .font(sans(10.5, 400.0, 15.2, 0.0))
                                .color(t.muted),
                        )
                        .child(action),
                ),
        )
}

fn badge(t: &Tokens, journey: &Journey) -> El {
    row()
        .h(22.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .radius(6.0)
        .fill(t.chip)
        .child(ui::status_dot(t, status_tone(journey.status)))
        .child(
            text(texts::status(journey.status).get(t.lang))
                .font(sans(10.5, 500.0, 15.2, 0.0))
                .color(t.text_2),
        )
}

fn preview(t: &Tokens, s: &AppState, journey: &Journey) -> El {
    let fill = if s.dark() {
        Color::srgb(0x181818)
    } else {
        t.panel
    };
    let mut parts = Vec::new();
    for screen in journey.screens.iter().take(PREVIEWED) {
        if !parts.is_empty() {
            parts.push(link(t));
        }
        parts.push(frame(t, s, screen));
    }
    row()
        .h(122.0)
        .center()
        .radius(10.0)
        .fill(fill)
        .clip_rounded(10.0)
        .a11y_hidden()
        .children(parts)
}

fn frame(t: &Tokens, s: &AppState, screen: &Screen) -> El {
    let (width, height) = FRAME;
    let base = el()
        .size(width, height)
        .radius(8.0)
        .shadow(5.0, 14.0, Color::BLACK.alpha(0.14));
    let Some(path) = shot(screen, s.dark()) else {
        return base.fill(t.panel).border(1.0, t.line);
    };
    match panel::thumbnail(path) {
        Some(thumb) => base.child(panel::image(s, &thumb, width, height).radius(8.0)),
        None => base
            .fill(t.panel)
            .child(panel::image(s, path, width, height).radius(8.0))
            .child(
                el().absolute(0.0, 0.0)
                    .size(width, height)
                    .radius(8.0)
                    .border(1.0, t.line),
            ),
    }
}

fn link(t: &Tokens) -> El {
    let ink = t.line_strong;
    let arrow = Shape::new()
        .line([0.0, 5.0], [LINK_W, 5.0], 1.0, LineCap::Butt, ink)
        .stroke(vec![[24.0, 0.8], [28.2, 5.0], [24.0, 9.2]], 1.5, ink);
    canvas(arrow).size(LINK_W, 10.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(lang: Lang, query: &str) -> Vec<String> {
        matching(query, &mh_fixtures::demo().journeys.journeys, lang)
            .into_iter()
            .map(|j| j.id.clone())
            .collect()
    }

    #[test]
    fn search_matches_title_platform_and_status() {
        assert_eq!(ids(Lang::En, " KINAL "), ["kinal-onboarding"]);
        assert_eq!(ids(Lang::En, "mobile"), ["medstone-checkout"]);
        assert_eq!(ids(Lang::En, "changes"), ["shield-rls"]);
        assert_eq!(ids(Lang::Es, "cambios"), ["shield-rls"]);
        assert!(ids(Lang::En, "cambios").is_empty());
    }

    #[test]
    fn the_newest_journey_comes_first() {
        let newest_first = [
            "kinal-onboarding",
            "medstone-checkout",
            "shield-rls",
            "mango-harness",
        ];
        assert_eq!(ids(Lang::En, ""), newest_first);
    }
}
