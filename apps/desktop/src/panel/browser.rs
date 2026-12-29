use mh_protocol::agents::Agent;
use mh_protocol::browser::{Controller, Navigation, Session};
use rune::{Color, Cx, El, Icon, Shadow, Side, Tx, col, el, icon, row, spacer, text};

use super::{actions, demo, images, list, texts};
use crate::app::AppState;
use crate::avatar;
use crate::live;
use crate::theme::Tokens;
use crate::ui::{self, Button, ButtonKind, ButtonSize, icons, mono, sans};

pub const CLOSE_KEY: &str = "browser-close";
pub const CONTROL_KEY: &str = "browser-control";
const BAR_H: f32 = 56.0;
const THUMB: (f32, f32) = (120.0, 60.0);
const LABEL_AT: (f32, f32) = (938.0 / 1440.0, 678.0 / 844.0);
const INK: u32 = 0x171812;
const CREAM: u32 = 0xf7f4ea;
const LIVE: u32 = 0x62c57f;

pub fn thumbnail(t: &Tokens, s: &AppState, agent: &Agent, cx: &mut Cx<AppState>) -> El {
    let id = agent.id.clone();
    let (width, height) = (THUMB.0 - 2.0, THUMB.1 - 2.0);
    let poster = session(s, &agent.id)
        .map(|session| demo::miniature(&session.stream_path))
        .filter(|path| demo::capture(path).is_some())
        .map(|path| images::image(s, &path, width, height));
    el().key(list::browser_key(&agent.id))
        .role("button")
        .label(texts::open_browser(t.lang, &agent.name))
        .help(texts::FULL_SCREEN.get(t.lang))
        .size(THUMB.0, THUMB.1)
        .radius(10.0)
        .border(1.0, t.line_strong)
        .border_layout()
        .clip_rounded(10.0)
        .cursor(rune::Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 2.0, t.blue)
        .on_press(move |s: &mut AppState, tx: &mut Tx| actions::open_browser(s, id.clone(), tx))
        .child(viewport(s, &agent.id, poster, width, height, cx))
}

pub fn preview(s: &AppState, agent: &str, width: f32, height: f32, cx: &mut Cx<AppState>) -> El {
    let poster = session(s, agent)
        .filter(|session| demo::capture(&session.stream_path).is_some())
        .map(|session| images::image(s, &session.stream_path, width, height));
    viewport(s, agent, poster, width, height, cx)
}

fn viewport(
    s: &AppState,
    agent: &str,
    poster: Option<El>,
    width: f32,
    height: f32,
    cx: &mut Cx<AppState>,
) -> El {
    el().size(width, height)
        .children(poster.map(|poster| poster.absolute(0.0, 0.0)))
        .child(live::view(s, agent, width, height, cx).absolute(0.0, 0.0))
}

fn session<'a>(s: &'a AppState, agent: &str) -> Option<&'a Session> {
    s.client.state().browser.session(agent)
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> Option<El> {
    let id = s.nav.browser.as_ref()?;
    let agent = s
        .client
        .state()
        .agents
        .agents
        .iter()
        .find(|a| &a.id == id)?;
    let t = s.tokens();
    let session = session(s, id);
    let owner = session.is_some_and(|session| session.controller == Controller::Owner);
    let window = cx.window_size();
    let (width, height) = (window.0, window.1 - BAR_H);
    let poster = session
        .filter(|session| demo::capture(&session.stream_path).is_some())
        .map(|session| images::image(s, &session.stream_path, width, height));
    let presence = match session {
        None => {
            pill(None, texts::BROWSER_CLOSED.get(t.lang), 11.5).pin(None, None, None, Some(20.0))
        }
        Some(_) if owner => pill(Some(&icons::CHECK), texts::IN_CONTROL.get(t.lang), 11.5).pin(
            None,
            None,
            None,
            Some(20.0),
        ),
        Some(_) => working(texts::using_browser(t.lang, &agent.name))
            .absolute(width * LABEL_AT.0, height * LABEL_AT.1),
    };
    Some(
        col()
            .key("browser-screen")
            .role("dialog")
            .label(texts::BROWSER.get(t.lang))
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(t.canvas)
            .hit()
            .raise()
            .modal_tx(false, actions::close_browser)
            .child(bar(&t, &s.client.state().settings, agent, session, owner))
            .child(
                col()
                    .key("browser-stage")
                    .size(width, height)
                    .items_center()
                    .clip_rounded(0.0)
                    .fill(t.canvas)
                    .child(viewport(s, id, poster, width, height, cx).absolute(0.0, 0.0))
                    .child(presence),
            ),
    )
}

