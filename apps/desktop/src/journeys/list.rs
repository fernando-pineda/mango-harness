use std::cmp::Reverse;

use mh_protocol::journeys::{Journey, Screen};
use rune::{
    Color, Cursor, Cx, El, LineCap, ScrollSpec, Shape, Tx, canvas, col, el, icon, row, text,
};

use super::{actions, open_comments, platform, shot, status};
use crate::app::AppState;
use crate::panel::{self, count};
use crate::theme::Tokens;
use crate::ui::{self, icons, mono, sans};

const FRAME: (f32, f32) = (106.0, 78.0);
const LINK_W: f32 = 26.0;
const PREVIEWED: usize = 3;

pub fn card_key(journey: &str) -> String {
    format!("journey-{journey}")
}

fn matching<'a>(query: &str, journeys: &'a [Journey], t: &Tokens) -> Vec<&'a Journey> {
    let query = query.trim().to_lowercase();
    let mut found: Vec<_> = journeys
        .iter()
        .filter(|j| {
            format!(
                "{} {} {}",
                j.title,
                platform(j.platform),
                status(t, j.status).1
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
    let journeys = matching(
        &s.journeys.query.text,
        &s.client.state().journeys.journeys,
        &t,
    );
    let muted = |content: &str, style| text(content.to_string()).font(style).color(t.muted);
    let head = row()
        .gap(24.0)
        .items_start()
        .justify_between()
        .child(
            col()
                .child(
                    text("Journeys")
                        .role("heading")
                        .font(sans(22.0, 600.0, 28.0, -0.022))
                        .color(t.text),
                )
                .child(
                    muted(
                        "Revisión visual de capturas reales, comentarios y decisiones.",
                        sans(12.0, 400.0, 18.0, 0.0),
                    )
                    .mt(5.0),
                ),
        )
        .child(
            ui::search_field(
                &t,
                "journeys-search",
                &s.journeys.query,
                "Buscar journeys...",
                34.0,
                |s: &mut AppState| &mut s.journeys.query,
            )
            .w(296.0)
            .px(10.0)
            .radius(9.0),
        );
    let meta = row()
        .mt(20.0)
        .h(14.0)
        .center_y()
        .justify_between()
        .child(muted("RECIENTES", sans(9.5, 600.0, 14.0, 0.09)))
        .children(s.ready.then(|| {
            muted(
                &count(journeys.len(), "journey", "journeys"),
                mono(10.0, 400.0, 14.0, -0.02),
            )
        }));
    let content = if !s.ready {
        col()
    } else if journeys.is_empty() {
        col()
            .mt(54.0)
            .items_center()
            .child(
                text("Sin journeys que coincidan")
                    .font(sans(12.5, 600.0, 20.0, 0.0))
                    .color(t.text)
                    .mb(3.0),
            )
            .child(muted(
                "Prueba con otro título o plataforma.",
                sans(12.0, 400.0, 19.2, 0.0),
            ))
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

fn card(t: &Tokens, s: &AppState, journey: &Journey, now: i64) -> El {
    let id = journey.id.clone();
    let open = open_comments(journey);
    let comments = if open == 0 {
        "Sin comentarios abiertos".into()
    } else {
        count(open, "comentario abierto", "comentarios abiertos")
    };
    let details = [
        platform(journey.platform).into(),
        count(journey.screens.len(), "pantalla", "pantallas"),
        comments,
    ]
    .join(" · ");
    let updated = panel::ago(journey.updated_at, now, panel::LONG);
    let action = row()
        .gap(4.0)
        .center_y()
        .child(
            text("Abrir")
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
        .label(format!("Abrir {}", journey.title))
        .pb(10.0)
        .radius(12.0)
        .hover(t.hover)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 2.0, t.blue)
        .on_press(move |s: &mut AppState, tx: &mut Tx| actions::open(s, id.clone(), tx))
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
                            text(format!("Actualizado {updated}"))
                                .font(sans(10.5, 400.0, 15.2, 0.0))
                                .color(t.muted),
                        )
                        .child(action),
                ),
        )
}

fn badge(t: &Tokens, journey: &Journey) -> El {
    let (color, label) = status(t, journey.status);
    row()
        .h(22.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .radius(6.0)
        .fill(t.chip)
        .child(ui::dot(color, 5.0))
        .child(
            text(label)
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
    use crate::theme::tokens;

    fn ids(query: &str) -> Vec<String> {
        matching(query, &mh_fixtures::demo().journeys.journeys, &tokens(true))
            .into_iter()
            .map(|j| j.id.clone())
            .collect()
    }

    #[test]
    fn search_matches_title_platform_and_status() {
        assert_eq!(ids(" KINAL "), ["kinal-onboarding"]);
        assert_eq!(ids("mobile"), ["medstone-checkout"]);
        assert_eq!(ids("cambios"), ["shield-rls"]);
        assert!(ids("nada").is_empty());
    }

    #[test]
    fn the_newest_journey_comes_first() {
        let newest_first = [
            "kinal-onboarding",
            "medstone-checkout",
            "shield-rls",
            "mango-harness",
        ];
        assert_eq!(ids(""), newest_first);
    }
}
