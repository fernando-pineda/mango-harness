pub const BLOCKED_REASON: &str = "blocked at the gateway";

pub const SLACK_SENDS: [&str; 18] = [
    "slack_send_message",
    "slack_schedule_message",
    "slack_post_message",
    "slack_reply_to_thread",
    "slack_edit_message",
    "slack_update_message",
    "slack_send_draft",
    "slack_submit_draft",
    "slack_get_file_upload_url",
    "slack_complete_file_upload",
    "slack_upload_file",
    "slack_share_file",
    "slack_add_reaction",
    "chat_postMessage",
    "chat_postEphemeral",
    "chat_scheduleMessage",
    "chat_update",
    "conversations_add_message",
];

const DRAFT_TOOL: &str = "slack_send_message_draft";
const SENDING: [&str; 9] = [
    "send",
    "resend",
    "schedule",
    "post",
    "broadcast",
    "publish",
    "push",
    "submit",
    "deliver",
];
const AMBIGUOUS: [&str; 3] = ["submit", "deliver", "push"];
const ANSWERING: [&str; 2] = ["reply", "forward"];
const RESPONDING: [&str; 2] = ["answer", "respond"];
const TALKING: [&str; 5] = ["announce", "notify", "ping", "say", "tell"];
const JOINING: [&str; 3] = ["and", "or", "then"];
const FILLER: [&str; 3] = ["all", "now", "to"];
const MESSAGE: [&str; 11] = [
    "message", "messages", "msg", "mail", "mails", "email", "emails", "dm", "dms", "sms", "chat",
];
const MESSAGE_VERBS: [&str; 8] = [
    "message", "msg", "mail", "email", "dm", "sms", "chat", "comment",
];
const DRAFT: [&str; 2] = ["draft", "drafts"];
const COMMENT: [&str; 2] = ["comment", "comments"];
const MESSAGING: [&str; 11] = [
    "thread",
    "threads",
    "channel",
    "channels",
    "conversation",
    "conversations",
    "slack",
    "gmail",
    "discord",
    "telegram",
    "whatsapp",
];
const HANDLING: [&str; 15] = [
    "bookmark",
    "fetch",
    "find",
    "history",
    "lookup",
    "view",
    "delete",
    "remove",
    "pin",
    "unpin",
    "mark",
    "react",
    "reaction",
    "reactions",
    "todo",
];
const PULL_REQUEST: [&str; 6] = ["pull", "pulls", "pr", "prs", "mr", "mrs"];
pub const READING: [&str; 4] = ["read", "search", "list", "get"];
const CHANGING: [&str; 21] = [
    "add", "archive", "close", "complete", "create", "delete", "edit", "insert", "invite", "join",
    "leave", "mark", "move", "open", "pin", "remove", "rename", "set", "unpin", "update", "write",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    On,
    Off,
    Blocked,
}

pub fn rule(tool: &str, slack: bool) -> Rule {
    if tool == DRAFT_TOOL {
        return Rule::On;
    }
    let words = words(tool);
    let reads = reads(&words);
    if !slack && reads && words[0] == "get" {
        return Rule::On;
    }
    let sends_in_slack = has(&words, &TALKING)
        || has(&words, &RESPONDING)
        || joins_message(&words)
        || (!reads && (names(&words, sending) || writes_message(&words)));
    if sends_message(&words)
        || merges_pull_request(&words)
        || (slack && (sends_in_slack || shares_files(&words, reads)))
    {
        Rule::Blocked
    } else if slack && !reads {
        Rule::Off
    } else {
        Rule::On
    }
}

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

fn has(words: &[String], options: &[&str]) -> bool {
    words.iter().any(|w| options.contains(&w.as_str()))
}

fn names(words: &[String], verb: fn(&str) -> bool) -> bool {
    let reading = leads_with_read(words);
    let last = words.len().saturating_sub(1);
    words.iter().enumerate().any(|(i, word)| {
        let conjugated = i < last && !reading && base_form(word).is_some_and(|b| verb(&b));
        verb(word) || conjugated
    })
}

fn base_form(word: &str) -> Option<String> {
    let stem = word.strip_suffix('s')?;
    Some(match (stem.strip_suffix("ie"), stem.strip_suffix("she")) {
        (Some(stem), _) => format!("{stem}y"),
        (_, Some(stem)) => format!("{stem}sh"),
        _ => stem.to_owned(),
    })
}

fn sending(word: &str) -> bool {
    SENDING.contains(&word) || ANSWERING.contains(&word)
}

fn leads_with_read(words: &[String]) -> bool {
    let verb = words.iter().find(|w| *w != "slack");
    verb.is_some_and(|w| READING.contains(&w.as_str()))
}

fn reads(words: &[String]) -> bool {
    let acts = |pair: &[String]| {
        has(&pair[..1], &JOINING) && !["private", "public"].contains(&pair[1].as_str())
    };
    leads_with_read(words) && !has(words, &CHANGING) && !words.windows(2).any(acts)
}

