use rune::{Color, El, TextStyle, Tx, col, el, row, text};

use super::drafts::{self, Field};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{Button, ButtonSize, Select, mono, sans, switch, text_area, text_field};

pub fn line(value: impl Into<String>, style: TextStyle, color: Color) -> El {
    text(value.into()).font(style).color(color)
}

pub fn note(value: impl Into<String>, line_height: f32, t: &Tokens) -> El {
    line(value, sans(11.0, 400.0, line_height, 0.0), t.muted).wrap()
}

pub fn help(value: impl Into<String>, t: &Tokens) -> El {
    line(value, sans(10.5, 400.0, 15.2, 0.0), t.muted).wrap()
}

pub fn head(t: &Tokens, title: &str, subtitle: &str, action: Option<El>) -> El {
    let titles = col()
        .gap(4.0)
        .child(line(title, sans(20.0, 600.0, 26.0, -0.022), t.text).role("heading"))
        .child(line(subtitle, sans(11.5, 400.0, 16.7, 0.0), t.muted));
    row()
        .items_start()
        .justify_between()
        .gap(20.0)
        .child(titles)
        .children(action)
}

pub fn primary(t: &Tokens, key: &str, label: &str) -> El {
    Button::new(key, label).size(ButtonSize::Small).build(t)
}

pub fn list(t: &Tokens, rows: impl IntoIterator<Item = El>) -> El {
    let rows: Vec<El> = rows.into_iter().collect();
    let count = rows.len();
    let lined = rows.into_iter().enumerate().map(|(at, row)| {
        let bottom = if at + 1 == count { 1.0 } else { 0.0 };
        row.border_sides([1.0, 0.0, bottom, 0.0], t.line_soft)
            .border_layout()
    });
    col().mt(18.0).max_w(660.0).gap(2.0).children(lined)
}

pub fn item(t: &Tokens, name: &str, detail: Option<String>, value: El) -> El {
    let mut main = col()
        .gap(2.0)
        .child(line(name, sans(12.5, 500.0, 18.1, 0.0), t.text));
    if let Some(detail) = detail {
        main = main.child(line(detail, sans(11.0, 400.0, 16.0, 0.0), t.muted));
    }
    row()
        .min_h(48.0)
        .center_y()
        .justify_between()
        .gap(20.0)
        .child(main)
        .child(value)
}

pub fn value(t: &Tokens, text: impl Into<String>) -> El {
    line(text, sans(12.0, 400.0, 17.4, 0.0), t.muted)
}

pub fn field(t: &Tokens, name: &str, control: El) -> El {
    col()
        .min_w(0.0)
        .gap(6.0)
        .child(field_name(t, name))
        .child(control)
}

pub fn field_name(t: &Tokens, name: &str) -> El {
    line(name, sans(11.0, 600.0, 16.0, 0.004), t.text_2).truncate()
}

pub fn input(s: &AppState, t: &Tokens, field: Field, key: &str, name: &str, path: bool) -> El {
    let edit = drafts::edit(s, field);
    text_field(t, key, &edit, name, "", path, drafts::edit_mut(field)).px(10.0)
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
    mono(11.5, 400.0, 18.975, -0.005)
}

pub fn select(
    s: &AppState,
    key: &'static str,
    name: &str,
    current: &str,
    options: Vec<String>,
    choose: impl Fn(&mut AppState, &str) + 'static,
) -> Select<AppState> {
    Select::new(
        key,
        name,
        current,
        options.into_iter().map(|o| (o.clone(), o)),
        move |s: &mut AppState, _: &mut Tx| s.settings.toggle_popover(key),
        move |s: &mut AppState, id: &str, _: &mut Tx| {
            s.settings.open_popover = None;
            choose(s, id);
        },
    )
    .open(s.settings.open_popover == Some(key))
}

pub fn card(title: El, control: El) -> El {
    col().gap(9.0).child(
        row()
            .center_y()
            .justify_between()
            .gap(12.0)
            .child(title)
            .child(control),
    )
}

pub fn card_title(t: &Tokens, name: &str) -> El {
    line(name, sans(12.0, 600.0, 17.4, -0.004), t.text)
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
        .child(el().grow(1.0).min_w(0.0).child(left.w_full()))
        .child(el().w(right_width).child(right.w_full()))
}
