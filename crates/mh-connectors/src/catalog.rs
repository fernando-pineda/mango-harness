use mh_protocol::connectors::CUSTOM_SERVER;

use crate::store::Record;
use crate::target::Target;

const ROWS: [(&str, &str, &str); 9] = [
    ("slack", "Slack", "https://mcp.slack.com/mcp"),
    ("github", "GitHub", "https://api.githubcopilot.com/mcp"),
    ("linear", "Linear", "https://mcp.linear.app/mcp"),
    (
        "jira",
        "Atlassian / Jira",
        "https://mcp.atlassian.com/v1/mcp",
    ),
    ("notion", "Notion", "https://mcp.notion.com/mcp"),
    ("gcal", "Google Calendar", "calendar-mcp"),
    ("gmail", "Gmail", "gmail-mcp"),
    ("sentry", "Sentry", "https://mcp.sentry.dev/mcp"),
    (
        "postgres",
        "Postgres",
        "postgres-mcp --access-mode=restricted",
    ),
];

pub fn records() -> Vec<Record> {
    let rows = ROWS.iter().map(|(id, name, target)| {
        let target = Target::parse(target).expect("catalog targets are valid");
        Record::new(id, name, Some(target))
    });
    rows.chain([Record::new(CUSTOM_SERVER, "Custom MCP", None)])
        .collect()
}
