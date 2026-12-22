use std::collections::{HashMap, HashSet};

use mh_protocol::journeys::{JourneyStatus, Platform};
use serde::Deserialize;

use crate::error::{Error, Result};

#[derive(Debug, Deserialize)]
pub struct Manifest {
    pub title: String,
    pub platform: Platform,
    pub status: Option<JourneyStatus>,
    nodes: Vec<Node>,
    #[serde(default)]
    branches: Vec<Branch>,
    screens: HashMap<String, Captures>,
}

#[derive(Debug, Deserialize)]
struct Branch {
    nodes: Vec<Node>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    id: String,
    title: String,
    #[serde(default)]
    subtitle: String,
    screen: Option<String>,
    next_label: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct Captures {
    dark: Option<String>,
    light: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct Shot {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub next_label: Option<String>,
    pub dark: Option<String>,
    pub light: Option<String>,
}

impl Manifest {
    pub fn parse(json: &[u8]) -> Result<Self> {
        Ok(serde_json::from_slice(json)?)
    }

    pub fn names(&self, capture: &str) -> bool {
        let mut named = self.screens.values().flat_map(|c| [&c.dark, &c.light]);
        named.any(|name| name.as_deref() == Some(capture))
    }

    pub fn shots(&mut self) -> Result<Vec<Shot>> {
        let branches = self.branches.drain(..).flat_map(|branch| branch.nodes);
        let nodes = std::mem::take(&mut self.nodes).into_iter().chain(branches);
        let mut seen = HashSet::new();
        let mut shots = Vec::new();
        for node in nodes {
            let Some(screen) = node.screen else { continue };
            if !seen.insert(node.id.clone()) {
                return Err(Error::RepeatedScreen(node.id));
            }
            let (dark, light) = match self.screens.get(&screen) {
                Some(Captures { dark, light }) if dark.is_some() || light.is_some() => {
                    (dark.clone(), light.clone())
                }
                _ => return Err(Error::BareScreen(node.id)),
            };
            shots.push(Shot {
                id: node.id,
                title: node.title,
                subtitle: node.subtitle,
                next_label: node.next_label,
                dark,
                light,
            });
        }
        if shots.is_empty() {
            return Err(Error::NoScreens);
        }
        Ok(shots)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn manifest() -> Value {
        json!({
            "title": "Kinal",
            "subtitle": "ignored",
            "platform": "desktop-web",
            "nodes": [
                { "id": "chat", "title": "Chat", "screen": "chat", "nextLabel": "Abrir" },
                { "id": "choice", "title": "¿Filtra?", "kind": "decision" },
            ],
            "branches": [
                { "id": "b", "from": "chat", "nodes": [{ "id": "voz", "title": "Voz", "screen": "voz" }] },
            ],
            "screens": {
                "chat": { "title": "Chat", "dark": "/a/chat-dark.png", "light": "/a/chat-light.png" },
                "voz": { "title": "Voz", "dark": "/a/voz.png" },
                "old": { "title": "Unused", "dark": "/a/old.png" },
            },
        })
    }

    fn shots(change: impl FnOnce(&mut Value)) -> Result<Vec<Shot>> {
        let mut json = manifest();
        change(&mut json);
        Manifest::parse(json.to_string().as_bytes())?.shots()
    }

    #[test]
    fn branch_screens_follow_the_main_path() {
        let shots = shots(|_| ()).unwrap();
        let ids: Vec<_> = shots.iter().map(|shot| shot.id.as_str()).collect();
        assert_eq!(ids, ["chat", "voz"]);
        assert_eq!(shots[0].next_label.as_deref(), Some("Abrir"));
        assert_eq!(shots[1].light, None);
        assert_eq!(shots[0].light.as_deref(), Some("/a/chat-light.png"));
    }

    #[test]
    fn a_manifest_that_cannot_be_drawn_is_refused() {
        let empty = shots(|json| {
            json["nodes"] = json!([]);
            json["branches"] = json!([]);
        });
        assert!(matches!(empty, Err(Error::NoScreens)));
        let twice = shots(|json| json["branches"][0]["nodes"][0]["id"] = json!("chat"));
        assert!(matches!(twice, Err(Error::RepeatedScreen(id)) if id == "chat"));
        let bare = shots(|json| json["screens"]["voz"] = json!({}));
        assert!(matches!(bare, Err(Error::BareScreen(id)) if id == "voz"));
        let absent = shots(|json| json["nodes"][0]["screen"] = json!("nope"));
        assert!(matches!(absent, Err(Error::BareScreen(id)) if id == "chat"));
        let untitled = shots(|json| json["title"] = Value::Null);
        assert!(matches!(untitled, Err(Error::BadManifest(_))));
    }

    #[test]
    fn a_capture_is_named_even_if_no_node_uses_its_screen() {
        let manifest = Manifest::parse(manifest().to_string().as_bytes()).unwrap();
        assert!(manifest.names("/a/old.png") && manifest.names("/a/voz.png"));
        assert!(!manifest.names("/a/other.png"));
    }
}
