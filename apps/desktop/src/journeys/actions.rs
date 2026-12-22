use mh_protocol::Command;
use mh_protocol::journeys::Command as JourneyCommand;
use rune::Tx;

use super::{list, shown, viewer};
use crate::app::{AppState, JourneysView};

const ZOOM: std::ops::RangeInclusive<i32> = 50..=150;
const ZOOM_STEP: i32 = 10;

fn send(s: &mut AppState, command: JourneyCommand) {
    s.client.send(Command::Journeys(command));
}

pub fn open(s: &mut AppState, journey: String, tx: &mut Tx) {
    s.journeys.reset_viewer();
    s.nav.journeys = Some(JourneysView::Viewer(journey));
    tx.focus(viewer::BACK_KEY, tx.by_keys());
}

pub fn back(s: &mut AppState, tx: &mut Tx) {
    if let Some(JourneysView::Viewer(journey)) = s.nav.journeys.replace(JourneysView::List) {
        tx.focus(list::card_key(&journey), tx.by_keys());
    }
}

pub fn escape(s: &mut AppState, tx: &mut Tx) {
    if shown(s).is_none() {
        s.nav.journeys = None;
    } else if s.journeys.replying.is_some() {
        cancel_reply(s, tx);
    } else {
        back(s, tx);
    }
}

pub fn zoom(s: &mut AppState, steps: i32) {
    s.journeys.zoom = (s.journeys.zoom + steps * ZOOM_STEP).clamp(*ZOOM.start(), *ZOOM.end());
}

pub fn focus_comment(s: &mut AppState, comment: String, tx: &mut Tx) {
    s.journeys.replying = None;
    tx.scroll_into_view(viewer::comment_key(&comment));
    s.journeys.focused = Some(comment);
}

pub fn start_reply(s: &mut AppState, comment: String, tx: &mut Tx) {
    s.journeys.focused = Some(comment.clone());
    s.journeys.replying = Some(comment);
    tx.focus(viewer::REPLY_KEY, false);
}

pub fn cancel_reply(s: &mut AppState, tx: &mut Tx) {
    if let Some(comment) = s.journeys.replying.take() {
        tx.focus(viewer::reply_button_key(&comment), tx.by_keys());
    }
}

pub fn send_reply(s: &mut AppState, journey: String, comment: String, tx: &mut Tx) {
    let body = s
        .journeys
        .drafts
        .get(&comment)
        .map(|draft| draft.text.trim().to_string())
        .unwrap_or_default();
    if body.is_empty() {
        tx.focus(viewer::REPLY_KEY, false);
        return;
    }
    s.journeys.drafts.remove(&comment);
    cancel_reply(s, tx);
    send(
        s,
        JourneyCommand::Reply {
            journey,
            comment,
            body,
        },
    );
}

pub fn settle(s: &mut AppState, journey: String, comment: String, resolved: bool) {
    if resolved && s.journeys.replying.as_ref() == Some(&comment) {
        s.journeys.replying = None;
    }
    s.journeys.focused = Some(comment.clone());
    send(
        s,
        if resolved {
            JourneyCommand::Resolve { journey, comment }
        } else {
            JourneyCommand::Reopen { journey, comment }
        },
    );
}