fn sends_message(words: &[String]) -> bool {
    if words.iter().any(|w| joins_both(w)) {
        return true;
    }
    let drafts = has(words, &DRAFT);
    if drafts && !names(words, |w| SENDING.contains(&w)) {
        return false;
    }
    let bare = words.iter().all(|w| {
        let word = w.as_str();
        FILLER.contains(&word) || (sending(word) && !AMBIGUOUS.contains(&word))
    });
    let responds = has(words, &RESPONDING) && has(words, &MESSAGE);
    let messaging = drafts || has(words, &MESSAGE) || has(words, &MESSAGING);
    (names(words, sending) && (messaging || bare)) || responds || creates_message(words)
}

fn joins_message(words: &[String]) -> bool {
    let verb = |pair: &[String]| has(&pair[..1], &JOINING) && has(&pair[1..], &MESSAGE_VERBS);
    words.windows(2).any(verb)
}

fn joins_both(word: &str) -> bool {
    let joins = |verbs: &[&str], drafts: bool| {
        verbs
            .iter()
            .filter_map(|verb| word.split_once(verb))
            .any(|(_, rest)| {
                MESSAGE.iter().any(|m| rest.starts_with(m)) || (drafts && rest.starts_with("draft"))
            })
    };
    joins(&SENDING, true) || joins(&ANSWERING, false)
}

fn creates_message(words: &[String]) -> bool {
    has(words, &["add", "create", "write"])
        && has(words, &["message", "messages", "msg", "dm", "sms"])
}

fn writes_message(words: &[String]) -> bool {
    (has(words, &MESSAGE) && !has(words, &HANDLING) && !has(words, &READING))
        || (has(words, &COMMENT) && !has(words, &["delete", "remove"]))
}

fn shares_files(words: &[String], reads: bool) -> bool {
    words.iter().any(|w| w.contains("upload"))
        || has(words, &["share", "attach"])
        || (has(words, &["file", "files", "attachment", "attachments"])
            && !reads
            && !has(words, &["delete", "remove"]))
}

