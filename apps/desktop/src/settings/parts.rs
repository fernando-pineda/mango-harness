use mh_i18n::Text;
use rune::{Color, Cx, El, TextStyle, Tx, col, el, row, text};

use super::drafts::{self, Field};
use super::{close, texts};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{
    Button, ButtonKind, ButtonSize, CloseSize, Select, body_2_medium, body_2_regular, body_medium,
    body_regular, close_button, field_label, modal_header, modal_page, modal_title, mono, popover,
    switch, text_area, text_field,
};

pub fn line(value: impl Into<String>, style: TextStyle, color: Color) -> El {
    text(value.into()).font(style).color(color)
}

pub fn help(value: impl Into<String>, t: &Tokens) -> El {
    line(value, body_2_regular(), t.board.text_secondary).wrap()
}

pub fn page(key: &str, header: El, body: El) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(header)
        .child(modal_page(format!("{key}-page")).child(body))
}

pub fn head(t: &Tokens, title: &str, about: &str, action: Option<El>) -> El {
    let titles = col()
        .gap(2.0)
        .child(modal_title(t, title))
        .child(help(about, t));
    header(t, titles, action)
}

pub fn header(t: &Tokens, title: El, action: Option<El>) -> El {
    let close = close_button(t, "settings-close", texts::CLOSE.get(t.lang), CloseSize::Sm)
        .help(texts::CLOSE.get(t.lang))
        .on_press(close);
    modal_header(title, action.into_iter().chain([close]))
}

pub fn primary(t: &Tokens, key: &str, label: &str) -> El {
    Button::new(key, label).size(ButtonSize::Small).build(t)
}

pub fn section(t: &Tokens, name: &str) -> El {
    line(name, body_2_medium(), t.board.text_secondary)
}

pub fn list(t: &Tokens, rows: impl IntoIterator<Item = El>) -> El {
    let rows = rows.into_iter().enumerate().map(|(at, row)| {
        let top = if at > 0 { 1.0 } else { 0.0 };
        row.border_sides([top, 0.0, 0.0, 0.0], t.board.separator_border)
            .border_layout()
    });
    col().children(rows)
}

pub fn item(t: &Tokens, name: &str, detail: Option<String>, value: El) -> El {
    let name = line(name, body_regular(), t.board.text_primary);
    row()
        .min_h(52.0)
        .py(10.0)
        .center_y()
        .gap(16.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(name)
                .children(detail.map(|detail| help(detail, t))),
        )
        .child(value)
}

pub fn value(t: &Tokens, text: impl Into<String>) -> El {
    line(text, body_regular(), t.board.text_secondary)
}

pub fn field(t: &Tokens, name: &str, control: El) -> El {
    col()
        .min_w(0.0)
        .gap(6.0)
        .child(field_label(t, name).truncate())
        .child(control)
}

pub fn input(s: &AppState, t: &Tokens, field: Field, key: &str, name: &str, path: bool) -> El {
    let edit = drafts::edit(s, field);
    text_field(t, key, &edit, name, "", path, drafts::edit_mut(field))
}

pub fn area(
    s: &AppState,
    t: &Tokens,
    field: Field,
    key: &str,
    name: &str,
    style: TextStyle,
    height: f32,
) -> El {
    let edit = drafts::edit(s, field);
    text_area(t, key, &edit, name, style, height, drafts::edit_mut(field)).border_layout()
}

pub fn code() -> TextStyle {
    mono(13.0, 400.0, 20.0, 0.0)
}

pub fn select(
    s: &AppState,
    cx: &Cx<AppState>,
    key: &str,
    name: &str,
    current: &str,
    options: impl IntoIterator<Item = (String, String)>,
    choose: impl Fn(&mut AppState, &str) + 'static,
) -> Select<AppState> {
    let toggled = key.to_owned();
    let select = Select::new(
        key,
        name,
        current,
        options,
        move |s: &mut AppState, _: &mut Tx| s.settings.toggle_popover(&toggled),
        move |s: &mut AppState, id: &str, _: &mut Tx| {
            s.settings.open_popover = None;
            choose(s, id);
        },
    );
    if s.settings.open_popover.as_deref() != Some(key) {
        return select;
    }
    let trigger = cx.layout(key).map_or(0.0, |[_, _, width, _]| width);
    select.open(true).menu_width(trigger)
}

pub fn named_by_id(ids: Vec<String>) -> impl Iterator<Item = (String, String)> {
    ids.into_iter().map(|id| (id.clone(), id))
}

pub fn secondary(t: &Tokens, key: &str, label: &str) -> El {
    Button::new(key, label)
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Small)
        .build(t)
}

pub fn confirmation(
    t: &Tokens,
    key: &str,
    title: String,
    outcome: String,
    cancel: El,
    confirm: (&str, Text),
    act: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let (confirm_key, label) = confirm;
    let confirm = Button::new(confirm_key, label.get(t.lang))
        .kind(ButtonKind::Danger)
        .size(ButtonSize::Small)
        .build(t)
        .on_press(act);
    popover(t, key, title.clone())
        .role("alertdialog")
        .w(320.0)
        .child(line(title, body_medium(), t.board.text_primary).wrap())
        .child(help(outcome, t))
        .child(row().gap(8.0).justify_end().child(cancel).child(confirm))
}

pub fn group(title: El, control: El) -> El {
    col().gap(8.0).child(
        row()
            .center_y()
            .justify_between()
            .gap(12.0)
            .child(title)
            .child(control.shrink()),
    )
}

pub fn toggle(
    t: &Tokens,
    key: &str,
    name: &str,
    on: bool,
    flip: impl Fn(&mut AppState) + 'static,
) -> El {
    switch(t, key, name, on).on_press(move |s: &mut AppState| flip(s))
}

pub fn two_columns(left: El, right: El, right_width: f32, gap: f32) -> El {
    row()
        .items_start()
        .gap(gap)
        .child(el().grow(1.0).min_w(120.0).child(left.w_full()))
        .child(el().w(right_width).shrink().child(right.w_full()))
}
