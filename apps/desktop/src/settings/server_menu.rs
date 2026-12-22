use mh_i18n::Text;
use mh_protocol::connectors::Server;
use rune::{Align, El, HasPopup, Side, Tx, text};

use super::parts::{confirmation as confirm, secondary};
use super::{servers, texts};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{
    MENU_GAP, POPOVER_GAP, POPOVERS, attach, body_medium, dismissable, icon_button, icons, menu,
    menu_item,
};

const CHANGE: &str = "server-change";
const DISCONNECT: &str = "server-disconnect";
const CANCEL: &str = "disconnect-cancel";

pub struct Acting {
    server: String,
    disconnects: bool,
}

impl Acting {
    pub fn is_on(&self, server: &Server) -> bool {
        self.server == server.id
    }
}

fn close(s: &mut AppState, _: &mut Tx) {
    s.settings.acting = None;
}

pub fn button(s: &AppState, t: &Tokens, server: &Server) -> Option<El> {
    let changes = !server.credentials.is_empty() && !servers::awaits(s, server);
    let disconnects = server.connected || server.added || server.authorization_url.is_some();
    if !changes && !disconnects {
        return None;
    }
    let id = server.id.clone();
    let key = format!("server-menu-{id}");
    let acting = s.settings.acting.as_ref().filter(|x| x.is_on(server));
    let is_open = acting.is_some();
    let label = texts::options_of(t.lang, &server.name);
    let button = icon_button(t, key.clone(), label, &icons::MORE, 16.0, 24.0)
        .has_popup(HasPopup::Menu)
        .expanded(is_open)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if is_open {
                return close(s, tx);
            }
            s.settings.acting = Some(Acting {
                server: id.clone(),
                disconnects: false,
            });
            tx.focus_when_shown(if changes { CHANGE } else { DISCONNECT }, tx.by_keys());
        });
    let surface = acting.map(|acting| {
        if acting.disconnects {
            let ask = dismissable(confirmation(t, server), &key, close);
            attach(ask, &key, Side::Bottom, Align::End, POPOVER_GAP)
        } else {
            let options = options(t, server, changes, disconnects);
            attach(
                dismissable(options, &key, close),
                &key,
                Side::Bottom,
                Align::End,
                MENU_GAP,
            )
        }
    });
    Some(match surface {
        Some(surface) => button.portal(POPOVERS, surface),
        None => button.group_opacity(0.0, 1.0),
    })
}

fn options(t: &Tokens, server: &Server, changes: bool, disconnects: bool) -> El {
    let option = |key: &str, label: Text| {
        let label = label.get(t.lang);
        menu_item(t, key, label, false).role("menuitem").child(
            text(label)
                .font(body_medium())
                .color(t.board.text_primary)
                .a11y_hidden(),
        )
    };
    let (changed, disconnected) = (server.id.clone(), server.id.clone());
    let change = option(CHANGE, texts::CHANGE_DETAILS)
        .on_press(move |s: &mut AppState| servers::change(s, &changed));
    let disconnect =
        option(DISCONNECT, texts::DISCONNECT).on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.settings.acting = Some(Acting {
                server: disconnected.clone(),
                disconnects: true,
            });
            tx.focus_when_shown(CANCEL, tx.by_keys());
        });
    let label = texts::options_of(t.lang, &server.name);
    menu(t, "server-menu", label)
        .children(changes.then_some(change))
        .children(disconnects.then_some(disconnect))
}

fn confirmation(t: &Tokens, server: &Server) -> El {
    let title = texts::disconnects(t.lang, &server.name);
    let outcome = if server.added {
        texts::LEAVES
    } else if server.credentials.is_empty() {
        texts::STAYS
    } else {
        texts::STAYS_WITH_DETAILS
    };
    let disconnected = server.clone();
    confirm(
        t,
        "server-disconnects",
        title,
        outcome.get(t.lang).into(),
        secondary(t, CANCEL, texts::CANCEL.get(t.lang)).on_press(close),
        ("disconnect-confirm", texts::DISCONNECT),
        move |s, _| {
            s.settings.acting = None;
            servers::disconnect(s, &disconnected);
        },
    )
}
