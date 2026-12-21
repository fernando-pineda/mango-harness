use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use mh_core::DomainError;
use mh_protocol::connectors::{Server, Tool, Transport, policy_summary};
use serde::{Deserialize, Serialize};

use crate::catalog;
use crate::policy::{self, Rule};
use crate::relay::Relay;
use crate::target::Target;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub name: String,
    pub endpoint: String,
    pub summary: Option<String>,
    pub target: Option<Target>,
    pub connected: bool,
    pub exposed: bool,
    pub tools: Vec<Tool>,
    pub toggles: BTreeMap<String, bool>,
    pub known: Option<BTreeSet<String>>,
    pub restore: bool,
    pub relay: Option<Relay>,
    #[serde(skip)]
    pub authorization_url: Option<String>,
}

impl Record {
    pub fn custom(id: String, name: String, target: Target) -> Self {
        Self {
            id,
            name,
            endpoint: target.endpoint(),
            summary: None,
            target: Some(target),
            connected: false,
            exposed: true,
            tools: Vec::new(),
            toggles: BTreeMap::new(),
            known: None,
            restore: false,
            relay: None,
            authorization_url: None,
        }
    }

    pub fn allows(&self, tool: &str) -> bool {
        self.exposed && self.tools.iter().any(|t| t.name == tool && t.enabled)
    }

    pub fn is_slack(&self) -> bool {
        let known = self.known.iter().flatten();
        let mut tools = self.tools.iter().map(|t| &t.name).chain(known);
        self.target.as_ref().is_some_and(Target::is_slack)
            || tools.any(|t| policy::named_for_slack(t))
    }

    pub fn list(&mut self, tools: impl IntoIterator<Item = (String, String)>) {
        self.tools = tools
            .into_iter()
            .map(|(name, description)| Tool {
                name,
                description,
                enabled: false,
                blocked: false,
            })
            .collect();
        let slack = self.is_slack();
        for tool in &mut self.tools {
            let rule = policy::rule(&tool.name, slack);
            let toggle = self.toggles.get(&tool.name);
            tool.blocked = rule == Rule::Blocked;
            tool.enabled = !tool.blocked && *toggle.unwrap_or(&(rule == Rule::On));
            if tool.blocked {
                tool.description = policy::BLOCKED_REASON.into();
            }
        }
    }

    pub fn set_tool(&mut self, tool: &str, enabled: bool) -> Result<(), DomainError> {
        let tool = self
            .tools
            .iter_mut()
            .find(|t| t.name == tool)
            .ok_or_else(|| DomainError::NotFound(tool.to_owned()))?;
        if enabled && tool.blocked {
            return Err(DomainError::Invalid(format!(
                "{} está bloqueada en el gateway y no se puede activar",
                tool.name
            )));
        }
        tool.enabled = enabled;
        self.toggles.insert(tool.name.clone(), enabled);
        Ok(())
    }

    pub fn discovered(&mut self, tools: impl IntoIterator<Item = (String, String)>) {
        let seeds = self.tools.clone();
        self.list(tools.into_iter().map(|(name, description)| {
            let seed = seeds.iter().find(|t| t.name == name);
            let description = seed
                .map(|t| t.description.clone())
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| description.lines().next().unwrap_or_default().to_owned());
            (name, description)
        }));
        let slack = self.is_slack();
        let first = self.known.is_none();
        let known = self.known.get_or_insert_default();
        for tool in &mut self.tools {
            let new = known.insert(tool.name.clone()) && !first;
            if slack && new {
                tool.enabled &= *self.toggles.entry(tool.name.clone()).or_insert(false);
            }
        }
        self.tools.sort_by_key(|t| t.blocked);
    }

    pub fn view(&self) -> Server {
        Server {
            id: self.id.clone(),
            name: self.name.clone(),
            endpoint: self.endpoint.clone(),
            transport: self
                .target
                .as_ref()
                .map_or(Transport::Remote, Target::transport),
            connected: self.connected,
            exposed: self.exposed,
            summary: self.summary(),
            tools: self.tools.clone(),
            authorization_url: self.authorization_url.clone(),
            credentials: Vec::new(),
            missing: Vec::new(),
        }
    }

    fn summary(&self) -> String {
        if self.is_slack() {
            return policy_summary(&self.tools);
        }
        self.summary.clone().unwrap_or_else(|| {
            let count = self.tools.len();
            format!("{count} herramienta{}", if count == 1 { "" } else { "s" })
        })
    }
}

pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join("connectors.json"),
        }
    }

    pub fn load(&self) -> io::Result<Vec<Record>> {
        let mut records = catalog::records();
        let saved: Vec<Record> = match fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| {
                let (path, line, column) = (self.path.display(), e.line(), e.column());
                io::Error::other(format!("{path}: línea {line}, columna {column}"))
            })?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        for mut record in saved {
            let row = records.iter_mut().find(|r| r.id == record.id);
            if let Some(row) = &row {
                record.name = row.name.clone();
                record.endpoint = row.endpoint.clone();
                record.summary = row.summary.clone();
                record.target = row.target.clone();
            }
            let tools = std::mem::take(&mut record.tools);
            record.list(tools.into_iter().map(|t| (t.name, t.description)));
            match row {
                Some(row) => *row = record,
                None => records.push(record),
            }
        }
        Ok(records)
    }

    pub fn save(&self, records: &[Record]) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            create_private_dir(dir)?;
        }
        write_private(&self.path, &serde_json::to_vec_pretty(records)?)
    }
}

pub fn create_private_dir(dir: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    fs::set_permissions(dir, Permissions::from_mode(0o700))
}

pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let staged = path.with_extension("tmp");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&staged)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(staged, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find<'a>(records: &'a [Record], id: &str) -> &'a Record {
        records.iter().find(|r| r.id == id).unwrap()
    }

    fn tool<'a>(record: &'a Record, name: &str) -> &'a Tool {
        record.tools.iter().find(|t| t.name == name).unwrap()
    }

    #[test]
    fn the_catalog_shows_these_rows() {
        let rows: Vec<_> = catalog::records()
            .iter()
            .map(|r| {
                let v = r.view();
                (v.name, v.endpoint, v.summary)
            })
            .collect();
        let expected = [
            ("Slack", "mcp.slack.com/mcp", "3 permitidas · 2 bloqueadas"),
            ("GitHub", "api.githubcopilot.com/mcp", "PRs, issues, diffs"),
            ("Linear", "mcp.linear.app/mcp", "4 herramientas"),
            (
                "Atlassian / Jira",
                "mcp.atlassian.com/v1/mcp",
                "4 herramientas",
            ),
            ("Notion", "mcp.notion.com/mcp", "3 herramientas"),
            ("Google Calendar", "calendar-mcp", "2 herramientas"),
            ("Gmail", "gmail-mcp", "solo lectura y borradores"),
            ("Sentry", "mcp.sentry.dev/mcp", "3 herramientas"),
            ("Postgres", "stdio · postgres-mcp", "3 herramientas"),
            (
                "Custom MCP",
                "URL remota o stdio",
                "Conectar cualquier servidor",
            ),
        ]
        .map(|(a, b, c)| (a.to_owned(), b.to_owned(), c.to_owned()));
        assert_eq!(rows, expected);
    }

    #[test]
    fn seeded_blocked_tools_carry_the_reason() {
        let records = catalog::records();
        for (server, name) in [
            ("slack", "slack_send_message"),
            ("slack", "slack_schedule_message"),
            ("github", "github_merge_pull_request"),
            ("gmail", "gmail_send_message"),
        ] {
            let tool = tool(find(&records, server), name);
            assert!(tool.blocked && !tool.enabled);
            assert_eq!(tool.description, "Bloqueada en gateway");
        }
        let blocked = records.iter().flat_map(|r| &r.tools).filter(|t| t.blocked);
        assert_eq!(blocked.count(), 4);
    }

    #[test]
    fn an_edited_file_cannot_enable_a_blocked_tool() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let mut records = catalog::records();
        let slack = &mut records[0];
        for tool in &mut slack.tools {
            tool.enabled = true;
            tool.blocked = false;
        }
        store.save(&records).unwrap();

        let slack = &store.load().unwrap()[0];
        for name in ["slack_send_message", "slack_schedule_message"] {
            assert!(!tool(slack, name).enabled && !slack.allows(name));
        }
        assert!(slack.allows("slack_send_message_draft"));
    }

    #[test]
    fn toggles_and_custom_servers_survive_a_reload() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let mut records = catalog::records();
        records[0].set_tool("slack_read_channel", false).unwrap();
        records[0].exposed = false;
        let target = Target::parse("KEY=v server --flag").unwrap();
        records.push(Record::custom("notes".into(), "Notes".into(), target));
        store.save(&records).unwrap();
        assert_eq!(store.load().unwrap(), records);
    }

    fn described(name: &str, description: &str) -> (String, String) {
        (name.to_owned(), description.to_owned())
    }

    fn enabled(record: &Record) -> Vec<&str> {
        let tools = record.tools.iter().filter(|t| t.enabled);
        tools.map(|t| t.name.as_str()).collect()
    }

    fn row(target: &str) -> Record {
        let target = Target::parse(target).unwrap();
        Record::custom("trabajo".into(), "Trabajo".into(), target)
    }

    #[test]
    fn slack_is_recognized_by_its_host_or_its_tools() {
        for (target, tool, slack) in [
            ("https://mcp.slack.com/mcp", "whoami", true),
            ("https://slack.com/mcp", "whoami", true),
            ("https://MCP.Slack.com./mcp", "whoami", true),
            ("npx some-slack-bridge", "slack_read_channel", true),
            ("npx some-slack-bridge", "chat_postMessage", true),
            ("npx some-slack-bridge", "chat.postMessage", true),
            ("https://notslack.com/mcp", "whoami", false),
            ("https://slack.com.evil.dev/mcp", "whoami", false),
            ("npx some-slack-bridge", "whoami", false),
        ] {
            let mut record = row(target);
            record.discovered([described(tool, ""), described("create_page", "")]);
            assert_eq!(record.is_slack(), slack, "{target} {tool}");
            assert_eq!(record.allows("create_page"), !slack, "{target} {tool}");
        }
    }

    #[test]
    fn a_tool_that_slack_adds_later_starts_off() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let mut slack = row("https://mcp.slack.com/mcp");
        let first = || ["slack_read_channel", "slack_create_canvas"].map(|t| described(t, ""));
        slack.discovered(first());
        assert_eq!(enabled(&slack), ["slack_read_channel"]);
        slack.set_tool("slack_create_canvas", true).unwrap();

        let later = ["slack_read_list", "slack_send_message_draft"].map(|t| described(t, ""));
        slack.discovered(first().into_iter().chain(later));
        slack.discovered([]);
        store.save(&[slack]).unwrap();
        let mut slack = store.load().unwrap().pop().unwrap();
        slack.discovered(
            [
                "slack_read_channel",
                "slack_create_canvas",
                "slack_read_list",
            ]
            .map(|t| described(t, "")),
        );
        assert_eq!(
            enabled(&slack),
            ["slack_read_channel", "slack_create_canvas"]
        );
        slack.set_tool("slack_read_list", true).unwrap();
        assert!(slack.allows("slack_read_list"));
    }

    #[test]
    fn a_server_that_turns_out_to_be_slack_loses_its_defaults() {
        let mut record = row("npx bridge");
        let changes = || described("create_page", "");
        record.discovered([changes()]);
        assert!(record.allows("create_page"));
        record.discovered([changes(), described("slack_read_channel", "")]);
        assert_eq!(enabled(&record), [""; 0]);
        record.discovered([changes()]);
        assert_eq!(enabled(&record), [""; 0]);
    }

    #[test]
    fn discovered_tools_keep_toggles_and_put_blocked_last() {
        let mut slack = catalog::records().remove(0);
        slack.set_tool("slack_read_channel", false).unwrap();
        slack.discovered([
            described("slack_send_message", "Sends"),
            described("slack_read_channel", "Reads a channel\nLong text"),
            described("slack_read_thread", "Reads a thread\nLong text"),
        ]);
        let tools: Vec<_> = slack
            .tools
            .iter()
            .map(|t| (t.name.as_str(), t.description.as_str(), t.enabled))
            .collect();
        assert_eq!(
            tools,
            [
                ("slack_read_channel", "Reads a channel", false),
                ("slack_read_thread", "Reads a thread", true),
                ("slack_send_message", "Bloqueada en gateway", false),
            ]
        );
    }
}
