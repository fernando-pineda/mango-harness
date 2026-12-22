use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use mh_protocol::journeys::Journey;
use mh_update::hex;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use crate::error::{Error, Result};
use crate::png::{self, Flaw};

const MAX_ID_CHARS: usize = 64;
const EXTENSION: &str = ".png";

pub struct Shelf {
    root: PathBuf,
}

pub struct Delivery {
    dir: TempDir,
    names: HashMap<String, (String, [u32; 2])>,
}

pub fn is_id(id: &str) -> bool {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    id.len() <= MAX_ID_CHARS && id.starts_with(plain) && id.chars().all(|c| plain(c) || c == '-')
}

fn is_name(file: &str) -> bool {
    file.strip_suffix(EXTENSION)
        .is_some_and(|hash| hex::decode::<32>(hash).is_some())
}

pub fn url(journey: &str, name: &str) -> String {
    format!("/v1/journeys/{journey}/{name}")
}

fn names(journey: &Journey) -> impl Iterator<Item = &str> {
    journey
        .screens
        .iter()
        .flat_map(|screen| [&screen.dark, &screen.light])
        .flatten()
        .filter_map(|url| url.rsplit('/').next())
}

impl Delivery {
    pub fn add(&mut self, label: String, bytes: &[u8]) -> Result<()> {
        let size = match png::dimensions(bytes) {
            Ok(size) => size,
            Err(Flaw::Broken) => return Err(Error::NotPng(label)),
            Err(Flaw::TooBig) => return Err(Error::BigImage(label)),
        };
        let name = format!("{}{EXTENSION}", hex::encode(&Sha256::digest(bytes)));
        let mut file = File::create(self.dir.path().join(&name))?;
        file.write_all(bytes)?;
        file.sync_all()?;
        match self.names.insert(label.clone(), (name, size)) {
            Some(_) => Err(Error::RepeatedPart(label)),
            None => Ok(()),
        }
    }

    pub fn labels(&self) -> impl Iterator<Item = &str> {
        self.names.keys().map(String::as_str)
    }

    pub fn name(&self, label: &str) -> Option<&str> {
        self.names.get(label).map(|(name, _)| name.as_str())
    }

    pub fn size(&self, label: &str) -> Option<[u32; 2]> {
        self.names.get(label).map(|(_, size)| *size)
    }
}

impl Shelf {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            root: data_dir.join("journeys"),
        }
    }

    pub fn open_delivery(&self) -> Result<Delivery> {
        fs::create_dir_all(&self.root)?;
        let dir = tempfile::Builder::new()
            .prefix(".incoming-")
            .tempdir_in(&self.root)?;
        Ok(Delivery {
            dir,
            names: HashMap::new(),
        })
    }

    fn home(&self, journey: &str) -> io::Result<PathBuf> {
        let home = self.root.join(journey);
        match fs::symlink_metadata(&home) {
            Ok(found) if !found.is_dir() => Err(ErrorKind::NotADirectory.into()),
            _ => Ok(home),
        }
    }

    pub fn place(&self, journey: &str, delivery: &Delivery) -> io::Result<()> {
        let home = self.home(journey)?;
        fs::create_dir_all(&home)?;
        for name in delivery
            .names
            .values()
            .map(|(name, _)| name)
            .collect::<HashSet<_>>()
        {
            fs::rename(delivery.dir.path().join(name), home.join(name))?;
        }
        Ok(())
    }

    pub fn tidy(&self, id: &str, versions: &[&Journey]) -> io::Result<()> {
        let home = self.home(id)?;
        if versions.is_empty() {
            return absent_is_fine(fs::remove_dir_all(home));
        }
        let kept: HashSet<_> = versions.iter().flat_map(|version| names(version)).collect();
        for entry in entries(&home)? {
            if entry
                .file_name()
                .to_str()
                .is_none_or(|name| !kept.contains(name))
            {
                remove(&entry)?;
            }
        }
        Ok(())
    }

    pub fn sweep(&self, journeys: &[Journey]) -> io::Result<()> {
        for entry in entries(&self.root)? {
            let name = entry.file_name();
            match journeys.iter().find(|journey| name == *journey.id) {
                Some(journey) => self.tidy(&journey.id, &[journey])?,
                None => remove(&entry)?,
            }
        }
        Ok(())
    }

    pub fn find(&self, journey: &str, file: &str) -> Option<PathBuf> {
        if !is_id(journey) || !is_name(file) {
            return None;
        }
        let expected = self.root.canonicalize().ok()?.join(journey).join(file);
        let real = expected.canonicalize().ok()?;
        (real == expected && real.is_file()).then_some(real)
    }

    pub fn png_size(&self, journey: &str, url: &str) -> Option<[u32; 2]> {
        let file = url.rsplit('/').next()?;
        let path = self.find(journey, file)?;
        let mut header = [0u8; 33];
        let mut handle = File::open(path).ok()?;
        io::Read::read_exact(&mut handle, &mut header).ok()?;
        png::header_size(&header)
    }
}

