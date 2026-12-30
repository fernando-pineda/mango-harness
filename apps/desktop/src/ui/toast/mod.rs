mod texts;

use rune::{
    Beat, Curve, Easing, Effect, El, LoopSpec, Sequence, Spring, Transition, Tx, TxHandler, Vec2,
    col, el, icon, row, text,
};

use super::{CloseSize, body_medium, body_regular, close_button, icons, shadowed};
use crate::theme::Tokens;

const SHOWN_SECS: f64 = 5.0;
const MIN_LEFT_SECS: f64 = 0.001;
const MAX_SHOWN: usize = 3;
const MAX_CHARS: usize = 200;
const WIDTH: f32 = 400.0;
const ENTER: Curve = Curve::tween(0.25, Easing::EASE_OUT);
const EXIT: Curve = Curve::tween(0.18, Easing::EASE_OUT);
const CLOSE_GAP: Spring = Spring::new(0.23, 0.0);
const COUNTDOWN: &[Beat] = &[
    Beat::new(0.0),
    Beat::new(SHOWN_SECS)
        .translate(-WIDTH, 0.0)
        .easing(Easing::LINEAR),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastStatus {
    Neutral,
    Information,
    Success,
    Error,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    pub description: Option<String>,
    pub status: ToastStatus,
    id: u64,
    run: u64,
    left: f64,
}

#[derive(Debug, Default)]
pub struct Toasts {
    shown: Vec<Toast>,
    runs: u64,
    clock: f64,
    hovered: bool,
    focused: bool,
}

impl Toasts {
    pub fn last(&self) -> Option<&Toast> {
        self.shown.last()
    }

    pub fn show(&mut self, status: ToastStatus, text: impl Into<String>, tx: &mut Tx) {
        self.show_with_description(status, text, None::<String>, tx);
    }

    pub fn show_with_description(
        &mut self,
        status: ToastStatus,
        text: impl Into<String>,
        description: Option<impl Into<String>>,
        tx: &mut Tx,
    ) {
        self.spend(tx.clock());
        let text: String = text.into();
        let text: String = text
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(MAX_CHARS)
            .collect();
        let description = description
            .map(Into::into)
            .map(|d| d.trim().chars().take(MAX_CHARS).collect::<String>())
            .filter(|d| !d.is_empty());
        if status == ToastStatus::Error {
            self.shown.retain(|toast| toast.status == status);
            if self.shown.is_empty() {
                self.hovered = false;
                self.focused = false;
            }
        }
        self.runs += 1;
        let run = self.runs;
        let same =
            |t: &&mut Toast| t.text == text && t.description == description && t.status == status;
        if let Some(toast) = self.shown.iter_mut().find(same) {
            (toast.run, toast.left) = (run, SHOWN_SECS);
        } else {
            self.shown.push(Toast {
                text,
                description,
                status,
                id: run,
                run,
                left: SHOWN_SECS,
            });
        }
        if self.shown.len() > MAX_SHOWN {
            let oldest = self.shown.iter().map(|toast| toast.run).min();
            self.shown.retain(|toast| Some(toast.run) != oldest);
        }
        tx.animated();
        self.wake(tx);
    }

    pub fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        self.spend(clock);
        let before = self.shown.len();
        self.shown.retain(|toast| toast.left > MIN_LEFT_SECS);
        if self.shown.is_empty() {
            self.hovered = false;
            self.focused = false;
        }
        let changed = self.shown.len() != before;
        if changed {
            tx.animated();
        }
        self.wake(tx);
        changed
    }

    fn dismiss(&mut self, id: u64, tx: &mut Tx) {
        self.spend(tx.clock());
        self.shown.retain(|toast| toast.id != id);
        if self.shown.is_empty() {
            self.hovered = false;
            self.focused = false;
        }
        self.wake(tx);
    }

    fn hold(&mut self, change: impl FnOnce(&mut Self), tx: &mut Tx) {
        self.spend(tx.clock());
        change(self);
        self.wake(tx);
    }

    fn held(&self) -> bool {
        self.hovered || self.focused
    }

    fn spend(&mut self, clock: f64) {
        let passed = clock - self.clock;
        self.clock = clock;
        if !self.held() {
            for toast in &mut self.shown {
                toast.left -= passed;
            }
        }
    }

    fn wake(&self, tx: &mut Tx) {
        let next = self.shown.iter().map(|t| t.left).min_by(f64::total_cmp);
        if let Some(left) = next.filter(|_| !self.held()) {
            tx.wake_at_key(crate::app::WAKE_TOAST, self.clock + left);
        } else {
            tx.cancel_wake(crate::app::WAKE_TOAST);
        }
    }

    pub fn view<S: 'static>(&self, t: &Tokens, lens: fn(&mut S) -> &mut Self) -> El {
        let cards = self.shown.iter().map(|toast| {
            let id = toast.id;
            let close = close_button(
                t,
                format!("toast-close-{id}"),
                texts::DISMISS.get(t.lang),
                CloseSize::Xs,
            )
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut S, tx: &mut Tx| lens(s).dismiss(id, tx));
            let speed = if self.held() { 0.0 } else { 1.0 };
            let title_only = toast.description.is_none();
            let close_holder = if title_only {
                row()
                    .pin(None, Some(0.0), Some(12.0), Some(0.0))
                    .center_y()
                    .child(close)
            } else {
                row().pin(None, Some(12.0), Some(12.0), None).child(close)
            };
            card(t, toast)
                .child(countdown(t, toast.run).time_scale(speed))
                .child(close_holder)
        });
        col()
            .key("toasts")
            .role("region")
            .label(texts::NOTIFICATIONS.get(t.lang))
            .w(WIDTH)
            .gap(12.0)
            .on_hover_change(move |s: &mut S, inside, tx| {
                lens(s).hold(|toasts| toasts.hovered = inside, tx);
            })
            .on_focus_within_change(move |s: &mut S, inside, tx| {
                lens(s).hold(|toasts| toasts.focused = inside, tx);
            })
            .children(cards)
    }
}

