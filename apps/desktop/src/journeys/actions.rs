use mh_protocol::Command;
use mh_protocol::journeys::Command as JourneyCommand;
use rune::Tx;

use super::{DraftComment, ToolMode, layout, list, preview, recipient_name, shown, texts, viewer};
use crate::app::{AppState, JourneysView};

fn send(s: &mut AppState, command: JourneyCommand) {
    s.client.send(Command::Journeys(command));
}

pub fn open(s: &mut AppState, journey: String, tx: &mut Tx) {
    s.journeys.reset_viewer();
    s.nav.journeys = Some(JourneysView::Viewer(journey));
    tx.focus(viewer::BACK_KEY, tx.by_keys());
}

pub fn back(s: &mut AppState, tx: &mut Tx) {
    s.journeys.preview = None;
    s.journeys.draft = None;
    s.journeys.selected.clear();
    if let Some(JourneysView::Viewer(journey)) = s.nav.journeys.replace(JourneysView::List) {
        tx.focus(list::card_key(&journey), tx.by_keys());
    }
}

pub fn escape(s: &mut AppState, tx: &mut Tx) {
    if shown(s).is_none() {
        s.nav.journeys = None;
    } else if s.journeys.preview.is_some() {
        close_preview(s, tx);
    } else if s.journeys.draft.is_some() {
        cancel_draft(s);
    } else if s.journeys.replying.is_some() {
        cancel_reply(s, tx);
    } else if !s.journeys.selected.is_empty() {
        s.journeys.selected.clear();
    } else {
        back(s, tx);
    }
}

pub fn set_mode(s: &mut AppState, mode: ToolMode) {
    s.journeys.mode = mode;
    if mode == ToolMode::Comment {
        s.journeys.selected.clear();
        if matches!(s.journeys.draft, Some(DraftComment::Bulk { .. })) {
            s.journeys.draft = None;
        }
    } else if matches!(s.journeys.draft, Some(DraftComment::Pinned { .. })) {
        s.journeys.draft = None;
    }
}

pub fn zoom(s: &mut AppState, steps: i32) {
    let mut cam = s.journeys.camera.get();
    cam.zoom_step(steps, s.journeys.viewport.get());
    s.journeys.camera.set(cam);
}

pub fn reset_zoom(s: &mut AppState) {
    let mut cam = s.journeys.camera.get();
    cam.reset_zoom(s.journeys.viewport.get());
    s.journeys.camera.set(cam);
}

pub fn fit(s: &mut AppState) {
    let Some(journey) = shown(s).cloned() else {
        return;
    };
    let dark = s.journeys.dark.unwrap_or(s.dark());
    let board = layout::build(s, &journey, dark);
    let mut cam = s.journeys.camera.get();
    cam.fit((board.width, board.height), s.journeys.viewport.get());
    s.journeys.camera.set(cam);
}

pub fn go_to_start(s: &mut AppState) {
    let Some(journey) = shown(s).cloned() else {
        return;
    };
    let dark = s.journeys.dark.unwrap_or(s.dark());
    let board = layout::build(s, &journey, dark);
    if let Some(rect) = board.start_rect {
        let mut cam = s.journeys.camera.get();
        cam.focus_rect(rect, s.journeys.viewport.get(), 1.15);
        s.journeys.camera.set(cam);
    }
}

pub fn focus_screen(s: &mut AppState, screen_id: &str) {
    let Some(journey) = shown(s).cloned() else {
        return;
    };
    for branch in &journey.branches {
        if branch.screens.iter().any(|id| id == screen_id) {
            s.journeys.expanded_branches.insert(branch.id.clone());
        }
    }
    let dark = s.journeys.dark.unwrap_or(s.dark());
    let board = layout::build(s, &journey, dark);
    if let Some(node) = board.nodes.iter().find(|n| n.id == screen_id) {
        let mut cam = s.journeys.camera.get();
        cam.focus_rect(node.rect(), s.journeys.viewport.get(), 1.2);
        s.journeys.camera.set(cam);
    }
}

pub fn toggle_branch(s: &mut AppState, branch_id: String) {
    if !s.journeys.expanded_branches.remove(&branch_id) {
        s.journeys.expanded_branches.insert(branch_id);
    }
}

pub fn toggle_select_screen(s: &mut AppState, screen_id: String, additive: bool) {
    if additive {
        if let Some(pos) = s.journeys.selected.iter().position(|id| id == &screen_id) {
            s.journeys.selected.remove(pos);
        } else {
            s.journeys.selected.push(screen_id);
        }
    } else if s.journeys.selected.iter().any(|id| id == &screen_id) {
        s.journeys.selected.retain(|id| id != &screen_id);
    } else {
        s.journeys.selected.push(screen_id);
    }
}

