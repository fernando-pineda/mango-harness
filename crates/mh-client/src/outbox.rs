use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mh_protocol::{Command, UnixMs, chat};
use mh_update::hex;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const IDS_PER_MS: u64 = 1 << 10;
const IDS_PER_RUN: u64 = 1 << 30;

pub(crate) struct Outbox {
    pub(crate) client_id: String,
    pub(crate) next_id: u64,
    pub(crate) saved: BTreeMap<u64, Saved>,
    pub(crate) shelf: Shelf,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Saved {
    pub(crate) command: Command,
    pub(crate) issued_at: UnixMs,
}

#[derive(Serialize, Deserialize)]
struct Identity {
    client_id: String,
    next_id: u64,
}

#[derive(Clone)]
pub(crate) struct Shelf(Option<PathBuf>);

pub(crate) fn waits_forever(command: &Command) -> bool {
    matches!(
        command,
        Command::Chat(chat::Command::Send { .. } | chat::Command::SendAudio { .. })
    )
}

impl Outbox {
    pub(crate) fn in_memory() -> Self {
        Self {
            client_id: new_client_id(),
            next_id: 1,
            saved: BTreeMap::new(),
            shelf: Shelf(None),
        }
    }

    pub(crate) fn open(folder: &Path) -> io::Result<Self> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
        let lock = File::create(folder.join("lock"))?;
        lock.lock()?;

        let path = folder.join("client.json");
        let identity = read::<Identity>(&path)?.unwrap_or_else(|| Identity {
            client_id: new_client_id(),
            next_id: 1,
        });
        let next_id = identity.next_id.max(now_ms() as u64 * IDS_PER_MS);
        write(
            &path,
            &Identity {
                client_id: identity.client_id.clone(),
                next_id: next_id + IDS_PER_RUN,
            },
        )?;
        lock.unlock()?;

        Ok(Self {
            client_id: identity.client_id,
            next_id,
            saved: saved_in(folder)?,
            shelf: Shelf(Some(folder.into())),
        })
    }
}

impl Shelf {
    pub(crate) fn keep(&self, id: u64, command: &Command) {
        if waits_forever(command) {
            let saved = Saved {
                command: command.clone(),
                issued_at: now_ms(),
            };
            self.save(id, &saved);
        }
    }

    pub(crate) fn save(&self, id: u64, saved: &Saved) {
        if let Some(folder) = &self.0
            && let Err(error) = write(&file_of(folder, id), saved)
        {
            tracing::error!(id, %error, "cannot save a message, it only waits in memory");
        }
    }

    pub(crate) fn remove(&self, id: u64) {
        if let Some(folder) = &self.0
            && let Err(error) = fs::remove_file(file_of(folder, id))
            && error.kind() != ErrorKind::NotFound
        {
            tracing::error!(id, %error, "cannot remove a sent message");
        }
    }
}

fn file_of(folder: &Path, id: u64) -> PathBuf {
    folder.join(format!("message-{id}.json"))
}

fn saved_in(folder: &Path) -> io::Result<BTreeMap<u64, Saved>> {
    let mut saved = BTreeMap::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let id = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix("message-")?.strip_suffix(".json"))
            .and_then(|id| id.parse().ok());
        let Some(id) = id else { continue };
        match read(&path) {
            Ok(Some(message)) => {
                saved.insert(id, message);
            }
            Ok(None) => {}
            Err(error) => tracing::error!(id, %error, "cannot read a saved message"),
        }
    }
    Ok(saved)
}

fn read<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn write(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let staged = path.with_extension("staged");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&staged)?;
    file.write_all(&serde_json::to_vec(value)?)?;
    file.sync_all()?;
    fs::rename(&staged, path)
}

fn new_client_id() -> String {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).expect("the system has randomness");
    hex::encode(&bytes)
}

pub(crate) fn now_ms() -> UnixMs {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after 1970")
        .as_millis() as UnixMs
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn note(text: &str) -> Saved {
        Saved {
            command: Command::Chat(chat::Command::Send {
                text: text.into(),
                reply_to: None,
                attachments: Vec::new(),
            }),
            issued_at: 7,
        }
    }

    #[test]
    fn a_restarted_client_keeps_its_name_and_never_reuses_an_id() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("outbox");
        let first = Outbox::open(&folder).unwrap();
        let second = Outbox::open(&folder).unwrap();
        assert_eq!(second.client_id, first.client_id);
        assert!(second.next_id >= first.next_id + IDS_PER_RUN);

        write(
            &folder.join("client.json"),
            &Identity {
                client_id: first.client_id.clone(),
                next_id: 1,
            },
        )
        .unwrap();
        let restored = Outbox::open(&folder).unwrap();
        assert!(restored.next_id >= first.next_id);
    }

    #[test]
    fn messages_come_back_in_order_until_they_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let outbox = Outbox::open(dir.path()).unwrap();
        for (id, text) in [(9, "second"), (10, "third"), (2, "first")] {
            outbox.shelf.save(id, &note(text));
        }
        outbox.shelf.remove(10);
        outbox.shelf.remove(10);
        fs::write(dir.path().join("message-11.json"), "half a mess").unwrap();
        let saved = Outbox::open(dir.path()).unwrap().saved;
        let expected = [(2, note("first")), (9, note("second"))];
        assert_eq!(saved, BTreeMap::from(expected));

        let file = fs::metadata(dir.path().join("message-2.json")).unwrap();
        assert_eq!(file.permissions().mode() & 0o777, 0o600);
    }
}