fn bar(
    t: &Tokens,
    settings: &mh_protocol::settings::State,
    agent: &Agent,
    session: Option<&Session>,
    owner: bool,
) -> El {
    let id = agent.id.clone();
    let traffic = [t.traffic_red, t.traffic_yellow, t.traffic_green].map(|c| ui::dot(c, 12.0));
    let nav = [
        ("browser-back", texts::BACK, &icons::BACK, Navigation::Back),
        (
            "browser-forward",
            texts::FORWARD,
            &icons::CHEVRON_RIGHT,
            Navigation::Forward,
        ),
        (
            "browser-reload",
            texts::RELOAD,
            &icons::RELOAD,
            Navigation::Reload,
        ),
    ]
    .map(|(key, label, glyph, action)| {
        let id = agent.id.clone();
        ui::icon_button(t, key, label.get(t.lang), glyph, 18.0, 28.0)
            .radius(7.0)
            .opacity(if owner { 1.0 } else { 0.36 })
            .disabled(!owner)
            .on_press(move |s: &mut AppState| actions::navigate(s, id.clone(), action))
    });
    let control = Button::new(
        CONTROL_KEY,
        if owner {
            texts::GIVE_BACK
        } else {
            texts::TAKE_CONTROL
        }
        .get(t.lang),
    )
    .kind(if owner {
        ButtonKind::Secondary
    } else {
        ButtonKind::Primary
    })
    .size(ButtonSize::Small)
    .leading_icon(&icons::POINTER)
    .disabled(session.is_none())
    .build(t)
    .on_press(move |s: &mut AppState| actions::toggle_control(s, id.clone()));
    row()
        .h(BAR_H)
        .pl(20.0)
        .pr(16.0)
        .gap(10.0)
        .center_y()
        .fill(t.panel)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.line)
        .child(row().gap(8.0).mr(6.0).children(traffic))
        .child(row().gap(2.0).children(nav))
        .child(spacer())
        .child(address(t, session.map_or("", |session| &session.url)))
        .child(spacer())
        .child(shared_session(t))
        .child(
            row()
                .gap(7.0)
                .pl(2.0)
                .pr(3.0)
                .center_y()
                .child(if agent.is_bot() {
                    avatar::chief(&agent.bot_avatar(), 24.0)
                } else {
                    avatar::deployed(agent, settings, 24.0)
                })
                .child(
                    text(agent.name.clone())
                        .font(sans(12.0, 600.0, 17.4, -0.006))
                        .color(t.text)
                        .max_w(220.0)
                        .truncate(),
                )
                .child(list::folder(t, &agent.folder, 9.5)),
        )
        .child(control)
        .child(close(t))
}

fn split(url: &str) -> [&str; 3] {
    let host = url.find("://").map_or(0, |i| i + 3);
    let path = url[host..].find('/').map_or(url.len(), |i| host + i);
    [&url[..host], &url[host..path], &url[path..]]
}

