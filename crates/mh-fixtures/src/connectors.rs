use mh_protocol::connectors::{
    Credential, GatewayStatus, Server, State, Tool, Transport, Watcher, WatcherRouting,
    WatcherSource, WatcherStatus,
};

const BLOCKED: &str = "blocked";

fn server(
    (id, name): (&str, &str),
    endpoint: &str,
    connected: bool,
    tools: &[(&str, &str)],
) -> Server {
    let transport = if endpoint.starts_with("stdio") {
        Transport::Stdio
    } else {
        Transport::Remote
    };
    let tools: Vec<Tool> = tools
        .iter()
        .map(|(name, description)| Tool {
            name: (*name).into(),
            description: if *description == BLOCKED {
                String::new()
            } else {
                (*description).into()
            },
            enabled: *description != BLOCKED,
            blocked: *description == BLOCKED,
        })
        .collect();
    Server {
        id: id.into(),
        name: name.into(),
        endpoint: endpoint.into(),
        added: false,
        transport,
        connected,
        exposed: true,
        summary: String::new(),
        tools,
        authorization_url: None,
        credentials: Vec::new(),
        missing: Vec::new(),
    }
}

pub fn demo() -> State {
    let mut state = State {
        gateway_url: "http://127.0.0.1:8080/mcp".into(),
        status: GatewayStatus::Ready,
        servers: vec![
            server(
                ("slack", "Slack"),
                "mcp.slack.com/mcp",
                true,
                &[
                    (
                        "slack_send_message_draft",
                        "Create a draft for the owner to send",
                    ),
                    ("slack_read_channel", ""),
                    ("slack_search_messages", ""),
                    ("slack_send_message", BLOCKED),
                    ("slack_schedule_message", BLOCKED),
                ],
            ),
            server(
                ("github", "GitHub"),
                "api.githubcopilot.com/mcp",
                true,
                &[
                    (
                        "github_list_pull_requests",
                        "List the pull requests of a repository",
                    ),
                    ("github_get_diff", "Read the diff of a pull request"),
                    ("github_create_issue", "Create an issue"),
                    ("github_merge_pull_request", BLOCKED),
                ],
            ),
            server(
                ("linear", "Linear"),
                "mcp.linear.app/mcp",
                false,
                &[
                    ("linear_list_issues", "List issues and cycles"),
                    ("linear_get_issue", "Read an issue"),
                    ("linear_create_issue", "Create an issue"),
                    ("linear_update_issue", "Update an issue"),
                ],
            ),
            server(
                ("jira", "Atlassian / Jira"),
                "mcp.atlassian.com/v1/mcp",
                false,
                &[
                    ("jira_search_issues", "Search issues"),
                    ("jira_get_issue", "Read an issue"),
                    ("jira_create_issue", "Create an issue"),
                    ("jira_update_issue", "Update an issue"),
                ],
            ),
            server(
                ("notion", "Notion"),
                "mcp.notion.com/mcp",
                false,
                &[
                    ("notion_search", "Search pages"),
                    ("notion_fetch_page", "Read a page"),
                    ("notion_create_page", "Create a page"),
                ],
            ),
            server(
                ("gcal", "Google Calendar"),
                "calendar-mcp",
                true,
                &[
                    ("gcal_list_events", "List calendar events"),
                    ("gcal_create_event", "Create an event"),
                ],
            ),
            server(
                ("gmail", "Gmail"),
                "gmail-mcp",
                true,
                &[
                    ("gmail_read_messages", "Read messages"),
                    ("gmail_create_draft", "Create a draft"),
                    ("gmail_send_message", BLOCKED),
                ],
            ),
            server(
                ("sentry", "Sentry"),
                "mcp.sentry.dev/mcp",
                false,
                &[
                    ("sentry_list_issues", "List errors"),
                    ("sentry_get_event", "Read an event"),
                    ("sentry_resolve_issue", "Resolve an issue"),
                ],
            ),
            server(
                ("postgres", "Postgres"),
                "stdio · postgres-mcp",
                false,
                &[
                    ("postgres_query", "Run a read-only query"),
                    ("postgres_list_tables", "List tables"),
                    ("postgres_describe_table", "Describe a table"),
                ],
            ),
            server(("custom", "Custom MCP"), "", false, &[]),
        ],
        watchers: demo_watchers(),
    };
    for signed_in in &mut state.servers[..2] {
        signed_in.credentials = vec![Credential::ClientId, Credential::ClientSecret];
    }
    state
}

