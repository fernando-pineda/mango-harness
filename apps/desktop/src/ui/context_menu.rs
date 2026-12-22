use std::rc::Rc;

use rune::{
    Color, Cursor, Cx, El, Icon, PointerPress, PopupItem, PopupMenu, Tx, col, el, icon,
    popup_menu_supported, row, text,
};

use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{body_regular, menu, menu_divider};

pub type ContextHandler = Rc<dyn Fn(&mut AppState, &str, &mut Tx)>;

#[derive(Clone)]
pub enum ContextEntry {
    Item {
        id: String,
        label: String,
        icon: Option<&'static Icon>,
        symbol: Option<&'static str>,
        destructive: bool,
        disabled: bool,
    },
    Separator,
}

impl ContextEntry {
    pub fn item(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::Item {
            id: id.into(),
            label: label.into(),
            icon: None,
            symbol: None,
            destructive: false,
            disabled: false,
        }
    }

    pub fn icon(mut self, glyph: &'static Icon) -> Self {
        if let Self::Item { icon, .. } = &mut self {
            *icon = Some(glyph);
        }
        self
    }

    pub fn symbol(mut self, sf: &'static str) -> Self {
        if let Self::Item { symbol, .. } = &mut self {
            *symbol = Some(sf);
        }
        self
    }

    pub fn destructive(mut self) -> Self {
        if let Self::Item { destructive, .. } = &mut self {
            *destructive = true;
        }
        self
    }

    pub fn disabled(mut self, is_disabled: bool) -> Self {
        if let Self::Item { disabled, .. } = &mut self {
            *disabled = is_disabled;
        }
        self
    }
}

#[derive(Clone)]
pub struct ContextMenuState {
    pub x: f32,
    pub y: f32,
    pub entries: Vec<ContextEntry>,
    pub on_pick: ContextHandler,
}

pub fn open(
    s: &mut AppState,
    press: PointerPress,
    entries: Vec<ContextEntry>,
    on_pick: impl Fn(&mut AppState, &str, &mut Tx) + 'static,
    tx: &mut Tx,
) {
    if entries.is_empty() {
        return;
    }
    let handler: ContextHandler = Rc::new(on_pick);
    if popup_menu_supported() {
        let mut popup = PopupMenu::new();
        for entry in &entries {
            match entry {
                ContextEntry::Separator => popup = popup.separator(),
                ContextEntry::Item {
                    id,
                    label,
                    symbol,
                    destructive,
                    disabled,
                    ..
                } => {
                    let mut item = PopupItem::new(id.clone(), label.clone())
                        .enabled(!*disabled)
                        .destructive(*destructive);
                    if let Some(sf) = symbol {
                        item = item.symbol(*sf);
                    }
                    popup = popup.item(item);
                }
            }
        }
        s.context_menu = None;
        let pick = handler.clone();
        tx.popup_menu(popup, press, move |s: &mut AppState, picked, tx| {
            if let Some(id) = picked {
                pick(s, id, tx);
            }
        });
    } else {
        s.context_menu = Some(ContextMenuState {
            x: press.x,
            y: press.y,
            entries,
            on_pick: handler,
        });
    }
}

pub fn close(s: &mut AppState) -> bool {
    s.context_menu.take().is_some()
}

pub fn overlay(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> Option<El> {
    let cm = s.context_menu.as_ref()?;
    let (win_w, win_h) = cx.window_size();
    let est_w = 216.0_f32;
    let est_h = (cm.entries.len() as f32 * 32.0 + 16.0).min(win_h - 16.0);
    let left = cm.x.clamp(8.0, (win_w - est_w - 8.0).max(8.0));
    let top = cm.y.clamp(8.0, (win_h - est_h - 8.0).max(8.0));
    let b = t.board;

    let mut list = col().gap(2.0);
    for (idx, entry) in cm.entries.iter().enumerate() {
        match entry {
            ContextEntry::Separator => {
                list = list.child(menu_divider(t));
            }
            ContextEntry::Item {
                id,
                label,
                icon: glyph,
                destructive,
                disabled,
                ..
            } => {
                let fg = if *disabled {
                    b.text_disabled
                } else if *destructive {
                    b.text_destructive
                } else {
                    b.text_primary
                };
                let icon_color = if *disabled {
                    b.text_disabled
                } else if *destructive {
                    b.text_destructive
                } else {
                    b.foreground_icon_secondary
                };
                let picked_id = id.clone();
                let handler = cm.on_pick.clone();
                let mut item = row()
                    .key(format!("ctx-item-{idx}-{id}"))
                    .role("menuitem")
                    .label(label.clone())
                    .w_full()
                    .h(32.0)
                    .px(10.0)
                    .gap(8.0)
                    .center_y()
                    .radius(8.0)
                    .fill(Color::TRANSPARENT)
                    .children(glyph.map(|g| icon(g, 14.0).color(icon_color).a11y_hidden()))
                    .child(
                        text(label.clone())
                            .font(body_regular())
                            .color(fg)
                            .truncate()
                            .a11y_hidden(),
                    );
                if !*disabled {
                    item = item
                        .cursor(Cursor::Pointer)
                        .hover_fill(b.background_primary_hover)
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            s.context_menu = None;
                            handler(s, &picked_id, tx);
                        });
                }
                list = list.child(item);
            }
        }
    }

    let surface = menu(t, "context-menu", "Context menu")
        .min_w(196.0)
        .max_w(260.0)
        .pin(Some(left), Some(top), None, None)
        .on_escape(|s: &mut AppState, _| {
            s.context_menu = None;
        })
        .child(list);

    Some(
        el().key("context-menu-layer")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .paint_order(2)
            .child(
                el().key("context-menu-backdrop")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .fill(Color::TRANSPARENT)
                    .on_press(|s: &mut AppState| {
                        s.context_menu = None;
                    })
                    .on_secondary_press(|s: &mut AppState, _, _| {
                        s.context_menu = None;
                    }),
            )
            .child(surface),
    )
}