fn address(t: &Tokens, url: &str) -> El {
    let style = mono(11.5, 400.0, 16.7, -0.025);
    let parts = split(url)
        .into_iter()
        .zip([t.muted, t.text, t.muted])
        .map(|(part, ink)| text(part.to_string()).font(style).color(ink));
    let padlock = url.starts_with("https://").then(|| {
        icon(&icons::LOCK, 14.0)
            .key("browser-secure")
            .color(t.muted)
            .a11y_hidden()
    });
    row()
        .key("browser-url")
        .label(texts::address(t.lang, url))
        .w(600.0)
        .min_w(120.0)
        .shrink()
        .h(32.0)
        .px(11.0)
        .gap(7.0)
        .center_y()
        .radius(9.0)
        .fill(t.composer)
        .border(1.0, t.composer_border)
        .border_layout()
        .clip_rounded(0.0)
        .children(padlock)
        .child(row().key("browser-address").children(parts))
}

fn shared_session(t: &Tokens) -> El {
    row()
        .key("browser-session")
        .label(texts::SHARED_SESSION.get(t.lang))
        .help(texts::SHARED_SESSION_ABOUT.get(t.lang))
        .help_side(Side::Bottom)
        .focusable(true)
        .focus_ring(2.0, 2.0, t.blue)
        .h(28.0)
        .px(9.0)
        .gap(6.0)
        .center_y()
        .radius(8.0)
        .fill(t.chip)
        .hover_group()
        .child(icon(&icons::KEY, 14.0).color(t.muted).a11y_hidden())
        .child(
            text(texts::SHARED_SESSION.get(t.lang))
                .font(sans(11.0, 500.0, 16.0, 0.0))
                .color(t.text_2)
                .group_color(t.text)
                .a11y_hidden(),
        )
}

fn close(t: &Tokens) -> El {
    row()
        .key(CLOSE_KEY)
        .role("button")
        .label(texts::CLOSE_BROWSER.get(t.lang))
        .h(32.0)
        .pl(11.0)
        .pr(7.0)
        .gap(7.0)
        .center_y()
        .radius(9.0)
        .border(1.0, t.line_strong)
        .border_layout()
        .hover(t.hover)
        .hover_group()
        .cursor(rune::Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 2.0, t.blue)
        .on_press(actions::close_browser)
        .child(
            text(texts::CLOSE.get(t.lang))
                .font(sans(12.0, 500.0, 17.4, 0.0))
                .color(t.text_2)
                .group_color(t.text)
                .a11y_hidden(),
        )
        .child(
            el().pt(2.0).px(5.0).pb(1.5).radius(4.0).fill(t.chip).child(
                text("Esc")
                    .font(mono(9.0, 400.0, 10.8, 0.0))
                    .color(t.muted)
                    .a11y_hidden(),
            ),
        )
}

fn capsule() -> El {
    row()
        .px(10.0)
        .gap(6.0)
        .center_y()
        .fill(Color::srgb(INK))
        .shadow(6.0, 18.0, Color::BLACK.alpha(0.2))
}

fn working(label: String) -> El {
    capsule()
        .key("browser-presence")
        .h(28.0)
        .pl(9.0)
        .radius(14.0)
        .child(ui::dot(Color::srgb(LIVE), 5.0).box_shadow(Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 2.5,
            color: Color::srgb(LIVE).alpha(0.18),
            inset: false,
        }))
        .child(
            text(label)
                .font(sans(11.0, 500.0, 16.0, -0.005))
                .color(Color::srgb(CREAM)),
        )
}

fn pill(glyph: Option<&'static Icon>, label: &'static str, size: f32) -> El {
    capsule()
        .key("browser-presence")
        .h(30.0)
        .px(12.0)
        .radius(15.0)
        .children(glyph.map(|glyph| icon(glyph, 14.0).color(Color::srgb(LIVE)).a11y_hidden()))
        .child(
            text(label)
                .font(sans(size, 500.0, 16.7, 0.0))
                .color(Color::srgb(CREAM)),
        )
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn split_separates_scheme_host_and_path() {
        assert_eq!(
            split("https://app.kinal.mx/onboarding"),
            ["https://", "app.kinal.mx", "/onboarding"]
        );
        assert_eq!(split("localhost:3000"), ["", "localhost:3000", ""]);
        assert_eq!(split(""), ["", "", ""]);
    }
}
