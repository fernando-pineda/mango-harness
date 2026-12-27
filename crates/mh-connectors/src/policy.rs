pub fn named_for_slack(tool: &str) -> bool {
    let words = words(tool);
    let starts = |prefix: &[&str]| {
        words
            .iter()
            .map(String::as_str)
            .take(prefix.len())
            .eq(prefix.iter().copied())
    };
    starts(&["slack"]) || starts(&["chat", "post", "message"])
}

fn words(tool: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut previous_lower = false;
    let mut chars = tool.chars().peekable();
    while let Some(c) = chars.next() {
        let next_lower = chars.peek().is_some_and(|n| n.is_lowercase());
        if !c.is_alphanumeric() || (c.is_uppercase() && (previous_lower || next_lower)) {
            words.push(String::new());
        }
        if c.is_alphanumeric() {
            let word = words.last_mut().expect("starts with one word");
            word.extend(c.to_lowercase());
        }
        previous_lower = c.is_lowercase();
    }
    for word in &mut words {
        word.truncate(word.trim_end_matches(|c: char| c.is_ascii_digit()).len());
    }
    words.retain(|w| !w.is_empty());
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_slack_tool_names() {
        for tool in [
            "slack_read_channel",
            "slack_send_message",
            "slack_send_message_draft",
            "chat_postMessage",
            "chat.postMessage",
        ] {
            assert!(named_for_slack(tool), "{tool}");
        }
        for tool in [
            "meta_send_instagram_message",
            "github_merge_pull_request",
            "threads_publish_text",
            "whoami",
        ] {
            assert!(!named_for_slack(tool), "{tool}");
        }
    }
}
