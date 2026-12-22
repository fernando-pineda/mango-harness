use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use mh_i18n::Text;
use mh_protocol::connectors::{Credential, Server, Tool, Transport};
use serde::{Deserialize, Serialize};

use crate::catalog;
use crate::policy::{self, Rule};
use crate::relay::Login;
use crate::target::Target;
use crate::texts;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub name: String,
    pub endpoint: String,
    pub target: Option<Target>,
    pub connected: bool,
    pub exposed: bool,
    pub tools: Vec<Tool>,
    pub toggles: BTreeMap<String, bool>,
    pub known: Option<BTreeSet<String>>,
    pub restore: bool,
    pub login: Option<Login>,
    pub key: String,
    pub asks: Vec<Credential>,
    #[serde(skip)]
    pub credentials: Vec<Credential>,
    #[serde(skip)]
    pub authorization_url: Option<String>,
}

impl Record {
    pub fn new(id: &str, name: &str, target: Option<Target>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            endpoint: target.as_ref().map(Target::endpoint).unwrap_or_default(),
            target,
            connected: false,
            exposed: true,
            tools: Vec::new(),
            toggles: BTreeMap::new(),
            known: None,
            restore: false,
            login: None,
            key: String::new(),
            asks: Vec::new(),
            credentials: Vec::new(),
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
        }
    }

    pub fn missing(&self) -> Vec<Credential> {
        if self.connected || self.authorization_url.is_some() {
            return Vec::new();
        }
        let row = self.target.as_ref().and_then(catalog::row);
        let needs = row.iter().flat_map(|row| &row.needs);
        let needs = needs.filter(|c| !c.is_covered_by(&self.credentials));
        let missing: BTreeSet<_> = self.asks.iter().chain(needs).cloned().collect();
        missing.into_iter().collect()
    }

    pub fn set_tool(&mut self, tool: &str, enabled: bool) -> Result<(), Text> {
        let mut tools = self.tools.iter_mut();
        let tool = tools.find(|t| t.name == tool).ok_or(texts::NO_TOOL)?;
        if enabled && tool.blocked {
            return Err(texts::TOOL_BLOCKED);
        }
        tool.enabled = enabled;
        self.toggles.insert(tool.name.clone(), enabled);
        Ok(())
    }

    pub fn discovered(&mut self, tools: impl IntoIterator<Item = (String, String)>) {
        self.list(tools.into_iter().map(|(name, description)| {
            let mut lines = description.lines().map(str::trim);
            let summary = lines.find(|line| !line.is_empty()).unwrap_or_default();
            (name, summary.to_owned())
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
            added: !catalog::has(&self.id),
            transport: self
                .target
                .as_ref()
                .map_or(Transport::Remote, Target::transport),
            connected: self.connected,
            exposed: self.exposed,
            summary: String::new(),
            tools: self.tools.clone(),
            authorization_url: self.authorization_url.clone(),
            credentials: self.credentials.clone(),
            missing: self.missing(),
        }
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
                io::Error::other(format!("{path}: line {line}, column {column}"))
            })?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        for mut record in saved {
            let row = records.iter_mut().find(|r| r.id == record.id);
            if let Some(row) = &row {
                record.name = row.name.clone();
                record.endpoint = row.endpoint.clone();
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
    let mut staged = path.as_os_str().to_owned();
    staged.push(".tmp");
    let written = write_synced(Path::new(&staged), bytes);
    let saved = written.and_then(|()| fs::rename(&staged, path));
    if saved.is_err() {
        let _ = fs::remove_file(&staged);
    }
    saved
}

fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slack() -> Record {
        let mut slack = catalog::records().remove(0);
        slack.discovered([
            described("slack_send_message", "Sends"),
            described("slack_schedule_message", "Schedules"),
            described("slack_send_message_draft", "Drafts"),
            described("slack_read_channel", "Reads a channel\nLong text"),
        ]);
        slack
    }

    fn tool<'a>(record: &'a Record, name: &str) -> &'a Tool {
        record.tools.iter().find(|t| t.name == name).unwrap()
    }

    #[test]
    fn the_catalog_shows_these_rows() {
        let rows: Vec<_> = catalog::records()
            .iter()
            .map(|r| (r.name.clone(), r.endpoint.clone()))
            .collect();
        let expected = [
            ("Slack", "mcp.slack.com/mcp"),
            ("GitHub", "api.githubcopilot.com/mcp"),
            ("Linear", "mcp.linear.app/mcp"),
            ("Atlassian / Jira", "mcp.atlassian.com/v1/mcp"),
            ("Notion", "mcp.notion.com/mcp"),
            ("Google Calendar", "calendarmcp.googleapis.com/mcp/v1self"),
            ("Gmail", "gmailmcp.googleapis.com/mcp/v1self"),
            ("Sentry", "mcp.sentry.dev/mcp"),
            ("Postgres", "stdio · postgres-mcp"),
            ("Custom MCP", ""),
        ]
        .map(|(a, b)| (a.to_owned(), b.to_owned()));
        assert_eq!(rows, expected);
    }

    #[test]
    fn only_servers_outside_the_catalog_say_they_were_added() {
        assert!(!catalog::records().iter().any(|r| r.view().added));
        let custom = row("https://mcp.slack.com/mcp").view();
        assert_eq!(serde_json::to_value(&custom).unwrap()["added"], true);
        let slack = serde_json::to_value(slack().view()).unwrap();
        assert_eq!(slack.get("added"), None);
    }

    #[test]
    fn an_edited_file_cannot_enable_a_blocked_tool() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let mut slack = slack();
        for tool in &mut slack.tools {
            tool.enabled = true;
            tool.blocked = false;
        }
        store.save(&[slack]).unwrap();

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
        records[0] = slack();
        records[0].set_tool("slack_read_channel", false).unwrap();
        records[0].exposed = false;
        let (target, _) = Target::parse("server --flag").unwrap();
        records.push(Record::new("notes", "Notes", Some(target)));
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
        let (target, _) = Target::parse(target).unwrap();
        Record::new("trabajo", "Trabajo", Some(target))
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
    fn a_tool_shows_the_first_line_of_its_description() {
        let mut record = row("npx notes");
        let docstring = "\n    Lists the notes.\n\n    Args: none\n";
        record.discovered([described("a", docstring), described("b", " \n ")]);
        let shown: Vec<_> = record.tools.iter().map(|t| &*t.description).collect();
        assert_eq!(shown, ["Lists the notes.", ""]);
    }

    #[test]
    fn discovered_tools_keep_toggles_and_put_blocked_last() {
        let mut slack = slack();
        slack.set_tool("slack_read_channel", false).unwrap();
        slack.discovered([
            described("slack_send_message", "Sends it now"),
            described("slack_read_channel", "Reads a channel\nLong text"),
            described("slack_send_message_draft", "Drafts it\nLong text"),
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
                ("slack_send_message_draft", "Drafts it", true),
                ("slack_send_message", "Sends it now", false),
            ]
        );
    }

    #[test]
    fn a_failed_write_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let taken = dir.path().join("vendor.login");
        fs::create_dir_all(taken.join("full")).unwrap();
        write_private(&taken, b"secret").unwrap_err();
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