fn demo_watchers() -> Vec<Watcher> {
    vec![
        Watcher {
            id: "sentry-prod".into(),
            name: "Sentry".into(),
            enabled: true,
            source: WatcherSource::Sentry,
            connector: "Webhook · prod-errors".into(),
            filter: "level:fatal OR error.unhandled".into(),
            events: vec!["error".into()],
            channels: Vec::new(),
            debounce_secs: 30,
            poll_secs: 30,
            provider: "anthropic".into(),
            model: "claude-haiku-4.5".into(),
            effort: "low".into(),
            routing: WatcherRouting::NotifyChiefIfActionable,
            target_project: None,
            instructions: "Check context via global MCP. If no bug fix or task needs delegation, leave a draft reply following owner rules and return actionable: false.".into(),
            has_secret: true,
            status: WatcherStatus::Idle,
            grouped_events: 0,
            last_summary: None,
            escalated_to: None,
            last_event_at: None,
            last_evaluated_at: None,
        },
        Watcher {
            id: "github-prs".into(),
            name: "GitHub".into(),
            enabled: true,
            source: WatcherSource::Github,
            connector: "pull_request.opened".into(),
            filter: "label:bug OR check:failed".into(),
            events: vec!["pull_request".into(), "check_run".into()],
            channels: Vec::new(),
            debounce_secs: 45,
            poll_secs: 30,
            provider: "google".into(),
            model: "gemini-2.5-flash".into(),
            effort: "low".into(),
            routing: WatcherRouting::NotifyChiefIfActionable,
            target_project: None,
            instructions: String::new(),
            has_secret: true,
            status: WatcherStatus::Idle,
            grouped_events: 0,
            last_summary: None,
            escalated_to: None,
            last_event_at: None,
            last_evaluated_at: None,
        },
        Watcher {
            id: "slack-alerts".into(),
            name: "Slack".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "slack".into(),
            filter: String::new(),
            events: vec![
                "dm".into(),
                "mention".into(),
                "channel_messages".into(),
            ],
            channels: vec!["#alerts".into()],
            debounce_secs: 60,
            poll_secs: 30,
            provider: "anthropic".into(),
            model: "claude-haiku-4.5".into(),
            effort: "low".into(),
            routing: WatcherRouting::NotifyChiefIfActionable,
            target_project: None,
            instructions: String::new(),
            has_secret: true,
            status: WatcherStatus::Idle,
            grouped_events: 0,
            last_summary: None,
            escalated_to: None,
            last_event_at: None,
            last_evaluated_at: None,
        },
        Watcher {
            id: "webhook-deploy".into(),
            name: "Webhook".into(),
            enabled: false,
            source: WatcherSource::Webhook,
            connector: "/v1/watchers/webhook-deploy/events".into(),
            filter: "status >= 500".into(),
            events: Vec::new(),
            channels: Vec::new(),
            debounce_secs: 15,
            poll_secs: 0,
            provider: "openai".into(),
            model: "gpt-4.1-mini".into(),
            effort: "low".into(),
            routing: WatcherRouting::NotifyChiefIfActionable,
            target_project: None,
            instructions: String::new(),
            has_secret: false,
            status: WatcherStatus::Idle,
            grouped_events: 0,
            last_summary: None,
            escalated_to: None,
            last_event_at: None,
            last_evaluated_at: None,
        },
    ]
}
