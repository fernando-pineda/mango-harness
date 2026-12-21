use mh_protocol::UnixMs;
use qrcodegen::{QrCode, QrCodeEcc};
use rune::{Align, Color, Cx, El, Shape, Side, Tx, canvas, el};

use super::parts::item;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{Button, ButtonKind, POPOVERS, dismissable, icons, popover_surface};

const TRIGGER: &str = "mobile-code";
const LIFETIME_MS: i64 = 5 * 60_000;
const MODULE: f32 = 4.0;
const QUIET_ZONE: i32 = 4;

#[derive(Clone, Debug)]
pub struct Pairing {
    pub link: String,
    pub expires_at: UnixMs,
}

impl Pairing {
    fn expired(&self, now: UnixMs) -> bool {
        now >= self.expires_at
    }
}

fn request(s: &mut AppState, tx: &mut Tx) {
    let now = s.frozen_now.unwrap_or_else(|| tx.unix_ms());
    s.settings.pairing = Some(Pairing {
        link: format!(
            "mangoharness://connect?url=https%3A%2F%2Fmango-harness.example&code=demo-{now}"
        ),
        expires_at: now + LIFETIME_MS,
    });
}

fn toggle(s: &mut AppState, tx: &mut Tx) {
    s.settings.toggle_popover(TRIGGER);
    if s.settings.open_popover.is_some() {
        request(s, tx);
    }
}

pub fn connect(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> El {
    let open = s.settings.open_popover == Some(TRIGGER);
    let mut trigger = Button::new(TRIGGER, "Mostrar código")
        .kind(ButtonKind::Outline)
        .small()
        .build(t)
        .expanded(open)
        .on_press(toggle);
    if let Some(pairing) = s.settings.pairing.as_ref().filter(|_| open) {
        cx.wake_at_unix(pairing.expires_at);
        trigger = trigger.portal(POPOVERS, code(t, pairing, s.now_ms(cx)));
    }
    item(
        t,
        "Conectar móvil",
        Some("Escanea el código desde la app en tu teléfono".into()),
        trigger,
    )
}

fn code(t: &Tokens, pairing: &Pairing, now: UnixMs) -> El {
    let link = pairing.link.clone();
    let copy = Button::new("mobile-copy", "Copiar enlace")
        .kind(ButtonKind::Ghost)
        .small()
        .icon(&icons::COPY_FIELD, 13.0)
        .build(t)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            tx.copy(link.clone());
            s.notify("Enlace copiado", tx);
        });
    let renewal = pairing.expired(now).then(|| {
        el().key(format!("mobile-renew-{}", pairing.expires_at))
            .a11y_hidden()
            .on_mount(request)
    });
    let surface = popover_surface(t, "mobile-popover", "Conectar móvil", 13.0)
        .padding(10.0)
        .gap(6.0)
        .items_center()
        .children(qr(&pairing.link))
        .child(copy)
        .children(renewal);
    dismissable(surface, TRIGGER, |s: &mut AppState, _| {
        s.settings.open_popover = None;
    })
    .anchored_fit(TRIGGER, Side::Bottom, Align::End, 6.0)
}

fn qr(link: &str) -> Option<El> {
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
            .label("Código QR para conectar el teléfono")
            .size(side, side)
            .radius(8.0)
            .fill(Color::WHITE),
    )
}