pub(super) fn toast_sample(t: &Tokens, status: ToastStatus, text: &str) -> El {
    let toast = Toast {
        text: text.into(),
        description: None,
        status,
        id: 0,
        run: 0,
        left: SHOWN_SECS,
    };
    card(t, &toast).key(text)
}

fn card(t: &Tokens, toast: &Toast) -> El {
    let b = t.board;
    let (role, name, glyph, fill, ink) = match toast.status {
        ToastStatus::Neutral => (
            "status",
            texts::NOTICE,
            &icons::NOTIFICATION,
            b.background_tertiary_default,
            b.text_secondary,
        ),
        ToastStatus::Information => (
            "status",
            texts::INFORMATION,
            &icons::INFORMATION,
            b.notification_information_background,
            b.notification_information_foreground,
        ),
        ToastStatus::Success => (
            "status",
            texts::SUCCESS,
            &icons::SUCCESS,
            b.notification_success_background,
            b.notification_success_foreground,
        ),
        ToastStatus::Error => (
            "alert",
            texts::ERROR,
            &icons::ERROR,
            b.notification_error_background,
            b.notification_error_foreground,
        ),
    };
    let from = Effect {
        opacity: 0.0,
        scale: 0.97,
        offset: Vec2::new(0.0, 12.0),
        blur: 4.0,
        ..Effect::IDENTITY
    };
    let to = Effect {
        scale: 0.96,
        offset: Vec2::new(0.0, 8.0),
        blur: 3.0,
        ..from
    };
    let visual = el()
        .size(40.0, 40.0)
        .shrink()
        .center()
        .radius(20.0)
        .fill(fill)
        .role("img")
        .label(name.get(t.lang))
        .child(icon(glyph, 20.0).color(ink).a11y_hidden());
    let title_only = toast.description.is_none();
    let content = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(
            text(toast.text.clone())
                .font(body_medium())
                .color(b.text_primary)
                .wrap(),
        )
        .children(toast.description.as_ref().map(|desc| {
            text(desc.clone())
                .font(body_regular())
                .color(b.text_secondary)
                .wrap()
        }));
    let layout = if title_only {
        row().center_y()
    } else {
        row().items_start()
    };
    let card = layout
        .key(format!("toast-{}", toast.id))
        .role(role)
        .w_full()
        .gap(12.0)
        .pl(16.0)
        .pr(44.0)
        .py(16.0)
        .radius(16.0)
        .clip_rounded(16.0)
        .fill(b.background_primary_default)
        .border(1.0, b.border_button_default)
        .border_layout()
        .on_press(TxHandler::any(|tx| tx.live_only()))
        .focusable(false)
        .preserve_focus_on_press(true)
        .motion(CLOSE_GAP)
        .transition(Transition {
            insertion: from,
            removal: to,
            ..Transition::identity()
        })
        .transition_motion(ENTER, EXIT)
        .child(visual)
        .child(content);
    shadowed(card, &b.shadow_dropdown)
}

fn countdown(t: &Tokens, run: u64) -> El {
    el().key(format!("toast-countdown-{run}"))
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .h(3.0)
        .fill(t.board.accent_600)
        .a11y_hidden()
        .looping(LoopSpec::sequence(Sequence::new(COUNTDOWN)))
}