fn merges_pull_request(words: &[String]) -> bool {
    let is_request = |pair: &[String]| pair[0] == "merge" && pair[1].starts_with("request");
    let requests = words.windows(2).filter(|pair| is_request(pair)).count();
    let merges = words.iter().filter(|w| *w == "merge").count();
    let automatic = words.concat().contains("automerge");
    let names_request = requests > 0 || has(words, &PULL_REQUEST);
    automatic || (names_request && (merges > requests || has(words, &["accept"])))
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
    fn every_way_to_send_a_message_is_blocked() {
        for tool in [
            "slack_send_message",
            "slack_schedule_message",
            "slack_post_message",
            "slack_reply_to_thread",
            "conversations_add_message",
            "chat.postMessage",
            "chat_postEphemeral",
            "create_scheduled_message",
            "create_channel_message",
            "messages_create",
            "SLACK_SEND_MESSAGE",
            "Slack-Send-Message",
            "slack_sendmessage",
            "slack_send_message_draft_now",
            "slack_send_draft",
            "gmail_send_message",
            "send_message",
            "sendEmail",
            "sendSMSMessage",
            "sendHTMLEmail",
            "send_draft",
            "reply",
            "reply_all",
            "forward",
            "gmail_reply",
            "broadcast",
            "SLACK_SENDS_A_MESSAGE_TO_A_SLACK_CHANNEL",
            "slack_posts_message",
            "publishes_message",
            "sends_email_to_mailing_list",
            "replies_to_thread",
            "slack_submit_draft",
            "slack_draft_submit",
            "slack_senddraft",
            "slack_draft_sendmessage",
            "submit_draft",
            "write_message",
            "send_message2",
            "resend_email",
            "resend_message",
            "push_message",
            "push_text_message",
            "respond_to_message",
            "respond_to_email",
            "answer_message",
            "get_user_and_send_message",
        ] {
            assert_eq!(rule(tool, false), Rule::Blocked, "{tool}");
        }
    }

    #[test]
    fn no_known_slack_send_is_ever_on() {
        for tool in SLACK_SENDS {
            assert_ne!(rule(tool, true), Rule::On, "{tool}");
        }
    }

    #[test]
    fn drafts_and_reads_stay_available() {
        for tool in [
            "slack_send_message_draft",
            "slack_read_channel",
            "slack_read_thread",
            "slack_search_messages",
            "list_scheduled_messages",
            "gmail_create_draft",
            "create_draft",
            "update_draft",
            "create_reply_draft",
            "get_message",
            "label_thread",
            "trash_message",
            "create_event",
            "create_email_filter",
            "respond_to_event",
            "github_create_issue",
            "add_issue_comment",
            "postgres_query",
            "port_forward",
            "conversations_replies",
            "get_thread_replies",
            "list_posts",
            "submit_form",
            "submit",
            "send_keys",
            "push_files",
            "get_post_thread",
            "get_channel_post",
            "get_email_send_status",
        ] {
            assert_eq!(rule(tool, false), Rule::On, "{tool}");
        }
    }

    #[test]
    fn the_tools_slack_publishes_follow_the_policy() {
        for (expected, tools) in [
            (
                Rule::Blocked,
                &[
                    "slack_send_message",
                    "slack_schedule_message",
                    "slack_get_file_upload_url",
                    "slack_complete_file_upload",
                ][..],
            ),
            (
                Rule::Off,
                &[
                    "slack_add_reaction",
                    "slack_create_canvas",
                    "slack_update_canvas",
                    "slack_create_conversation",
                    "slack_create_list",
                    "slack_update_list",
                    "slack_add_list_record",
                    "slack_update_list_record",
                ],
            ),
            (
                Rule::On,
                &[
                    "slack_send_message_draft",
                    "slack_search_public",
                    "slack_search_public_and_private",
                    "slack_search_channels",
                    "slack_search_users",
                    "slack_search_emojis",
                    "slack_read_channel",
                    "slack_read_thread",
                    "slack_read_canvas",
                    "slack_read_file",
                    "slack_read_user_profile",
                    "slack_read_list",
                    "slack_list_channel_members",
                    "slack_list_user_channels",
                    "slack_get_reactions",
                ],
            ),
        ] {
            for tool in tools {
                assert_eq!(rule(tool, true), expected, "{tool}");
            }
        }
    }

    #[test]
    fn slack_tools_with_unknown_names_are_never_on_unless_they_read() {
        for (tool, expected) in [
            ("slack_upload_file", Rule::Blocked),
            ("slack_files_upload_v2", Rule::Blocked),
            ("filesCompleteUploadExternal", Rule::Blocked),
            ("slack_share_file", Rule::Blocked),
            ("slack_add_attachment", Rule::Blocked),
            ("chat_meMessage", Rule::Blocked),
            ("chat_startStream", Rule::Blocked),
            ("slack_message_user", Rule::Blocked),
            ("slack_dm_user", Rule::Blocked),
            ("slack_edit_message", Rule::Blocked),
            ("slack_add_list_comment", Rule::Blocked),
            ("post_update", Rule::Blocked),
            ("send_to_user", Rule::Blocked),
            ("slack_respond_in_thread", Rule::Blocked),
            ("slack_read_and_respond", Rule::Blocked),
            ("slack_comment_on_todo", Rule::Blocked),
            ("slack_search_and_message", Rule::Blocked),
            ("slack_get_user_and_dm", Rule::Blocked),
            ("slack_list_and_comment", Rule::Blocked),
            ("get_post_thread", Rule::Blocked),
            ("slack_search_and_direct_message", Rule::Off),
            ("slack_get_and_run_workflow", Rule::Off),
            ("slack_read_and_start_chat", Rule::Off),
            ("slack_message_history", Rule::Off),
            ("slack_bookmark_message", Rule::Off),
            ("users_lookupByEmail", Rule::Off),
            ("conversations_search_messages", Rule::Off),
            ("slack_notify_channel", Rule::Blocked),
            ("slack_delete_message", Rule::Off),
            ("slack_create_todo_from_channel", Rule::Off),
            ("slack_pin_message", Rule::Off),
            ("slack_unpin_message", Rule::Off),
            ("slack_create_todo", Rule::Off),
            ("slack_update_todo", Rule::Off),
            ("slack_create_record_channel", Rule::Off),
            ("slack_list_add_item", Rule::Off),
            ("slack_get_or_create_conversation", Rule::Off),
            ("slack_summon_robot", Rule::Off),
            ("create_draft", Rule::Off),
            ("slack_get_thread_replies", Rule::On),
            ("slack_read_list_comments", Rule::On),
            ("slack_list_pins", Rule::On),
            ("slack_list_todos", Rule::On),
            ("slack_search_salesforce_records", Rule::On),
        ] {
            assert_eq!(rule(tool, true), expected, "{tool}");
        }
    }

    #[test]
    fn uploads_and_changes_stay_available_outside_slack() {
        for tool in ["upload_file", "create_page", "update_issue"] {
            assert_eq!(rule(tool, false), Rule::On, "{tool}");
        }
    }

    #[test]
    fn merging_pull_requests_is_blocked() {
        for tool in [
            "github_merge_pull_request",
            "merge_pull_request",
            "mergePullRequest",
            "pulls_merge",
            "pulls/merge",
            "enable_pull_request_automerge",
            "merge_merge_request",
            "accept_merge_request",
            "accept_pull_request",
            "accept_mr",
            "enable_auto_merge",
            "enableAutoMerge",
        ] {
            assert_eq!(rule(tool, false), Rule::Blocked, "{tool}");
        }
        for tool in [
            "github_list_pull_requests",
            "create_merge_request",
            "get_merge_request",
            "get_pull_request_merge_status",
            "merge_cells",
        ] {
            assert_eq!(rule(tool, false), Rule::On, "{tool}");
        }
    }
}
