use mh_i18n::Text;
use mh_protocol::agents::Agent;
use rune::{Color, El, Shadow, Tx, auto_grow, col, el, icon, row, spacer, text, text_input};

use super::{actions, drawer, texts, voice};
use crate::app::AppState;
use crate::shell::texts as words;
use crate::theme::Tokens;
use crate::ui::{self, icons, sans};

pub const NOTE_KEY: &str = "request-note";
pub const SEND_KEY: &str = "request-send";
pub const MIC_KEY: &str = "request-mic";

pub fn blocked(agent: &Agent, gate: &Option<String>) -> Option<Text> {
    let open = agent.gate_id();
    if open == *gate {
        (!drawer::takes_messages(agent)).then_some(texts::AT_WORK)
    } else if open.is_none() {
        Some(texts::CLOSED_GATE)
    } else {
        Some(texts::STALE_GATE)
    }
}

pub fn view(t: &Tokens, s: &AppState, agent: &Agent) -> El {
    let shades = if s.dark() {
        [
            (12.0, 30.0, Color::BLACK.alpha(0.36)),
            (2.0, 6.0, Color::BLACK.alpha(0.22)),
        ]
    } else {
        [
            (12.0, 28.0, Color::srgb(0x141419).alpha(0.14)),
            (2.0, 6.0, Color::srgb(0x141419).alpha(0.06)),
        ]
    };
    let draft = s.panel.drafts.get(&agent.id);
    let held = if draft.is_some_and(|draft| draft.sent.is_some()) {
        Some((texts::WAITING, t.muted))
    } else {
        let blocked = draft.and_then(|draft| blocked(agent, &draft.gate));
        blocked.map(|why| (why, t.amber))
    };
    let recorded = draft.and_then(|draft| Some((draft, draft.voice.as_ref()?)));
    let content = match recorded {
        Some((draft, recording)) => voice::view(t, agent, draft, recording),
        None => [note(t, s, agent), bar(t, agent, held)],
    };
    let escaping = agent.id.clone();
    let label = if drawer::has_review(agent) {
        texts::request_from
    } else {
        texts::reply_to
    };
    let float = col()
        .key("request-float")
        .role("group")
        .label(label(t.lang, &agent.name))
        .pin(Some(18.0), None, Some(18.0), Some(74.0))
        .pt(11.0)
        .pr(12.0)
        .pb(9.0)
        .pl(14.0)
        .gap(7.0)
        .radius(16.0)
        .fill(t.composer)
        .border(1.0, t.composer_border)
        .border_layout()
        .on_escape(move |s: &mut AppState, tx| actions::cancel_request(s, escaping.clone(), tx))
        .children(content);
    shades.into_iter().fold(float, |float, (y, blur, color)| {
        float.box_shadow(Shadow {
            x: 0.0,
            y,
            blur,
            spread: 0.0,
            color,
            inset: false,
        })
    })
}

fn note(t: &Tokens, s: &AppState, agent: &Agent) -> El {
    let (editing, sending, name) = (agent.id.clone(), agent.id.clone(), agent.name.clone());
    let empty = rune::TextEdit::default();
    let hint = if drawer::has_review(agent) {
        texts::what_to_change
    } else {
        texts::write_to
    };
    let draft = s
        .panel
        .drafts
        .get(&agent.id)
        .map_or(&empty, |draft| &draft.note);
    let field = text_input(draft, sans(12.5, 400.0, 19.375, 0.001))
        .key(NOTE_KEY)
        .label(texts::note_for(t.lang, &agent.name))
        .placeholder(hint(t.lang, &agent.name), t.muted)
        .color(t.text)
        .caret_color(t.blue)
        .selection_color(t.blue.alpha(0.28))
        .w_full()
        .no_focus_ring()
        .on_edit(move |s: &mut AppState| {
            &mut s.panel.drafts.entry(editing.clone()).or_default().note
        })
        .on_submit(move |s: &mut AppState, tx: &mut Tx| {
            actions::send_request(s, sending.clone(), &name, tx);
        });
    el().min_h(40.0).child(auto_grow(field, 2, 6).w_full())
}

fn bar(t: &Tokens, agent: &Agent, held: Option<(Text, Color)>) -> El {
    let (cancelling, sending, name) = (agent.id.clone(), agent.id.clone(), agent.name.clone());
    let recording = agent.id.clone();
    let send = texts::send_to(t.lang, &agent.name);
    let off = held.is_some();
    let (hint, ink) = held.map_or((send.as_str(), t.muted), |(why, ink)| {
        (why.get(t.lang), ink)
    });
    let cancelled = if drawer::has_review(agent) {
        texts::CANCEL_REQUEST
    } else {
        texts::CANCEL_REPLY
    };
    let cancel = row()
        .key("request-cancel")
        .role("button")
        .label(cancelled.get(t.lang))
        .h(24.0)
        .pl(7.0)
        .pr(8.0)
        .gap(4.0)
        .center_y()
        .radius(7.0)
        .border(1.0, t.line)
        .border_layout()
        .hover(t.hover)
        .hover_group()
        .cursor(rune::Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 2.0, t.blue)
        .child(
            text("×")
                .font(sans(13.0, 500.0, 13.0, 0.0))
                .color(t.muted)
                .a11y_hidden(),
        )
        .child(
            text(texts::CANCEL.get(t.lang))
                .font(sans(11.0, 500.0, 16.0, 0.0))
                .color(t.text_2)
                .group_color(t.text)
                .a11y_hidden(),
        )
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            actions::cancel_request(s, cancelling.clone(), tx);
        });
    row()
        .h(30.0)
        .gap(7.0)
        .center_y()
        .child(cancel)
        .child(spacer())
        .child(text(hint).font(sans(10.5, 400.0, 15.2, 0.0)).color(ink))
        .child(
            row()
                .gap(5.0)
                .center_y()
                .child(
                    ui::icon_button(
                        t,
                        MIC_KEY,
                        words::SEND_AUDIO.get(t.lang),
                        &icons::MIC,
                        16.0,
                        28.0,
                    )
                    .radius(14.0)
                    .disabled(off)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        voice::start(s, recording.clone(), tx);
                    }),
                )
                .child(
                    row()
                        .key(SEND_KEY)
                        .role("button")
                        .label(send.clone())
                        .help(send)
                        .size(30.0, 30.0)
                        .center()
                        .radius(15.0)
                        .fill(t.blue_btn)
                        .hover_brightness(1.08)
                        .press_scale(0.95)
                        .cursor(rune::Cursor::Pointer)
                        .focusable(true)
                        .focus_ring(2.0, 2.0, t.blue)
                        .opacity(if off { 0.5 } else { 1.0 })
                        .disabled(off)
                        .child(
                            icon(&icons::SEND, 16.0)
                                .color(t.blue_btn_text)
                                .a11y_hidden(),
                        )
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            actions::send_request(s, sending.clone(), &name, tx);
                        }),
                ),
        )
}
