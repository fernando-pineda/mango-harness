use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use mh_protocol::WorkspaceState;
use mh_protocol::push::Environment;
use mh_protocol::settings::Device;
use serde::{Deserialize, Serialize};

use crate::watch::{GateKey, gate_key};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Phone {
    pub token: String,
    pub environment: Environment,
}

type Phones = BTreeMap<String, Phone>;

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Saved {
    phones: Phones,
    told_gates: BTreeSet<GateKey>,
}

pub struct Registry {
    file: PathBuf,
    saved: Mutex<Saved>,
}

impl Registry {
    pub fn open(file: PathBuf) -> io::Result<Self> {
        let saved = match File::open(&file) {
            Ok(saved) => serde_json::from_reader(io::BufReader::new(saved))?,
            Err(error) if error.kind() == ErrorKind::NotFound => Saved::default(),
            Err(error) => return Err(error),
        };
        Ok(Self {
            file,
            saved: Mutex::new(saved),
        })
    }

    pub fn phones(&self) -> Phones {
        self.lock().phones.clone()
    }

    pub fn device_summaries(&self) -> Vec<(String, Environment)> {
        self.lock()
            .phones
            .iter()
            .map(|(id, phone)| (id.clone(), phone.environment))
            .collect()
    }

    pub fn told_gates(&self) -> BTreeSet<GateKey> {
        self.lock().told_gates.clone()
    }

    pub fn record_told(&self, gate: GateKey) -> io::Result<bool> {
        let mut inserted = false;
        self.change(|saved| {
            inserted = saved.told_gates.insert(gate);
        })?;
        Ok(inserted)
    }

    pub fn forget_agent_gates(&self, agent: &str, keep: Option<&str>) -> io::Result<()> {
        let has_stale = {
            let saved = self.lock();
            saved
                .told_gates
                .iter()
                .any(|(aid, gid)| aid == agent && keep != Some(gid.as_str()))
        };
        if !has_stale {
            return Ok(());
        }
        self.change(|saved| {
            saved
                .told_gates
                .retain(|(aid, gid)| aid != agent || keep == Some(gid.as_str()));
        })
    }

    pub fn register(&self, device: String, phone: Phone) -> io::Result<()> {
        self.change(|saved| {
            saved.phones.retain(|_, other| other.token != phone.token);
            saved.phones.insert(device, phone);
        })
    }

    pub fn forget(&self, device: &str) -> io::Result<()> {
        self.change(|saved| {
            saved.phones.remove(device);
        })
    }

    pub fn forget_token(&self, token: &str) -> io::Result<()> {
        self.change(|saved| saved.phones.retain(|_, phone| phone.token != token))
    }

    pub fn keep_only(&self, paired: &[Device]) -> io::Result<()> {
        self.change(|saved| {
            let is_paired = |id: &String| paired.iter().any(|device| device.id == *id);
            saved.phones.retain(|id, _| is_paired(id));
        })
    }

    pub fn forget_closed_gates(&self, state: &WorkspaceState) -> io::Result<()> {
        let open: BTreeSet<GateKey> = state.agents.agents.iter().filter_map(gate_key).collect();
        self.change(|saved| saved.told_gates.retain(|gate| open.contains(gate)))
    }

    fn change(&self, change: impl FnOnce(&mut Saved)) -> io::Result<()> {
        let mut saved = self.lock();
        let mut next = saved.clone();
        change(&mut next);
        if next != *saved {
            self.save(&next)?;
            *saved = next;
        }
        Ok(())
    }

    fn save(&self, next: &Saved) -> io::Result<()> {
        let draft = self.file.with_extension("tmp");
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let written = options.open(&draft)?;
        serde_json::to_writer(&written, next)?;
        written.sync_all()?;
        std::fs::rename(draft, &self.file)
    }

    fn lock(&self) -> MutexGuard<'_, Saved> {
        self.saved.lock().expect("no code panics with the phones")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phone(token: &str) -> Phone {
        Phone {
            token: token.into(),
            environment: Environment::Sandbox,
        }
    }

    #[test]
    fn a_phone_paired_again_keeps_one_registration_across_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("push.json");
        let registry = Registry::open(file.clone()).unwrap();
        registry.register("old".into(), phone("aa")).unwrap();
        registry.register("new".into(), phone("aa")).unwrap();
        registry.register("ipad".into(), phone("bb")).unwrap();
        registry.register("ipad".into(), phone("cc")).unwrap();
        let expected = Phones::from([("new".into(), phone("aa")), ("ipad".into(), phone("cc"))]);
        assert_eq!(registry.phones(), expected);
        assert_eq!(Registry::open(file).unwrap().phones(), expected);
    }

    #[test]
    fn only_paired_phones_stay() {
        let dir = tempfile::tempdir().unwrap();
        let registry = Registry::open(dir.path().join("push.json")).unwrap();
        registry.register("a".into(), phone("aa")).unwrap();
        registry.register("b".into(), phone("bb")).unwrap();
        let paired = Device {
            id: "b".into(),
            name: "iPhone".into(),
            paired_at: 1,
        };
        registry.keep_only(&[paired]).unwrap();
        assert_eq!(registry.phones(), Phones::from([("b".into(), phone("bb"))]));
        registry.forget_token("bb").unwrap();
        assert!(registry.phones().is_empty());
    }

    #[test]
    fn told_gates_last_until_they_close() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("push.json");
        let registry = Registry::open(file.clone()).unwrap();
        let state = mh_fixtures::demo();
        let open = state.agents.agents.iter().find_map(gate_key).unwrap();
        assert!(registry.record_told(open.clone()).unwrap());
        assert!(!registry.record_told(open.clone()).unwrap());
        assert!(registry.record_told(("gone".into(), "g-0".into())).unwrap());
        registry.forget_closed_gates(&state).unwrap();
        let kept = Registry::open(file.clone()).unwrap().told_gates();
        assert_eq!(kept, BTreeSet::from([open.clone()]));
        registry.forget_agent_gates(&open.0, None).unwrap();
        assert!(Registry::open(file).unwrap().told_gates().is_empty());
    }
}
