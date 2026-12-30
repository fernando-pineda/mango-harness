mod actions;
mod camera;
mod layout;
mod list;
mod preview;
mod texts;
mod viewer;

#[cfg(test)]
mod tests;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use mh_protocol::Command;
use mh_protocol::journeys::{Command as JourneyCommand, Journey, JourneyStatus, Screen};
use rune::{Cx, El, TextEdit, TxHandler, col, el};

use self::camera::Camera;
use crate::app::{self, AppState, JourneysView};
use crate::ui::DotTone;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolMode {
    #[default]
    Comment,
    Select,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DraftComment {
    Pinned {
        screen: String,
        pin_x: f32,
        pin_y: f32,
    },
    Bulk {
        screens: Vec<String>,
    },
}

pub struct JourneysState {
    query: TextEdit,
    dark: Option<bool>,
    pub(crate) camera: Cell<Camera>,
    camera_journey: RefCell<Option<String>>,
    viewport: Cell<(f32, f32)>,
    mode: ToolMode,
    selected: Vec<String>,
    expanded_branches: HashSet<String>,
    comments_open: bool,
    focused: Option<String>,
    replying: Option<String>,
    draft: Option<DraftComment>,
    draft_body: TextEdit,
    drafts: HashMap<String, TextEdit>,
    preview: Option<String>,
    preview_zoom: f32,
    drag_origin: Option<(f32, f32)>,
    marquee: Option<[f32; 4]>,
    space_pan: bool,
    known_ratios: RefCell<HashMap<String, f32>>,
}

impl Default for JourneysState {
    fn default() -> Self {
        Self {
            query: TextEdit::default(),
            dark: None,
            camera: Cell::new(Camera::default()),
            camera_journey: RefCell::new(None),
            viewport: Cell::new((1024.0, 760.0)),
            mode: ToolMode::Comment,
            selected: Vec::new(),
            expanded_branches: HashSet::new(),
            comments_open: true,
            focused: None,
            replying: None,
            draft: None,
            draft_body: TextEdit::default(),
            drafts: HashMap::new(),
            preview: None,
            preview_zoom: 1.0,
            drag_origin: None,
            marquee: None,
            space_pan: false,
            known_ratios: RefCell::new(HashMap::new()),
        }
    }
}

impl JourneysState {
    #[cfg(test)]
    pub fn open_preview_for_test(&mut self, screen: impl Into<String>) {
        self.preview = Some(screen.into());
        self.preview_zoom = 1.0;
    }

    #[cfg(test)]
    pub fn preview_zoom_for_test(&self) -> f32 {
        self.preview_zoom
    }
}

pub fn handle_zoom_shortcut(s: &mut AppState, action: crate::zoom::ZoomAction) -> bool {
    if s.journeys.preview.is_none() {
        return false;
    }
    match action {
        crate::zoom::ZoomAction::In => actions::preview_zoom(s, 1),
        crate::zoom::ZoomAction::Out => actions::preview_zoom(s, -1),
        crate::zoom::ZoomAction::Reset => s.journeys.preview_zoom = 1.0,
    }
    true
}

impl JourneysState {
    fn reset_viewer(&mut self) {
        self.dark = None;
        self.camera.set(Camera::default());
        *self.camera_journey.borrow_mut() = None;
        self.mode = ToolMode::Comment;
        self.selected.clear();
        self.expanded_branches.clear();
        self.comments_open = true;
        self.focused = None;
        self.replying = None;
        self.draft = None;
        self.draft_body.clear();
        self.preview = None;
        self.preview_zoom = 1.0;
        self.drag_origin = None;
        self.marquee = None;
        self.space_pan = false;
    }

    pub fn zoom(&self) -> i32 {
        self.camera.get().zoom_pct()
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
    let top_h = app::top_inset(s, cx);
    col()
        .key("journeys")
        .role("main")
        .label(texts::JOURNEYS.get(s.lang()))
        .pin(Some(0.0), Some(top_h), Some(0.0), Some(0.0))
        .fill(if s.nav.bots_v2 {
            s.tokens().board.background_full
        } else {
            s.tokens().canvas
        })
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

fn status_tone(status: JourneyStatus) -> DotTone {
    match status {
        JourneyStatus::Published => DotTone::Gray,
        JourneyStatus::Review => DotTone::Blue,
        JourneyStatus::Approved => DotTone::Green,
        JourneyStatus::Changes => DotTone::Yellow,
    }
}

fn open_comments(journey: &Journey) -> usize {
    journey.comments.iter().filter(|c| !c.resolved).count()
}

pub fn restore(s: &mut AppState, rejected: &Command) {
    match rejected {
        Command::Journeys(JourneyCommand::Reply { comment, body, .. }) => {
            s.journeys
                .drafts
                .entry(comment.clone())
                .or_insert_with(|| TextEdit::new(body.clone()));
        }
        Command::Journeys(JourneyCommand::AddComment {
            screen,
            screens,
            pin_x,
            pin_y,
            bulk,
            body,
            ..
        }) if s.journeys.draft.is_none() => {
            s.journeys.draft = Some(if *bulk {
                DraftComment::Bulk {
                    screens: if screens.is_empty() {
                        vec![screen.clone()]
                    } else {
                        screens.clone()
                    },
                }
            } else {
                DraftComment::Pinned {
                    screen: screen.clone(),
                    pin_x: *pin_x,
                    pin_y: *pin_y,
                }
            });
            s.journeys.draft_body = TextEdit::new(body.clone());
        }
        _ => {}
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

pub fn recipient_name(s: &AppState, journey: &Journey) -> String {
    match journey.published_by.as_deref() {
        Some(id) if id != "chief" => s
            .client
            .state()
            .agents
            .agents
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.name.clone())
            .unwrap_or_else(|| id.to_string()),
        _ => {
            let name = s.client.state().settings.chief.name.trim();
            if name.is_empty() {
                texts::CHIEF.get(s.lang()).to_string()
            } else {
                name.to_string()
            }
        }
    }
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
