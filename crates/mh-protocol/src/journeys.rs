use serde::{Deserialize, Serialize};

use crate::{AgentId, UnixMs};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JourneyStatus {
    Published,
    Review,
    Approved,
    Changes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Platform {
    DesktopWeb,
    Mobile,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Screen {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub dark: Option<String>,
    pub light: Option<String>,
    pub next_label: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub author: String,
    pub body: String,
    pub at: UnixMs,
    #[serde(default)]
    pub by_agent: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    pub id: String,
    pub screen: String,
    pub pin_x: f32,
    pub pin_y: f32,
    pub author: String,
    pub body: String,
    pub at: UnixMs,
    pub resolved: bool,
    pub replies: Vec<Reply>,
    #[serde(default)]
    pub by_agent: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Journey {
    pub id: String,
    pub title: String,
    pub platform: Platform,
    pub status: JourneyStatus,
    pub updated_at: UnixMs,
    pub screens: Vec<Screen>,
    pub comments: Vec<Comment>,
    #[serde(default)]
    pub published_by: Option<AgentId>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub journeys: Vec<Journey>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Command {
    AddComment {
        journey: String,
        screen: String,
        pin_x: f32,
        pin_y: f32,
        body: String,
    },
    Reply {
        journey: String,
        comment: String,
        body: String,
    },
    Resolve {
        journey: String,
        comment: String,
    },
    Reopen {
        journey: String,
        comment: String,
    },
    Remove {
        journey: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    JourneyUpserted(Journey),
    JourneyRemoved { id: String },
}

impl State {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::JourneyUpserted(j) => match self.journeys.iter_mut().find(|x| x.id == j.id) {
                Some(x) => *x = j.clone(),
                None => self.journeys.push(j.clone()),
            },
            Event::JourneyRemoved { id } => self.journeys.retain(|j| &j.id != id),
        }
    }
}
