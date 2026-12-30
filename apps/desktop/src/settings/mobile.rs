use mh_client::Pairing;
use mh_i18n::{Units, ago};
use mh_protocol::UnixMs;
use mh_protocol::settings::{Command, Device};
use qrcodegen::{QrCode, QrCodeEcc};
use rune::{Align, Color, Cx, El, Shape, Side, Tx, canvas, col, el};

use super::drafts;
use super::parts::{help, item, line, value};
use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{
    Button, ButtonKind, ButtonSize, POPOVER_GAP, POPOVERS, attach, caption_1_regular, dismissable,
    field_label, icons, popover,
};

const TRIGGER: &str = "mobile-code";
const POPOVER: &str = "mobile-popover";
const RENEWAL_GAP_MS: i64 = 60_000;
const WAITING_SIDE: f32 = 196.0;
const POPOVER_TEXT_W: f32 = 272.0;
const MODULE: f32 = 4.0;
const QUIET_ZONE: i32 = 4;

fn request(s: &mut AppState, tx: &mut Tx) {
    s.settings.code_asked_at = s.frozen_now.unwrap_or_else(|| tx.unix_ms());
    s.client.request_pairing();
    tx.focus_when_shown(POPOVER, tx.by_keys() || tx.focus_visible());
}

fn toggle(s: &mut AppState, tx: &mut Tx) {
    s.settings.toggle_popover(TRIGGER);
    if s.settings.open_popover.is_some() {
        request(s, tx);
    }
}

pub fn connect(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> El {
    let open = s.settings.open_popover.as_deref() == Some(TRIGGER);
    let mut trigger = Button::new(TRIGGER, texts::SHOW_CODE.get(t.lang))
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Small)
        .build(t)
        .expanded(open)
        .on_press(toggle);
    if open {
        trigger = trigger.portal(POPOVERS, code(s, cx, t, s.client.pairing()));
    }
    item(
        t,
        texts::PHONE.get(t.lang),
        Some(texts::PHONE_ABOUT.get(t.lang).into()),
        trigger,
    )
}

pub fn device(t: &Tokens, device: &Device, now: UnixMs) -> El {
    let id = device.id.clone();
    let revoke = Button::new(format!("revoke-{id}"), texts::REVOKE.get(t.lang))
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Small)
        .build(t)
        .label(texts::revoke(t.lang, &device.name))
        .on_press(move |s: &mut AppState| {
            drafts::send(s, Command::RevokeDevice { id: id.clone() });
        });
    let paired = texts::paired(t.lang, &ago(t.lang, Units::Short, device.paired_at, now));
    item(t, &device.name, Some(paired), revoke)
}

pub fn code(s: &AppState, cx: &Cx<AppState>, t: &Tokens, pairing: &Pairing) -> El {
    let surface = popover(t, POPOVER, texts::PHONE.get(t.lang)).items_center();
    let surface = match pairing {
        Pairing::None | Pairing::Requested => surface.child(
            el().size(WAITING_SIDE, WAITING_SIDE)
                .center()
                .child(value(t, texts::MAKING_CODE.get(t.lang))),
        ),
        Pairing::Ready { link, expires_at } => {
            let gap_ends = s.settings.code_asked_at.saturating_add(RENEWAL_GAP_MS);
            let renew_at = gap_ends.max(*expires_at);
            cx.wake_at_unix(renew_at);
            let renewal = (s.now_ms(cx) >= renew_at)
                .then(|| el().key("mobile-renew").a11y_hidden().on_mount(request));
            let endpoint = endpoint_host(link).map(|host| {
                line(host, caption_1_regular().mono(), t.board.text_tertiary)
                    .key("mobile-endpoint")
                    .max_w(POPOVER_TEXT_W)
                    .truncate()
            });
            surface
                .children(qr(t, link))
                .children(endpoint)
                .child(copy(t, link.clone()))
                .children(renewal)
        }
        Pairing::Failed(problem) => surface.child(refused(t, &problem.text(t.lang))),
    };
    let surface = dismissable(surface, TRIGGER, |s: &mut AppState, _| {
        s.settings.open_popover = None;
    });
    attach(surface, TRIGGER, Side::Bottom, Align::End, POPOVER_GAP)
}

fn copy(t: &Tokens, link: String) -> El {
    Button::new("mobile-copy", texts::COPY_LINK.get(t.lang))
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Small)
        .leading_icon(&icons::COPY)
        .build(t)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            tx.copy(link.clone());
            s.notify(texts::LINK_COPIED.get(s.lang()), tx);
        })
}

fn refused(t: &Tokens, reason: &str) -> El {
    let retry = Button::new("mobile-retry", texts::RETRY.get(t.lang))
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Small)
        .build(t)
        .self_start()
        .on_press(request);
    col()
        .w(POPOVER_TEXT_W)
        .gap(8.0)
        .child(field_label(t, texts::NO_CODE.get(t.lang)))
        .child(help(reason, t))
        .child(retry)
}

pub(super) fn endpoint_host(link: &str) -> Option<String> {
    let parsed = url::Url::parse(link).ok()?;
    if parsed.scheme() != "mangoharness" || parsed.host_str() != Some("connect") {
        return None;
    }
    let raw = parsed.query_pairs().find(|(k, _)| k == "url")?.1;
    let endpoint = url::Url::parse(raw.trim()).ok()?;
    if !matches!(endpoint.scheme(), "http" | "https") {
        return None;
    }
    let host = endpoint.host_str()?;
    let mut display = match endpoint.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    };
    let path = endpoint.path().trim_end_matches('/');
    if !path.is_empty() {
        display.push_str(path);
    }
    (!display.is_empty()).then_some(display)
}

fn qr(t: &Tokens, link: &str) -> Option<El> {
    let code = QrCode::encode_text(link, QrCodeEcc::Medium).ok()?;
    let modules = 0..code.size();
    let mut shape = Shape::new();
    for y in modules.clone() {
        for x in modules.clone().filter(|x| code.get_module(*x, y)) {
            let at = |module: i32| (module + QUIET_ZONE) as f32 * MODULE;
            shape = shape.rect([at(x), at(y), MODULE, MODULE], Color::BLACK);
        }
    }
    let side = (code.size() + 2 * QUIET_ZONE) as f32 * MODULE;
    Some(
        canvas(shape)
            .key("mobile-qr")
            .role("img")
            .label(texts::QR.get(t.lang))
            .size(side, side)
            .radius(8.0)
            .fill(Color::WHITE),
    )
}
