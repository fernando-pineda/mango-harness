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
    #[serde(default)]
    id: String,
    #[serde(default)]
    from: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    action: String,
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

#[derive(Debug, PartialEq)]
pub struct ParsedBranch {
    pub id: String,
    pub from: String,
    pub title: String,
    pub action: String,
    pub screens: Vec<String>,
}

impl Manifest {
    pub fn parse(json: &[u8]) -> Result<Self> {
        Ok(serde_json::from_slice(json)?)
    }

    pub fn names(&self, capture: &str) -> bool {
        let mut named = self.screens.values().flat_map(|c| [&c.dark, &c.light]);
        named.any(|name| name.as_deref() == Some(capture))
    }

    #[cfg(test)]
    pub fn shots(&mut self) -> Result<Vec<Shot>> {
        self.parse_graph().map(|(shots, _)| shots)
    }

    pub fn parse_graph(&mut self) -> Result<(Vec<Shot>, Vec<ParsedBranch>)> {
        let mut seen = HashSet::new();
        let mut shots = Vec::new();
        let mut add_node = |node: Node| -> Result<Option<String>> {
            let Some(screen) = node.screen else {
                return Ok(None);
            };
            if !seen.insert(node.id.clone()) {
                return Err(Error::RepeatedScreen(node.id));
            }
            let (dark, light) = match self.screens.get(&screen) {
                Some(Captures { dark, light }) if dark.is_some() || light.is_some() => {
                    (dark.clone(), light.clone())
                }
                _ => return Err(Error::BareScreen(node.id)),
            };
            let id = node.id.clone();
            shots.push(Shot {
                id: node.id,
                title: node.title,
                subtitle: node.subtitle,
                next_label: node.next_label,
                dark,
                light,
            });
            Ok(Some(id))
        };

        for node in std::mem::take(&mut self.nodes) {
            add_node(node)?;
        }

        let mut branches = Vec::new();
        for (idx, branch) in self.branches.drain(..).enumerate() {
            let mut branch_screens = Vec::new();
            for node in branch.nodes {
                if let Some(id) = add_node(node)? {
                    branch_screens.push(id);
                }
            }
            if !branch.from.is_empty() && !branch_screens.is_empty() {
                let id = if branch.id.is_empty() {
                    format!("branch-{}", idx + 1)
                } else {
                    branch.id
                };
                let title = if branch.title.is_empty() {
                    id.clone()
                } else {
                    branch.title
                };
                branches.push(ParsedBranch {
                    id,
                    from: branch.from,
                    title,
                    action: branch.action,
                    screens: branch_screens,
                });
            }
        }

        if shots.is_empty() {
            return Err(Error::NoScreens);
        }
        Ok((shots, branches))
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
