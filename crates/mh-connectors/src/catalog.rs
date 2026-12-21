use std::collections::BTreeMap;

use mh_protocol::connectors::CUSTOM_SERVER;

use crate::store::Record;
use crate::target::Target;

type Seed = (&'static str, &'static str);

pub fn records() -> Vec<Record> {
    vec![
        entry(
            ("slack", "Slack"),
            "mcp.slack.com/mcp",
            None,
            "https://mcp.slack.com/mcp",
            &[
                (
                    "slack_send_message_draft",
                    "Crear borrador para que el owner lo envíe",
                ),
                ("slack_read_channel", ""),
                ("slack_search_messages", ""),
                ("slack_send_message", ""),
                ("slack_schedule_message", ""),
            ],
        ),
        entry(
            ("github", "GitHub"),
            "api.githubcopilot.com/mcp",
            Some("PRs, issues, diffs"),
            "https://api.githubcopilot.com/mcp",
            &[
                ("github_list_pull_requests", "Listar PRs del repositorio"),
                ("github_get_diff", "Leer diffs de un PR"),
                ("github_create_issue", "Crear issues"),
                ("github_merge_pull_request", ""),
            ],
        ),
        entry(
            ("linear", "Linear"),
            "mcp.linear.app/mcp",
            None,
            "https://mcp.linear.app/mcp",
            &[
                ("linear_list_issues", "Listar issues y ciclos"),
                ("linear_get_issue", "Leer un issue"),
                ("linear_create_issue", "Crear issues"),
                ("linear_update_issue", "Actualizar estado"),
            ],
        ),
        entry(
            ("jira", "Atlassian / Jira"),
            "mcp.atlassian.com/v1/mcp",
            None,
            "https://mcp.atlassian.com/v1/mcp",
            &[
                ("jira_search_issues", "Buscar incidencias"),
                ("jira_get_issue", "Leer una incidencia"),
                ("jira_create_issue", "Crear incidencias"),
                ("jira_update_issue", "Actualizar incidencias"),
            ],
        ),
        entry(
            ("notion", "Notion"),
            "mcp.notion.com/mcp",
            None,
            "https://mcp.notion.com/mcp",
            &[
                ("notion_search", "Buscar páginas"),
                ("notion_fetch_page", "Leer una página"),
                ("notion_create_page", "Crear páginas"),
            ],
        ),
        entry(
            ("gcal", "Google Calendar"),
            "calendar-mcp",
            None,
            "calendar-mcp",
            &[
                ("gcal_list_events", "Leer eventos"),
                ("gcal_create_event", "Crear eventos"),
            ],
        ),
        entry(
            ("gmail", "Gmail"),
            "gmail-mcp",
            Some("solo lectura y borradores"),
            "gmail-mcp",
            &[
                ("gmail_read_messages", "Leer correo"),
                ("gmail_create_draft", "Crear borradores"),
                ("gmail_send_message", ""),
            ],
        ),
        entry(
            ("sentry", "Sentry"),
            "mcp.sentry.dev/mcp",
            None,
            "https://mcp.sentry.dev/mcp",
            &[
                ("sentry_list_issues", "Listar errores"),
                ("sentry_get_event", "Leer un evento"),
                ("sentry_resolve_issue", "Resolver incidencias"),
            ],
        ),
        entry(
            ("postgres", "Postgres"),
            "stdio · postgres-mcp",
            None,
            "postgres-mcp --access-mode=restricted",
            &[
                ("postgres_query", "Ejecutar consultas de solo lectura"),
                ("postgres_list_tables", "Listar tablas"),
                ("postgres_describe_table", "Describir una tabla"),
            ],
        ),
        Record {
            id: CUSTOM_SERVER.into(),
            name: "Custom MCP".into(),
            endpoint: "URL remota o stdio".into(),
            summary: Some("Conectar cualquier servidor".into()),
            target: None,
            connected: false,
            exposed: true,
            tools: Vec::new(),
            toggles: BTreeMap::new(),
            known: None,
            restore: false,
            relay: None,
            authorization_url: None,
        },
    ]
}

fn entry(
    (id, name): Seed,
    endpoint: &str,
    summary: Option<&str>,
    target: &str,
    tools: &[Seed],
) -> Record {
    let target = Target::parse(target).expect("catalog targets are valid");
    let mut record = Record {
        endpoint: endpoint.into(),
        summary: summary.map(Into::into),
        ..Record::custom(id.into(), name.into(), target)
    };
    record.list(
        tools
            .iter()
            .map(|(name, description)| (name.to_string(), description.to_string())),
    );
    record
}
