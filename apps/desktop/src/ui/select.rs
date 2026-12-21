use std::rc::Rc;

use rune::{Align, Cursor, El, HasPopup, Side, Tx, icon, row, text};

use super::{POPOVERS, dismissable, icons, menu_item, popover_surface, sans};
use crate::theme::Tokens;

type Handler<S> = Rc<dyn Fn(&mut S, &mut Tx)>;
type Choose<S> = Rc<dyn Fn(&mut S, &str, &mut Tx)>;

pub struct Select<S: 'static> {
    key: String,
    label: String,
    current: String,
    options: Vec<(String, String)>,
    open: bool,
    disabled: bool,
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

    pub fn build(self, t: &Tokens) -> El {
        let shown = self
            .options
            .iter()
            .find(|(id, _)| *id == self.current)
            .map_or(self.current.clone(), |(_, label)| label.clone());
        let option_key = |id: &str| format!("{}-{id}", self.key);
        let menu_key = format!("{}-menu", self.key);
        let trigger = row()
            .key(self.key.clone())
            .role("combobox")
            .label(self.label.clone())
            .a11y_value(shown.clone())
            .has_popup(HasPopup::Listbox)
            .expanded(self.open)
            .h(32.0)
            .px(9.0)
            .gap(8.0)
            .center_y()
            .justify_between()
            .radius(8.0)
            .fill(t.composer)
            .border(1.0, t.line)
            .child(
                text(shown)
                    .font(sans(11.5, 400.0, 16.0, 0.0))
                    .color(t.text)
                    .truncate()
                    .a11y_hidden(),
            )
            .child(
                icon(&icons::CHEVRON_DOWN, 16.0)
                    .color(t.muted)
                    .a11y_hidden(),
            );
        if self.disabled {
            return trigger.opacity(0.5).disabled(true);
        }
        let toggle = Rc::clone(&self.toggle);
        let entry = self
            .options
            .iter()
            .find(|(id, _)| *id == self.current)
            .or(self.options.first())
            .filter(|_| !self.open)
            .map(|(id, _)| option_key(id));
        let trigger = trigger
            .controls(menu_key.clone())
            .hover(t.hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 2.0, t.blue)
            .on_press(move |s: &mut S, tx: &mut Tx| {
                toggle(s, tx);
                if let Some(option) = &entry {
                    tx.focus_when_shown(option.clone(), false);
                }
            });
        if !self.open {
            return trigger;
        }
        let mut menu = popover_surface(t, menu_key, self.label.clone(), 10.0)
            .role("listbox")
            .focus_group()
            .min_w(140.0)
            .padding(4.0)
            .gap(1.0);
        for (id, label) in &self.options {
            let choose = Rc::clone(&self.choose);
            let active = *id == self.current;
            let chosen = id.clone();
            menu = menu.child(
                menu_item(t, option_key(id), label.clone(), active)
                    .h(28.0)
                    .child(
                        text(label.clone())
                            .font(sans(11.5, 400.0, 16.0, 0.0))
                            .color(if active { t.text } else { t.text_2 })
                            .a11y_hidden(),
                    )
                    .on_press(move |s: &mut S, tx: &mut Tx| choose(s, &chosen, tx)),
            );
        }
        let toggle = self.toggle;
        trigger.portal(
            POPOVERS,
            dismissable(menu, &self.key, move |s: &mut S, tx| toggle(s, tx)).anchored_fit(
                self.key.clone(),
                Side::Bottom,
                Align::Start,
                4.0,
            ),
        )
    }
}
