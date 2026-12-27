use serde_json::Value;

fn normalized(server: &str) -> String {
    let plain = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-');
    server
        .chars()
        .map(|ch| if plain(ch) { ch } else { '_' })
        .collect()
}

pub(crate) fn tool_name(call: &Value) -> Option<String> {
    let raw = &call["rawInput"];
    if let (Some(server), Some(tool)) = (raw["ServerName"].as_str(), raw["ToolName"].as_str()) {
        return Some(format!("mcp__{}__{tool}", normalized(server)));
    }
    let title = call["title"].as_str().filter(|_| call["kind"] != "execute");
    call["_meta"]["claudeCode"]["toolName"]
        .as_str()
        .or_else(|| call["name"].as_str())
        .or(title)
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn extracts_tool_names_from_mcp_and_provider_calls() {
        assert_eq!(
            tool_name(&json!({
                "rawInput": { "ServerName": "meta-business", "ToolName": "meta_send_instagram_message" }
            })),
            Some("mcp__meta-business__meta_send_instagram_message".to_owned())
        );
        assert_eq!(
            tool_name(&json!({
                "_meta": { "claudeCode": { "toolName": "mcp__connectors__slack__slack_send_message" } }
            })),
            Some("mcp__connectors__slack__slack_send_message".to_owned())
        );
        assert_eq!(
            tool_name(&json!({ "name": "github_merge_pull_request" })),
            Some("github_merge_pull_request".to_owned())
        );
        assert_eq!(
            tool_name(&json!({ "title": "Read", "kind": "read" })),
            Some("Read".to_owned())
        );
        assert_eq!(
            tool_name(&json!({ "title": "echo hi", "kind": "execute" })),
            None
        );
    }
}