fn entries(dir: &Path) -> io::Result<Vec<fs::DirEntry>> {
    match fs::read_dir(dir) {
        Ok(entries) => entries.collect(),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

fn remove(entry: &fs::DirEntry) -> io::Result<()> {
    if entry.file_type()?.is_dir() {
        fs::remove_dir_all(entry.path())
    } else {
        fs::remove_file(entry.path())
    }
}

fn absent_is_fine(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::png::samples::png;

    fn shelf() -> (TempDir, Shelf) {
        let dir = tempfile::tempdir().unwrap();
        let shelf = Shelf::new(dir.path());
        (dir, shelf)
    }

    fn placed(shelf: &Shelf, pixels: &[u8]) -> String {
        let mut delivery = shelf.open_delivery().unwrap();
        delivery.add("a".into(), &png(4, 4, &[pixels])).unwrap();
        shelf.place("kinal", &delivery).unwrap();
        delivery.name("a").unwrap().to_string()
    }

    #[test]
    fn a_placed_capture_is_found_by_its_exact_name() {
        let (_dir, shelf) = shelf();
        let name = placed(&shelf, b"one");
        let path = shelf.find("kinal", &name).unwrap();
        assert_eq!(fs::read(path).unwrap(), png(4, 4, &[b"one"]));
        let hidden = format!("../kinal/{name}");
        for (id, file) in [
            ("..", name.as_str()),
            ("kinal/../kinal", &name),
            ("Kinal", &name),
            ("", &name),
            ("kinal", &hidden),
            ("kinal", "../../workspace.sqlite3"),
            ("kinal", "notes.png"),
            ("kinal", ""),
        ] {
            assert_eq!(shelf.find(id, file), None, "{id}/{file}");
        }
    }

    #[test]
    fn links_never_lead_out_of_the_folder() {
        let (dir, shelf) = shelf();
        let name = placed(&shelf, b"one");
        let outside = dir.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join(&name), "secret").unwrap();

        symlink(&outside, dir.path().join("journeys/linked")).unwrap();
        assert_eq!(shelf.find("linked", &name), None);
        let delivery = shelf.open_delivery().unwrap();
        assert!(shelf.place("linked", &delivery).is_err());
        assert!(shelf.tidy("linked", &[]).is_err());
        assert!(outside.join(&name).exists());

        let capture = dir.path().join("journeys/kinal").join(&name);
        fs::remove_file(&capture).unwrap();
        symlink(outside.join(&name), &capture).unwrap();
        assert_eq!(shelf.find("kinal", &name), None);
    }

    #[test]
    fn sweeping_leaves_only_what_the_journeys_use() {
        let (dir, shelf) = shelf();
        let root = dir.path().join("journeys");
        placed(&shelf, b"one");
        fs::create_dir_all(root.join(".incoming-dead")).unwrap();
        fs::write(root.join("stray"), "").unwrap();
        shelf.sweep(&[]).unwrap();
        assert!(entries(&root).unwrap().is_empty());
    }
}
