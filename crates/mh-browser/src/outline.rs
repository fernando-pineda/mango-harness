use std::collections::HashMap;
use std::fmt::Write;

use serde::Deserialize;
use serde_json::Value;

const LIMIT: usize = 60_000;
const SHOWN: [&str; 8] = [
    "level", "checked", "pressed", "expanded", "selected", "disabled", "required", "invalid",
];

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    node_id: String,
    #[serde(default)]
    ignored: bool,
    #[serde(default)]
    role: Field,
    #[serde(default)]
    name: Field,
    #[serde(default)]
    value: Field,
    #[serde(default)]
    properties: Vec<Property>,
    #[serde(default)]
    child_ids: Vec<String>,
    #[serde(rename = "backendDOMNodeId")]
    backend: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
struct Field {
    #[serde(default)]
    value: Value,
}

#[derive(Debug, Deserialize)]
struct Property {
    name: String,
    value: Field,
}

impl Field {
    fn text(&self) -> String {
        match &self.value {
            Value::String(text) => text.split_whitespace().collect::<Vec<_>>().join(" "),
            Value::Null => String::new(),
            other => other.to_string(),
        }
    }
}

pub type Frames = HashMap<i64, Vec<Node>>;

struct Tree<'a> {
    nodes: HashMap<&'a str, &'a Node>,
}

impl<'a> Tree<'a> {
    fn new(nodes: &'a [Node]) -> Self {
        Self {
            nodes: nodes.iter().map(|n| (n.node_id.as_str(), n)).collect(),
        }
    }
}

pub fn render(main: &[Node], frames: &Frames) -> String {
    let mut out = String::new();
    if let Some(root) = main.first() {
        write_node(&mut out, &Tree::new(main), frames, root, 0, "");
    }
    if out.len() > LIMIT {
        let end = out[..out.floor_char_boundary(LIMIT)]
            .rfind('\n')
            .unwrap_or_default();
        out.truncate(end);
        out.push_str("\n(the rest of the page was cut)\n");
    }
    out
}

fn write_node(
    out: &mut String,
    tree: &Tree,
    frames: &Frames,
    node: &Node,
    depth: usize,
    above: &str,
) {
    let role = node.role.text();
    let name = node.name.text();
    let plain = matches!(
        role.as_str(),
        "none" | "generic" | "InlineTextBox" | "LineBreak"
    );
    let repeated = role == "StaticText" && (name.is_empty() || above.contains(&name));
    let hidden = node.ignored || repeated || role == "InlineTextBox" || (plain && name.is_empty());
    let (depth, above) = if hidden {
        (depth, above.to_owned())
    } else {
        write_line(out, node, &role, &name, depth);
        (depth + 1, name)
    };
    for child in &node.child_ids {
        if let Some(child) = tree.nodes.get(child.as_str()) {
            write_node(out, tree, frames, child, depth, &above);
        }
    }
    if let Some(inner) = node.backend.and_then(|id| frames.get(&id))
        && let Some(root) = inner.first()
    {
        write_node(out, &Tree::new(inner), frames, root, depth, "");
    }
}

fn write_line(out: &mut String, node: &Node, role: &str, name: &str, depth: usize) {
    let _ = write!(out, "{:1$}- ", "", depth * 2);
    if role == "StaticText" {
        let _ = writeln!(out, "text {name:?}");
        return;
    }
    out.push_str(role);
    if !name.is_empty() {
        let _ = write!(out, " {name:?}");
    }
    let value = node.value.text();
    if !value.is_empty() && value != name {
        let _ = write!(out, " value={value:?}");
    }
    for property in &node.properties {
        let state = property.value.text();
        if SHOWN.contains(&property.name.as_str()) && state != "false" {
            let _ = write!(out, " {}={state}", property.name);
        }
    }
    if let Some(backend) = node.backend {
        let _ = write!(out, " [{backend}]");
    }
    out.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(id: &str, role: &str, name: &str, backend: i64, children: &[&str]) -> Value {
        json!({
            "nodeId": id, "ignored": false, "role": { "type": "role", "value": role },
            "name": { "type": "computedString", "value": name },
            "childIds": children, "backendDOMNodeId": backend,
        })
    }

    fn parse(nodes: Value) -> Vec<Node> {
        serde_json::from_value(nodes).unwrap()
    }

    #[test]
    fn wrappers_and_repeated_text_disappear() {
        let mut field = node("5", "textbox", "Email", 15, &[]);
        field["value"] = json!({ "type": "string", "value": "a@b.mx" });
        field["properties"] = json!([
            { "name": "required", "value": { "type": "boolean", "value": true } },
            { "name": "disabled", "value": { "type": "boolean", "value": false } },
            { "name": "focusable", "value": { "type": "boolean", "value": true } },
        ]);
        let nodes = parse(json!([
            node("1", "RootWebArea", "Login", 11, &["2"]),
            node("2", "generic", "", 12, &["3", "5", "6"]),
            node("3", "button", "Sign in", 13, &["4"]),
            node("4", "StaticText", "Sign in", 14, &[]),
            field,
            node("6", "StaticText", "Forgot it?", 16, &[]),
        ]));
        assert_eq!(
            render(&nodes, &Frames::new()),
            concat!(
                "- RootWebArea \"Login\" [11]\n",
                "  - button \"Sign in\" [13]\n",
                "  - textbox \"Email\" value=\"a@b.mx\" required=true [15]\n",
                "  - text \"Forgot it?\"\n",
            )
        );
    }

    #[test]
    fn a_frame_is_drawn_inside_its_owner() {
        let main = parse(json!([
            node("1", "RootWebArea", "Shop", 11, &["2"]),
            node("2", "Iframe", "", 12, &[]),
        ]));
        let inner = parse(json!([node("1", "RootWebArea", "Pay", 21, &[])]));
        assert_eq!(
            render(&main, &Frames::from([(12, inner)])),
            "- RootWebArea \"Shop\" [11]\n  - Iframe [12]\n    - RootWebArea \"Pay\" [21]\n"
        );
    }

    #[test]
    fn long_pages_say_they_were_cut() {
        let ids: Vec<String> = (2..4000).map(|i| i.to_string()).collect();
        let children: Vec<&str> = ids.iter().map(String::as_str).collect();
        let mut nodes = vec![node("1", "RootWebArea", "Long", 1, &children)];
        nodes.extend(
            ids.iter()
                .map(|id| node(id, "link", "An ordinary link", 9, &[])),
        );
        let out = render(&parse(Value::Array(nodes)), &Frames::new());
        assert!(out.len() < LIMIT + 100);
        assert!(out.ends_with("(the rest of the page was cut)\n"));
    }
}
