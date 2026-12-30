use std::f32::consts::PI;
use std::rc::Rc;

use rune::{Align, Cursor, El, HasPopup, Side, Tx, col, icon, row, text};

use super::button::{SLIDE, with_offset_ring};
use super::surface::fading_scroll;
use super::{
    MENU_GAP, POPOVERS, attach, body_medium, dismissable, icons, menu, menu_item, shadowed,
};
use crate::theme::Tokens;

const RADIUS: f32 = 8.0;
const LIST_MAX_H: f32 = 232.0;

type Handler<S> = Rc<dyn Fn(&mut S, &mut Tx)>;
type Choose<S> = Rc<dyn Fn(&mut S, &str, &mut Tx)>;
type LeadingIcon = Rc<dyn Fn(&str, &Tokens) -> El>;

pub struct Select<S: 'static> {
    key: String,
    label: String,
    current: String,
    options: Vec<(String, String)>,
    open: bool,
    disabled: bool,
    menu_width: f32,
    leading: Option<LeadingIcon>,
    toggle: Handler<S>,
    choose: Choose<S>,
}

impl<S: 'static> Select<S> {
    pub fn new(
        key: impl Into<String>,
        label: impl Into<String>,
        current: impl Into<String>,
        options: impl IntoIterator<Item = (String, String)>,
        toggle: impl Fn(&mut S, &mut Tx) + 'static,
        choose: impl Fn(&mut S, &str, &mut Tx) + 'static,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            current: current.into(),
            options: options.into_iter().collect(),
            open: false,
            disabled: false,
            menu_width: 0.0,
            leading: None,
            toggle: Rc::new(toggle),
            choose: Rc::new(choose),
        }
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn menu_width(mut self, width: f32) -> Self {
        self.menu_width = width;
        self
    }

    pub fn leading_icon(mut self, icon_fn: impl Fn(&str, &Tokens) -> El + 'static) -> Self {
        self.leading = Some(Rc::new(icon_fn));
        self
    }

    pub fn build(self, t: &Tokens) -> El {
        let b = t.board;
        let shown = self
            .options
            .iter()
            .find(|(id, _)| *id == self.current)
            .map_or(self.current.clone(), |(_, label)| label.clone());
        let option_key = |id: &str| format!("{}-{}", self.key, id.replace('/', "-"));
        let menu_key = format!("{}-menu", self.key);
        let (fill, ink) = if self.disabled {
            (b.background_primary_disabled, b.text_tertiary)
        } else {
            (b.background_primary_default, b.text_primary)
        };
        let trigger_content = match &self.leading {
            Some(make_icon) => row()
                .grow(1.0)
                .min_w(0.0)
                .center_y()
                .gap(7.0)
                .child(make_icon(&self.current, t).shrink())
                .child(
                    text(shown.clone())
                        .font(body_medium())
                        .color(ink)
                        .truncate()
                        .a11y_hidden(),
                ),
            None => row().grow(1.0).min_w(0.0).center_y().child(
                text(shown.clone())
                    .font(body_medium())
                    .color(ink)
                    .truncate()
                    .a11y_hidden(),
            ),
        };
        let trigger = row()
            .key(self.key.clone())
            .role("combobox")
            .label(self.label.clone())
            .a11y_value(shown)
            .has_popup(HasPopup::Listbox)
            .expanded(self.open)
            .min_h(32.0)
            .px(9.0)
            .py(4.0)
            .gap(4.0)
            .center_y()
            .justify_between()
            .radius(RADIUS)
            .fill(fill)
            .border(1.0, b.border_button_default)
            .child(trigger_content)
            .child(
                icon(&icons::CHEVRON_DOWN_SMALL, 16.0)
                    .color(b.text_secondary)
                    .rotate(if self.open { PI } else { 0.0 })
                    .rotate_motion(SLIDE)
                    .shrink()
                    .a11y_hidden(),
            );
        if self.disabled {
            return trigger.cursor(Cursor::NotAllowed).disabled(true);
        }
        let toggle = Rc::clone(&self.toggle);
        let first = self
            .options
            .iter()
            .find(|(id, _)| *id == self.current)
            .or(self.options.first())
            .map_or(menu_key.clone(), |(id, _)| option_key(id));
        let entry = (!self.open).then_some(first);
        let trigger = with_offset_ring(shadowed(trigger, &b.shadow_xs), RADIUS, b)
            .controls(menu_key.clone())
            .hover_fill(b.background_primary_hover)
            .hover_border(b.border_button_hover)
            .press_fill(b.background_primary_hover)
            .press_border(b.border_button_hover)
            .hover_motion(SLIDE, SLIDE)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .press_on_down()
            .on_press(move |s: &mut S, tx: &mut Tx| {
                toggle(s, tx);
                if let Some(option) = &entry {
                    tx.focus_when_shown(option.clone(), tx.by_keys());
                }
            });
        if !self.open {
            return trigger;
        }
        let leading = self.leading.clone();
        let options = self.options.iter().map(|(id, label)| {
            let choose = Rc::clone(&self.choose);
            let chosen = id.clone();
            let mut item = menu_item(t, option_key(id), label.clone(), *id == self.current)
                .help(label.clone());
            if let Some(make_icon) = &leading {
                item = item.child(make_icon(id, t).shrink());
            }
            item.child(
                text(label.clone())
                    .font(body_medium())
                    .color(b.text_primary)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate()
                    .a11y_hidden(),
            )
            .on_press(move |s: &mut S, tx: &mut Tx| choose(s, &chosen, tx))
        });
        let list = menu(t, menu_key, self.label.clone())
            .role("listbox")
            .min_w(self.menu_width)
            .max_w(420.0)
            .child(fading_scroll(col().max_h(LIST_MAX_H).gap(4.0)).children(options));
        let toggle = self.toggle;
        let list = dismissable(list, &self.key, move |s: &mut S, tx| toggle(s, tx));
        trigger.portal(
            POPOVERS,
            attach(list, &self.key, Side::Bottom, Align::Start, MENU_GAP),
        )
    }
}
