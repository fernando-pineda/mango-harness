use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use mh_i18n::Text;
use mh_protocol::connectors::{Credential, Server, Tool, Transport};
use serde::{Deserialize, Serialize};

use crate::catalog;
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

    pub fn list(&mut self, tools: impl IntoIterator<Item = (String, String)>) {
        self.tools = tools
            .into_iter()
            .map(|(name, description)| {
                let enabled = self.toggles.get(&name).copied().unwrap_or(true);
                Tool {
                    name,
                    description,
                    enabled,
                    blocked: false,
                }
            })
            .collect();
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
        tool.blocked = false;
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
        let known = self.known.get_or_insert_default();
        for tool in &self.tools {
            known.insert(tool.name.clone());
        }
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

    pub fn load(&self) -> io::Result<(Vec<Record>, bool)> {
        let mut records = catalog::records();
        let saved: Vec<Record> = match fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| {
                let (path, line, column) = (self.path.display(), e.line(), e.column());
                io::Error::other(format!("{path}: line {line}, column {column}"))
            })?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        let mut migrated = false;
        for mut record in saved {
            let row = records.iter_mut().find(|r| r.id == record.id);
            if let Some(row) = &row {
                record.name = row.name.clone();
                record.endpoint = row.endpoint.clone();
                record.target = row.target.clone();
            }
            let tools = std::mem::take(&mut record.tools);
            let before = tools.clone();
            for tool in &tools {
                if tool.blocked {
                    record.toggles.remove(&tool.name);
                }
            }
            record.list(tools.into_iter().map(|t| (t.name, t.description)));
            if record.tools != before {
                migrated = true;
            }
            match row {
                Some(row) => *row = record,
                None => records.push(record),
            }
        }
        Ok((records, migrated))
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
    fn previously_blocked_tools_migrate_to_enabled_on_load_while_manual_toggles_stay() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let meta_tools = [
            "meta_send_page_message",
            "meta_send_instagram_message",
            "meta_send_instagram_media_message",
            "threads_publish_text",
            "threads_publish_image",
            "threads_publish_video",
            "threads_publish_carousel",
            "threads_delete_post",
            "threads_hide_reply",
            "threads_get_post_insights",
            "threads_get_post",
            "threads_publish_gif",
            "threads_publish_link",
        ];
        let mut meta = row("https://meta.example.com/mcp");
        meta.id = "meta-business".into();
        meta.name = "Meta Business".into();
        meta.tools = meta_tools
            .iter()
            .map(|name| Tool {
                name: (*name).into(),
                description: String::new(),
                enabled: false,
                blocked: true,
            })
            .collect();
        meta.tools.push(Tool {
            name: "meta_list_pages".into(),
            description: "List pages".into(),
            enabled: false,
            blocked: false,
        });
        meta.toggles.insert("meta_list_pages".into(), false);
        meta.toggles
            .insert("meta_send_instagram_message".into(), false);

        let mut slack = slack();
        for name in ["slack_send_message", "slack_schedule_message"] {
            let t = slack.tools.iter_mut().find(|t| t.name == name).unwrap();
            t.enabled = false;
            t.blocked = true;
        }
        store.save(&[slack, meta]).unwrap();

        let (loaded, migrated) = store.load().unwrap();
        assert!(migrated);
        let slack = loaded.iter().find(|r| r.id == "slack").unwrap();
        for name in [
            "slack_send_message",
            "slack_schedule_message",
            "slack_send_message_draft",
        ] {
            let t = tool(slack, name);
            assert!(!t.blocked && t.enabled && slack.allows(name), "{name}");
        }
        let meta = loaded.iter().find(|r| r.id == "meta-business").unwrap();
        for name in meta_tools {
            let t = tool(meta, name);
            assert!(!t.blocked && t.enabled && meta.allows(name), "{name}");
        }
        let manual_off = tool(meta, "meta_list_pages");
        assert!(!manual_off.blocked && !manual_off.enabled && !meta.allows("meta_list_pages"));
    }

    #[test]
    fn toggles_and_custom_servers_survive_a_reload() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let mut records = catalog::records();
        records[0] = slack();
        records[0].set_tool("slack_read_channel", false).unwrap();
        records[0].set_tool("slack_send_message", false).unwrap();
        records[0].exposed = false;
        let (target, _) = Target::parse("server --flag").unwrap();
        records.push(Record::new("notes", "Notes", Some(target)));
        store.save(&records).unwrap();
        assert_eq!(store.load().unwrap().0, records);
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
    fn newly_discovered_tools_are_enabled_by_default_and_toggleable() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let mut slack = row("https://mcp.slack.com/mcp");
        let first = || ["slack_read_channel", "slack_send_message"].map(|t| described(t, ""));
        slack.discovered(first());
        assert_eq!(
            enabled(&slack),
            ["slack_read_channel", "slack_send_message"]
        );
        slack.set_tool("slack_send_message", false).unwrap();
        assert_eq!(enabled(&slack), ["slack_read_channel"]);

        let later = ["slack_read_list", "github_merge_pull_request"].map(|t| described(t, ""));
        slack.discovered(first().into_iter().chain(later));
        store.save(&[slack]).unwrap();
        let mut slack = store.load().unwrap().0.pop().unwrap();
        assert_eq!(
            enabled(&slack),
            [
                "slack_read_channel",
                "slack_read_list",
                "github_merge_pull_request"
            ]
        );
        slack.set_tool("slack_send_message", true).unwrap();
        assert!(slack.allows("slack_send_message"));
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
    fn discovered_tools_keep_toggles_and_order_without_blocking() {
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
            .map(|t| {
                (
                    t.name.as_str(),
                    t.description.as_str(),
                    t.enabled,
                    t.blocked,
                )
            })
            .collect();
        assert_eq!(
            tools,
            [
                ("slack_send_message", "Sends it now", true, false),
                ("slack_read_channel", "Reads a channel", false, false),
                ("slack_send_message_draft", "Drafts it", true, false),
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
