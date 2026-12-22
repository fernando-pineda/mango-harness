mod actions;
mod list;
mod viewer;

#[cfg(test)]
mod tests;

use std::collections::HashMap;

use mh_protocol::Command;
use mh_protocol::journeys::{Command as JourneyCommand, Journey, JourneyStatus, Platform, Screen};
use rune::{Color, Cx, El, TextEdit, TxHandler, col, el};

use crate::app::{AppState, JourneysView};
use crate::theme::{TOPBAR_H, Tokens};

pub struct JourneysState {
    query: TextEdit,
    dark: Option<bool>,
    zoom: i32,
    focused: Option<String>,
    replying: Option<String>,
    drafts: HashMap<String, TextEdit>,
}

impl Default for JourneysState {
    fn default() -> Self {
        Self {
            query: TextEdit::default(),
            dark: None,
            zoom: 100,
            focused: None,
            replying: None,
            drafts: HashMap::new(),
        }
    }
}

impl JourneysState {
    fn reset_viewer(&mut self) {
        self.dark = None;
        self.zoom = 100;
        self.focused = None;
        self.replying = None;
    }
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    if s.nav.journeys.is_none() {
        return el();
    }
    let content = match shown(s) {
        Some(journey) => viewer::view(s, journey, cx),
        None => list::view(s, cx),
    };
    col()
        .key("journeys")
        .role("main")
        .label("Journeys")
        .pin(Some(0.0), Some(TOPBAR_H), Some(0.0), Some(0.0))
        .fill(s.tokens().canvas)
        .on_press(TxHandler::any(|tx| tx.live_only()))
        .focusable(false)
        .on_escape(actions::escape)
        .focus_return("topbar-journeys")
        .child(content)
}

fn shown(s: &AppState) -> Option<&Journey> {
    let Some(JourneysView::Viewer(id)) = &s.nav.journeys else {
        return None;
    };
    let mut journeys = s.client.state().journeys.journeys.iter();
    journeys.find(|journey| &journey.id == id)
}

fn status(t: &Tokens, status: JourneyStatus) -> (Color, &'static str) {
    match status {
        JourneyStatus::Published => (t.muted, "Publicado"),
        JourneyStatus::Review => (t.blue, "En revisión"),
        JourneyStatus::Approved => (t.green, "Aprobado"),
        JourneyStatus::Changes => (t.amber, "Cambios solicitados"),
    }
}

fn platform(platform: Platform) -> &'static str {
    match platform {
        Platform::DesktopWeb => "Desktop web",
        Platform::Mobile => "Mobile",
    }
}

fn open_comments(journey: &Journey) -> usize {
    journey.comments.iter().filter(|c| !c.resolved).count()
}

pub fn restore(s: &mut AppState, rejected: &Command) {
    if let Command::Journeys(JourneyCommand::Reply { comment, body, .. }) = rejected {
        s.journeys
            .drafts
            .entry(comment.clone())
            .or_insert_with(|| TextEdit::new(body.clone()));
    }
}

fn shot(screen: &Screen, dark: bool) -> Option<&str> {
    let (first, second) = if dark {
        (&screen.dark, &screen.light)
    } else {
        (&screen.light, &screen.dark)
    };
    first.as_deref().or(second.as_deref())
}

pub mod scenes {
    use crate::app::{AppState, JourneysView};

    pub fn journeys_list(s: &mut AppState) {
        s.nav.journeys = Some(JourneysView::List);
    }

    pub fn journey_viewer(s: &mut AppState) {
        s.nav.journeys = Some(JourneysView::Viewer("kinal-onboarding".into()));
    }
}