pub fn start_pin(s: &mut AppState, screen: String, pin_x: f32, pin_y: f32, tx: &mut Tx) {
    s.journeys.replying = None;
    s.journeys.draft = Some(DraftComment::Pinned {
        screen,
        pin_x: pin_x.clamp(0.0, 1.0),
        pin_y: pin_y.clamp(0.0, 1.0),
    });
    s.journeys.draft_body.clear();
    tx.focus_when_shown(viewer::DRAFT_KEY, false);
}

pub fn start_bulk(s: &mut AppState, tx: &mut Tx) {
    if s.journeys.selected.is_empty() {
        return;
    }
    s.journeys.replying = None;
    s.journeys.draft = Some(DraftComment::Bulk {
        screens: s.journeys.selected.clone(),
    });
    s.journeys.draft_body.clear();
    tx.focus_when_shown(viewer::DRAFT_KEY, false);
}

pub fn cancel_draft(s: &mut AppState) {
    s.journeys.draft = None;
    s.journeys.draft_body.clear();
}

pub fn save_draft(s: &mut AppState, journey_id: String, tx: &mut Tx) {
    let body = s.journeys.draft_body.text.trim().to_string();
    if body.is_empty() {
        tx.focus(viewer::DRAFT_KEY, false);
        return;
    }
    let Some(draft) = s.journeys.draft.take() else {
        return;
    };
    s.journeys.draft_body.clear();
    let command = match draft {
        DraftComment::Pinned {
            screen,
            pin_x,
            pin_y,
        } => JourneyCommand::AddComment {
            journey: journey_id,
            screen,
            screens: Vec::new(),
            pin_x,
            pin_y,
            bulk: false,
            body,
        },
        DraftComment::Bulk { screens } => {
            let primary = screens.first().cloned().unwrap_or_default();
            s.journeys.selected.clear();
            JourneyCommand::AddComment {
                journey: journey_id,
                screen: primary,
                screens,
                pin_x: 0.5,
                pin_y: 0.5,
                bulk: true,
                body,
            }
        }
    };
    send(s, command);
    s.journeys.comments_open = true;
    s.notify(texts::saved_comment_toast(s.lang()), tx);
}

pub fn send_comments(s: &mut AppState, journey_id: String, tx: &mut Tx) {
    let Some(journey) = shown(s).cloned() else {
        return;
    };
    let pending = journey.pending_owner_updates();
    if pending == 0 {
        return;
    }
    let name = recipient_name(s, &journey);
    send(
        s,
        JourneyCommand::SendComments {
            journey: journey_id,
        },
    );
    s.notify(texts::sent_comments_toast(s.lang(), pending, &name), tx);
}

pub fn delete_comment(s: &mut AppState, journey: String, comment: String) {
    if s.journeys.focused.as_deref() == Some(comment.as_str()) {
        s.journeys.focused = None;
    }
    if s.journeys.replying.as_deref() == Some(comment.as_str()) {
        s.journeys.replying = None;
    }
    send(s, JourneyCommand::DeleteComment { journey, comment });
}

pub fn open_preview(s: &mut AppState, screen_id: String, tx: &mut Tx) {
    s.journeys.draft = None;
    s.journeys.preview = Some(screen_id);
    s.journeys.preview_zoom = 1.0;
    tx.focus_when_shown(preview::CLOSE_KEY, tx.by_keys());
}

pub fn close_preview(s: &mut AppState, tx: &mut Tx) {
    if let Some(screen) = s.journeys.preview.take() {
        s.journeys.preview_zoom = 1.0;
        tx.focus(viewer::enlarge_key(&screen), tx.by_keys());
    }
}

pub fn step_preview(s: &mut AppState, delta: isize) {
    let Some(current) = s.journeys.preview.clone() else {
        return;
    };
    let Some(journey) = shown(s) else {
        return;
    };
    if journey.screens.is_empty() {
        return;
    }
    let idx = journey
        .screens
        .iter()
        .position(|sc| sc.id == current)
        .unwrap_or(0);
    let len = journey.screens.len() as isize;
    let next = (idx as isize + delta).rem_euclid(len) as usize;
    s.journeys.preview = Some(journey.screens[next].id.clone());
    s.journeys.preview_zoom = 1.0;
}

pub fn preview_zoom(s: &mut AppState, steps: i32) {
    let factor = 1.25f32.powi(steps);
    s.journeys.preview_zoom = (s.journeys.preview_zoom * factor).clamp(0.5, 4.0);
}

pub fn focus_comment(s: &mut AppState, comment: String, screen: Option<String>, tx: &mut Tx) {
    s.journeys.replying = None;
    s.journeys.comments_open = true;
    tx.scroll_into_view(viewer::comment_key(&comment));
    s.journeys.focused = Some(comment);
    if let Some(screen) = screen {
        focus_screen(s, &screen);
    }
}

pub fn start_reply(s: &mut AppState, comment: String, tx: &mut Tx) {
    s.journeys.draft = None;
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
    s.notify(texts::saved_comment_toast(s.lang()), tx);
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
