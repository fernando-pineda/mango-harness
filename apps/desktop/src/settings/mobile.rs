use mh_client::Pairing;
use mh_protocol::UnixMs;
use mh_protocol::settings::{Command, Device};
use qrcodegen::{QrCode, QrCodeEcc};
use rune::{Align, Color, Cx, El, Shape, Side, Tx, canvas, col, el};

use super::drafts;
use super::parts::{card_title, help, item, value};
use crate::app::AppState;
use crate::shell::time::ago;
use crate::theme::Tokens;
use crate::ui::{Button, ButtonKind, POPOVERS, dismissable, icons, popover_surface};

const TRIGGER: &str = "mobile-code";
const RENEWAL_GAP_MS: i64 = 60_000;
const WAITING_SIDE: f32 = 196.0;
const MODULE: f32 = 4.0;
const QUIET_ZONE: i32 = 4;

fn request(s: &mut AppState, tx: &mut Tx) {
    s.settings.code_asked_at = s.frozen_now.unwrap_or_else(|| tx.unix_ms());
    s.client.request_pairing();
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
    if open {
        trigger = trigger.portal(POPOVERS, popover(s, cx, t, s.client.pairing()));
    }
    item(
        t,
        "Conectar móvil",
        Some("Escanea el código desde la app en tu teléfono".into()),
        trigger,
    )
}

pub fn device(t: &Tokens, device: &Device, now: UnixMs) -> El {
    let id = device.id.clone();
    let revoke = Button::new(format!("revoke-{id}"), "Revocar")
        .kind(ButtonKind::Outline)
        .small()
        .build(t)
        .label(format!("Revocar {}", device.name))
        .on_press(move |s: &mut AppState| {
            drafts::send(s, Command::RevokeDevice { id: id.clone() });
        });
    let paired = format!("Vinculado {}", ago(device.paired_at, now));
    item(t, &device.name, Some(paired), revoke)
}

pub fn popover(s: &AppState, cx: &Cx<AppState>, t: &Tokens, pairing: &Pairing) -> El {
    let surface = popover_surface(t, "mobile-popover", "Conectar móvil", 13.0)
        .padding(10.0)
        .gap(6.0)
        .items_center();
    let surface = match pairing {
        Pairing::None | Pairing::Requested => surface.child(
            el().size(WAITING_SIDE, WAITING_SIDE)
                .center()
                .child(value(t, "Generando el código...")),
        ),
        Pairing::Ready { link, expires_at } => {
            let gap_ends = s.settings.code_asked_at.saturating_add(RENEWAL_GAP_MS);
            let renew_at = gap_ends.max(*expires_at);
            cx.wake_at_unix(renew_at);
            let renewal = (s.now_ms(cx) >= renew_at)
                .then(|| el().key("mobile-renew").a11y_hidden().on_mount(request));
            surface
                .children(qr(link))
                .child(copy(t, link.clone()))
                .children(renewal)
        }
        Pairing::Failed(reason) => surface.child(refused(t, reason)),
    };
    dismissable(surface, TRIGGER, |s: &mut AppState, _| {
        s.settings.open_popover = None;
    })
    .anchored_fit(TRIGGER, Side::Bottom, Align::End, 6.0)
}

fn copy(t: &Tokens, link: String) -> El {
    Button::new("mobile-copy", "Copiar enlace")
        .kind(ButtonKind::Ghost)
        .small()
        .icon(&icons::COPY_FIELD, 13.0)
        .build(t)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            tx.copy(link.clone());
            s.notify("Enlace copiado", tx);
        })
}

fn refused(t: &Tokens, reason: &str) -> El {
    let retry = Button::new("mobile-retry", "Reintentar")
        .kind(ButtonKind::Outline)
        .small()
        .build(t)
        .self_start()
        .on_press(request);
    col()
        .w(240.0)
        .padding(4.0)
        .gap(6.0)
        .child(card_title(t, "No se pudo crear el código"))
        .child(help(reason, t))
        .child(retry)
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
