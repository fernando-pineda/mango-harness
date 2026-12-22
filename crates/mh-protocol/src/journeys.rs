use serde::{Deserialize, Serialize};

use crate::{AgentId, UnixMs};

fn default_delivered() -> bool {
    true
}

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
    #[serde(default)]
    pub dark_size: Option<[u32; 2]>,
    #[serde(default)]
    pub light_size: Option<[u32; 2]>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branch {
    pub id: String,
    pub from: String,
    pub title: String,
    #[serde(default)]
    pub action: String,
    pub screens: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub author: String,
    pub body: String,
    pub at: UnixMs,
    #[serde(default)]
    pub by_agent: bool,
    #[serde(default = "default_delivered")]
    pub delivered: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    pub id: String,
    pub screen: String,
    #[serde(default)]
    pub screens: Vec<String>,
    pub pin_x: f32,
    pub pin_y: f32,
    #[serde(default)]
    pub bulk: bool,
    pub author: String,
    pub body: String,
    pub at: UnixMs,
    pub resolved: bool,
    pub replies: Vec<Reply>,
    #[serde(default)]
    pub by_agent: bool,
    #[serde(default = "default_delivered")]
    pub delivered: bool,
}

impl Comment {
    pub fn target_screens(&self) -> Vec<&str> {
        if self.screens.is_empty() {
            vec![self.screen.as_str()]
        } else {
            self.screens.iter().map(String::as_str).collect()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Journey {
    pub id: String,
    pub title: String,
    pub platform: Platform,
    pub status: JourneyStatus,
    pub updated_at: UnixMs,
    pub screens: Vec<Screen>,
    #[serde(default)]
    pub branches: Vec<Branch>,
    pub comments: Vec<Comment>,
    #[serde(default)]
    pub published_by: Option<AgentId>,
}

impl Journey {
    pub fn pending_owner_updates(&self) -> usize {
        let mut count = 0;
        for comment in &self.comments {
            if comment.resolved {
                continue;
            }
            if !comment.by_agent && !comment.delivered {
                count += 1;
            }
            for reply in &comment.replies {
                if !reply.by_agent && !reply.delivered {
                    count += 1;
                }
            }
        }
        count
    }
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
        #[serde(default)]
        screens: Vec<String>,
        pin_x: f32,
        pin_y: f32,
        #[serde(default)]
        bulk: bool,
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
    DeleteComment {
        journey: String,
        comment: String,
    },
    SendComments {
        journey: String,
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
