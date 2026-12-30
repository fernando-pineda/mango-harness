use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::context::{self, Line, Speaker};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Compaction {
    pub summary: String,
    pub upto: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct TurnProgress {
    pub prompt_id: Option<u64>,
    pub failures: Vec<String>,
    pub words: String,
    pub shared: bool,
    pub acted: bool,
    pub reply: String,
    pub last: usize,
    pub fresh: bool,
    pub closing: String,
    pub message: Option<String>,
    pub rejected: Option<String>,
    pub heard_ids: Vec<String>,
    pub reply_group: Option<String>,
    pub streaming_msg_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_streamed_msg_id: Option<String>,
    pub chief_msg_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Record {
    pub provider: String,
    pub session: Option<String>,
    pub system: Option<String>,
    pub compaction: Option<Compaction>,
    pub in_flight: bool,
    pub background: bool,
    pub delivered: usize,
    pub sidecar_seq: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub in_flight_turn: Option<TurnProgress>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opencode_last_seq: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opencode_observed_since_ms: Option<i64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub opencode_seen_ids: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub opencode_child_aliases: BTreeMap<String, String>,
}

pub(crate) struct Thread {
    dir: PathBuf,
    pub record: Record,
    pub lines: Vec<Line>,
}

impl Thread {
    pub(crate) fn open(data_dir: &Path, key: &str) -> std::io::Result<Self> {
        let dir = dir(data_dir, key);
        let record = match std::fs::read(dir.join("session.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Record::default(),
            Err(error) => return Err(error),
        };
        let lines = read_lines(&dir)?;
        Ok(Self { dir, record, lines })
    }

    pub(crate) fn save(&self) -> std::io::Result<()> {
        write_atomic(
            &self.dir.join("session.json"),
            &serde_json::to_vec_pretty(&self.record)?,
        )
    }

    pub(crate) fn push(&mut self, line: Line) -> std::io::Result<()> {
        let mut text = serde_json::to_string(&line)?;
        text.push('\n');
        std::fs::create_dir_all(&self.dir)?;
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join("transcript.jsonl"))?
            .write_all(text.as_bytes())?;
        self.lines.push(line);
        Ok(())
    }

    pub(crate) fn rewind(&mut self, dropped: &[String]) -> std::io::Result<()> {
        let Some(at) = self.lines.iter().position(|l| dropped.contains(&l.id)) else {
            return Ok(());
        };
        self.lines.truncate(at);
        self.record.session = None;
        self.record.in_flight = false;
        self.record.background = false;
        self.record.in_flight_turn = None;
        self.record.opencode_last_seq = None;
        self.record.opencode_observed_since_ms = None;
        self.record.opencode_seen_ids.clear();
        self.record.opencode_child_aliases.clear();
        self.record.compaction.take_if(|made| made.upto > at);
        let text = self
            .lines
            .iter()
            .map(|line| serde_json::to_string(line).map(|line| line + "\n"))
            .collect::<Result<String, _>>()?;
        write_atomic(&self.dir.join("transcript.jsonl"), text.as_bytes())?;
        self.save()
    }

    pub(crate) fn uncompacted(&self) -> &[Line] {
        let from = self.record.compaction.as_ref().map_or(0, |made| made.upto);
        self.lines.get(from..).unwrap_or(&[])
    }

    pub(crate) fn messages(&self) -> usize {
        self.uncompacted()
            .iter()
            .filter(|line| line.speaker != Speaker::Failure)
            .count()
    }

    pub(crate) fn unheard(&self, end: usize) -> Option<String> {
        let delivered = self.record.delivered;
        let compaction = self.record.compaction.as_ref().filter(|_| delivered == 0);
        let from = compaction.map_or(delivered, |made| made.upto);
        let lines = self.lines.get(from..end).unwrap_or(&[]);
        context::seed(compaction.map(|made| made.summary.as_str()), lines)
    }

    pub(crate) fn compact(&mut self, prefix: &str) -> std::io::Result<()> {
        self.compact_upto(self.lines.len(), prefix)
    }

    pub(crate) fn compact_upto(&mut self, upto: usize, prefix: &str) -> std::io::Result<()> {
        let upto = upto.min(self.lines.len());
        let previous = self.record.compaction.as_ref();
        let from = previous.map_or(0, |made| made.upto).min(upto);
        let slice = self.lines.get(from..upto).unwrap_or(&[]);
        let summary = context::summary(prefix, previous.map(|made| made.summary.as_str()), slice);
        self.record.compaction = Some(Compaction { summary, upto });
        self.record.delivered = 0;
        self.record.session = None;
        self.record.opencode_last_seq = None;
        self.record.opencode_observed_since_ms = None;
        self.record.opencode_seen_ids.clear();
        self.record.opencode_child_aliases.clear();
        self.save()
    }
}

fn dir(data_dir: &Path, key: &str) -> PathBuf {
    data_dir.join("sessions").join(key)
}

fn read_lines(dir: &Path) -> std::io::Result<Vec<Line>> {
    let text = match std::fs::read_to_string(dir.join("transcript.jsonl")) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    Ok(text
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect())
}

pub fn transcript(data_dir: &Path, key: &str) -> std::io::Result<Vec<Line>> {
    read_lines(&dir(data_dir, key))
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let staged = path.with_extension(format!("{}.tmp", crate::random()));
    std::fs::write(&staged, bytes)?;
    std::fs::rename(&staged, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: &str, speaker: Speaker) -> Line {
        Line {
            id: id.to_owned(),
            speaker,
            text: format!("text {id}"),
        }
    }

    fn filled(data: &Path) -> Thread {
        let mut thread = Thread::open(data, "chief").unwrap();
        for (id, speaker) in [
            ("1", Speaker::Owner),
            ("2", Speaker::Agent),
            ("3", Speaker::Owner),
            ("4", Speaker::Agent),
        ] {
            thread.push(line(id, speaker)).unwrap();
        }
        thread.record.session = Some("s-1".to_owned());
        thread.save().unwrap();
        thread
    }

    #[test]
    fn a_thread_survives_a_restart() {
        let data = tempfile::tempdir().unwrap();
        let before = filled(data.path());
        let after = Thread::open(data.path(), "chief").unwrap();
        assert_eq!(after.record, before.record);
        assert_eq!(after.lines, before.lines);
        assert_eq!(transcript(data.path(), "chief").unwrap(), before.lines);
        assert!(transcript(data.path(), "other").unwrap().is_empty());
    }

    #[test]
    fn a_compaction_drops_the_session_and_seeds_the_next_one_with_the_summary() {
        let data = tempfile::tempdir().unwrap();
        let mut thread = filled(data.path());
        thread
            .compact("Compacted 4 messages after inactivity")
            .unwrap();
        assert_eq!(thread.record.session, None);
        assert_eq!(thread.messages(), 0);
        thread.push(line("5", Speaker::Owner)).unwrap();
        let thread = Thread::open(data.path(), "chief").unwrap();
        let seed = thread.unheard(thread.lines.len()).unwrap();
        assert!(seed.starts_with("Previous conversation summary: Compacted 4 messages"));
        assert!(seed.ends_with("Owner: text 5"));
        assert!(!seed.contains("\nOwner: text 1"));
    }

    #[test]
    fn a_rewind_forgets_the_message_what_follows_and_a_later_compaction() {
        let data = tempfile::tempdir().unwrap();
        let mut thread = filled(data.path());
        thread.compact("Conversation compacted").unwrap();
        thread
            .rewind(&["never-sent".to_owned(), "3".to_owned()])
            .unwrap();
        assert_eq!(thread.record.compaction, None);
        let ids: Vec<_> = Thread::open(data.path(), "chief")
            .unwrap()
            .lines
            .into_iter()
            .map(|line| line.id)
            .collect();
        assert_eq!(ids, ["1", "2"]);
    }
}
