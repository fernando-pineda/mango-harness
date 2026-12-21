use mh_protocol::connectors::{GatewayStatus, Server, State, Tool, Transport, policy_summary};

const BLOCKED: &str = "Bloqueada en gateway";

fn server(
    (id, name): (&str, &str),
    endpoint: &str,
    connected: bool,
    summary: &str,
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
            description: (*description).into(),
            enabled: *description != BLOCKED,
            blocked: *description == BLOCKED,
        })
        .collect();
    Server {
        id: id.into(),
        name: name.into(),
        endpoint: endpoint.into(),
        transport,
        connected,
        exposed: true,
        summary: if summary.is_empty() {
            policy_summary(&tools)
        } else {
            summary.into()
        },
        tools,
        authorization_url: None,
    }
}

pub fn demo() -> State {
    State {
        gateway_url: "http://127.0.0.1:8080/mcp".into(),
        status: GatewayStatus::Ready,
        servers: vec![
            server(
                ("slack", "Slack"),
                "mcp.slack.com/mcp",
                true,
                "",
                &[
                    (
                        "slack_send_message_draft",
                        "Crear borrador para que el owner lo envíe",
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
                "PRs, issues, diffs",
                &[
                    ("github_list_pull_requests", "Listar PRs del repositorio"),
                    ("github_get_diff", "Leer diffs de un PR"),
                    ("github_create_issue", "Crear issues"),
                    ("github_merge_pull_request", BLOCKED),
                ],
            ),
            server(
                ("linear", "Linear"),
                "mcp.linear.app/mcp",
                false,
                "4 herramientas",
                &[
                    ("linear_list_issues", "Listar issues y ciclos"),
                    ("linear_get_issue", "Leer un issue"),
                    ("linear_create_issue", "Crear issues"),
                    ("linear_update_issue", "Actualizar estado"),
                ],
            ),
            server(
                ("jira", "Atlassian / Jira"),
                "mcp.atlassian.com/v1/mcp",
                false,
                "4 herramientas",
                &[
                    ("jira_search_issues", "Buscar incidencias"),
                    ("jira_get_issue", "Leer una incidencia"),
                    ("jira_create_issue", "Crear incidencias"),
                    ("jira_update_issue", "Actualizar incidencias"),
                ],
            ),
            server(
                ("notion", "Notion"),
                "mcp.notion.com/mcp",
                false,
                "3 herramientas",
                &[
                    ("notion_search", "Buscar páginas"),
                    ("notion_fetch_page", "Leer una página"),
                    ("notion_create_page", "Crear páginas"),
                ],
            ),
            server(
                ("gcal", "Google Calendar"),
                "calendar-mcp",
                true,
                "2 cuentas",
                &[
                    ("gcal_list_events", "Leer eventos de las dos cuentas"),
                    ("gcal_create_event", "Crear eventos"),
                ],
            ),
            server(
                ("gmail", "Gmail"),
                "gmail-mcp",
                true,
                "solo lectura y borradores",
                &[
                    ("gmail_read_messages", "Leer correo"),
                    ("gmail_create_draft", "Crear borradores"),
                    ("gmail_send_message", BLOCKED),
                ],
            ),
            server(
                ("sentry", "Sentry"),
                "mcp.sentry.dev/mcp",
                false,
                "3 herramientas",
                &[
                    ("sentry_list_issues", "Listar errores"),
                    ("sentry_get_event", "Leer un evento"),
                    ("sentry_resolve_issue", "Resolver incidencias"),
                ],
            ),
            server(
                ("postgres", "Postgres"),
                "stdio · postgres-mcp",
                false,
                "3 herramientas",
                &[
                    ("postgres_query", "Ejecutar consultas de solo lectura"),
                    ("postgres_list_tables", "Listar tablas"),
                    ("postgres_describe_table", "Describir una tabla"),
                ],
            ),
            server(
                ("custom", "Custom MCP"),
                "URL remota o stdio",
                false,
                "Conectar cualquier servidor",
                &[],
            ),
        ],
    }
}
