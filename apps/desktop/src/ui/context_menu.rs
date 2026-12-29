use std::rc::Rc;

use rune::{
    Color, Cursor, Cx, El, Icon, PointerPress, PopupItem, PopupMenu, ScrollSpec, Tx, col, el, icon,
    popup_menu_supported, row, spacer, text,
};

use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{body_regular, icons, menu, menu_divider};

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
    Submenu {
        id: String,
        label: String,
        icon: Option<&'static Icon>,
        entries: Vec<ContextEntry>,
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

    pub fn submenu(
        id: impl Into<String>,
        label: impl Into<String>,
        entries: Vec<ContextEntry>,
    ) -> Self {
        Self::Submenu {
            id: id.into(),
            label: label.into(),
            icon: None,
            entries,
        }
    }

    pub fn icon(mut self, glyph: &'static Icon) -> Self {
        match &mut self {
            Self::Item { icon, .. } | Self::Submenu { icon, .. } => *icon = Some(glyph),
            Self::Separator => {}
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
    pub open_submenu: Option<usize>,
    pub on_pick: ContextHandler,
}

fn build_popup(entries: &[ContextEntry]) -> PopupMenu {
    let mut popup = PopupMenu::new();
    for entry in entries {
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
            ContextEntry::Submenu {
                label,
                entries: children,
                ..
            } => {
                if !children.is_empty() {
                    popup = popup.submenu(label.clone(), build_popup(children));
                }
            }
        }
    }
    popup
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
        let popup = build_popup(&entries);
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
            open_submenu: None,
            on_pick: handler,
        });
    }
}

pub fn close(s: &mut AppState) -> bool {
    s.context_menu.take().is_some()
}

fn estimate_menu_height(entries: &[ContextEntry]) -> f32 {
    let body: f32 = entries
        .iter()
        .map(|entry| match entry {
            ContextEntry::Separator => 3.0,
            ContextEntry::Item { .. } | ContextEntry::Submenu { .. } => 34.0,
        })
        .sum();
    body + 16.0
}

fn entry_offset_y(entries: &[ContextEntry], target_idx: usize) -> f32 {
    let mut y = 0.0;
    for entry in entries.iter().take(target_idx) {
        y += match entry {
            ContextEntry::Separator => 3.0,
            ContextEntry::Item { .. } | ContextEntry::Submenu { .. } => 34.0,
        };
    }
    y
}

pub fn overlay(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> Option<El> {
    let cm = s.context_menu.as_ref()?;
    let (win_w, win_h) = cx.window_size();
    let est_w = 224.0_f32;
    let est_h = estimate_menu_height(&cm.entries).min((win_h - 16.0).max(64.0));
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
                        .on_hover_change(|s: &mut AppState, inside, _| {
                            if inside
                                && let Some(cm) = &mut s.context_menu
                                && cm.open_submenu.is_some()
                            {
                                cm.open_submenu = None;
                            }
                        })
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            s.context_menu = None;
                            handler(s, &picked_id, tx);
                        });
                }
                list = list.child(item);
            }
            ContextEntry::Submenu {
                id,
                label,
                icon: glyph,
                entries: children,
            } => {
                let is_open = cm.open_submenu == Some(idx);
                let disabled = children.is_empty();
                let fg = if disabled {
                    b.text_disabled
                } else {
                    b.text_primary
                };
                let icon_color = if disabled {
                    b.text_disabled
                } else {
                    b.foreground_icon_secondary
                };
                let mut item = row()
                    .key(format!("ctx-item-{idx}-{id}"))
                    .role("menuitem")
                    .label(label.clone())
                    .expanded(is_open)
                    .w_full()
                    .h(32.0)
                    .px(10.0)
                    .gap(8.0)
                    .center_y()
                    .radius(8.0)
                    .fill(if is_open {
                        b.background_primary_hover
                    } else {
                        Color::TRANSPARENT
                    })
                    .children(glyph.map(|g| icon(g, 14.0).color(icon_color).a11y_hidden()))
                    .child(
                        text(label.clone())
                            .font(body_regular())
                            .color(fg)
                            .truncate()
                            .a11y_hidden(),
                    )
                    .child(spacer())
                    .child(
                        icon(&icons::CHEVRON_RIGHT, 13.0)
                            .color(icon_color)
                            .a11y_hidden(),
                    );
                if !disabled {
                    item = item
                        .cursor(Cursor::Pointer)
                        .hover_fill(b.background_primary_hover)
                        .on_hover_change(move |s: &mut AppState, inside, _| {
                            if inside
                                && let Some(cm) = &mut s.context_menu
                                && cm.open_submenu != Some(idx)
                            {
                                cm.open_submenu = Some(idx);
                            }
                        })
                        .on_press(move |s: &mut AppState| {
                            if let Some(cm) = &mut s.context_menu {
                                cm.open_submenu = Some(idx);
                            }
                        });
                }
                list = list.child(item);
            }
        }
    }

    let surface = menu(t, "context-menu", "Context menu")
        .w(est_w)
        .pin(Some(left), Some(top), None, None)
        .on_escape(|s: &mut AppState, _| {
            s.context_menu = None;
        })
        .child(list);

    let submenu_surface = cm.open_submenu.and_then(|sub_idx| {
        let ContextEntry::Submenu {
            label,
            entries: children,
            ..
        } = cm.entries.get(sub_idx)?
        else {
            return None;
        };
        if children.is_empty() {
            return None;
        }
        let sub_w = 240.0_f32;
        let max_sub_h = (win_h - 16.0).max(96.0);
        let sub_h = estimate_menu_height(children).min(max_sub_h);
        let right_x = left + est_w + 4.0;
        let sub_left = if right_x + sub_w <= win_w - 8.0 {
            right_x
        } else {
            (left - sub_w - 4.0).max(8.0)
        };
        let desired_top = top + entry_offset_y(&cm.entries, sub_idx);
        let sub_top = desired_top.clamp(8.0, (win_h - sub_h - 8.0).max(8.0));

        let mut sub_list = col()
            .gap(2.0)
            .max_h(max_sub_h - 12.0)
            .scroll(ScrollSpec::default());
        for (cidx, child) in children.iter().enumerate() {
            match child {
                ContextEntry::Separator => {
                    sub_list = sub_list.child(menu_divider(t));
                }
                ContextEntry::Item {
                    id,
                    label: child_label,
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
                        .key(format!("ctx-subitem-{sub_idx}-{cidx}-{id}"))
                        .role("menuitem")
                        .label(child_label.clone())
                        .w_full()
                        .h(32.0)
                        .px(10.0)
                        .gap(8.0)
                        .center_y()
                        .radius(8.0)
                        .fill(Color::TRANSPARENT)
                        .children(glyph.map(|g| icon(g, 14.0).color(icon_color).a11y_hidden()))
                        .child(
                            text(child_label.clone())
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
                    sub_list = sub_list.child(item);
                }
                ContextEntry::Submenu { .. } => {}
            }
        }

        Some(
            menu(t, "context-submenu", label.clone())
                .min_w(180.0)
                .max_w(240.0)
                .pin(Some(sub_left), Some(sub_top), None, None)
                .on_escape(|s: &mut AppState, _| {
                    if let Some(cm) = &mut s.context_menu {
                        cm.open_submenu = None;
                    }
                })
                .child(sub_list),
        )
    });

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
            .child(surface)
            .children(submenu_surface),
    )
}
