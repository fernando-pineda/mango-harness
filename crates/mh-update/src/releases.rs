use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use crate::{BUNDLE_FILE, FileContext, PublicKey, SignedManifest, Source, UpdateError};

const RELEASES: &str = "releases";
const CURRENT: &str = "current";
const PREVIOUS: &str = "previous";
const REFUSED: &str = "refused-release";
const STAGING: &str = ".staging";
const TRIAL: &str = "starts-on-trial";
const MAX_STARTS: u64 = 3;

#[derive(Clone, Debug)]
pub struct Releases {
    data_dir: PathBuf,
}

impl Releases {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { data_dir }
    }

    pub fn dir(&self, build: &str) -> PathBuf {
        self.data_dir.join(RELEASES).join(build)
    }

    pub fn current_dir(&self) -> PathBuf {
        self.data_dir.join(CURRENT)
    }

    pub fn feed_dir(&self, build: &str) -> PathBuf {
        self.dir(build).join("feed")
    }

    pub fn current_build(&self) -> Option<String> {
        self.linked(CURRENT)
    }

    pub fn current(&self, key: &PublicKey) -> Result<Option<SignedManifest>, UpdateError> {
        let path = self.current_dir().join("feed").join(BUNDLE_FILE);
        match fs::read_to_string(&path) {
            Ok(text) => SignedManifest::verify(text, key).map(Some),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).at(&path),
        }
    }

    pub fn install(
        &self,
        source: &Source,
        signed: &SignedManifest,
    ) -> Result<PathBuf, UpdateError> {
        let _lock = self.lock()?;
        let build = &signed.manifest().build;
        let release = self.dir(build);
        if release.exists() {
            let stored = fs::read_to_string(self.feed_dir(build).join(BUNDLE_FILE));
            let is_same = stored.is_ok_and(|stored| stored == signed.text());
            if is_same || self.linked(CURRENT).as_ref() == Some(build) {
                return Ok(release);
            }
            fs::remove_dir_all(&release).at(&release)?;
        }
        let staging = self.dir(STAGING);
        if staging.exists() {
            fs::remove_dir_all(&staging).at(&staging)?;
        }
        fill(&staging, source, signed)?;
        fs::rename(&staging, &release).at(&release)?;
        sync_dir(&self.data_dir.join(RELEASES))?;
        Ok(release)
    }

    pub fn activate(&self, build: &str) -> Result<(), UpdateError> {
        let _lock = self.lock()?;
        let replaced = self.linked(CURRENT);
        if replaced.as_deref() == Some(build) {
            return Ok(());
        }
        if let Some(replaced) = replaced {
            self.link(PREVIOUS, &replaced)?;
        }
        write_synced(&self.dir(build).join(TRIAL), b"0")?;
        self.link(CURRENT, build)
    }

    pub fn count_start(&self, build: &str) -> Result<Option<String>, UpdateError> {
        if !self.is_on_trial(build) {
            return Ok(None);
        }
        let path = self.dir(build).join(TRIAL);
        let starts = read_number(&path)?;
        if starts < MAX_STARTS {
            write_synced(&path, (starts + 1).to_string().as_bytes())?;
            return Ok(None);
        }
        let previous = self.linked(PREVIOUS);
        Ok(previous.filter(|previous| previous != build && self.dir(previous).exists()))
    }

    pub fn is_on_trial(&self, build: &str) -> bool {
        self.linked(CURRENT).as_deref() == Some(build) && self.dir(build).join(TRIAL).exists()
    }

    pub fn trust(&self, build: &str) -> Result<(), UpdateError> {
        let path = self.dir(build).join(TRIAL);
        fs::remove_file(&path).at(&path)
    }

    pub fn roll_back(&self, to: &str, refused: u64) -> Result<(), UpdateError> {
        let _lock = self.lock()?;
        write_synced(&self.data_dir.join(REFUSED), refused.to_string().as_bytes())?;
        self.link(CURRENT, to)
    }

    pub fn refused(&self) -> Result<u64, UpdateError> {
        read_number(&self.data_dir.join(REFUSED))
    }

    pub fn prune(&self, running: &str) -> Result<(), UpdateError> {
        let _lock = self.lock()?;
        let releases = self.data_dir.join(RELEASES);
        if !releases.exists() {
            return Ok(());
        }
        let kept = [
            Some(running.into()),
            self.linked(CURRENT),
            self.linked(PREVIOUS),
        ];
        for entry in fs::read_dir(&releases).at(&releases)? {
            let entry = entry.at(&releases)?;
            let name = entry.file_name();
            if !kept.iter().flatten().any(|kept| name == kept.as_str()) {
                fs::remove_dir_all(entry.path()).at(&entry.path())?;
            }
        }
        Ok(())
    }

    fn lock(&self) -> Result<File, UpdateError> {
        fs::create_dir_all(&self.data_dir).at(&self.data_dir)?;
        let path = self.data_dir.join("update.lock");
        let lock = File::create(&path).at(&path)?;
        lock.lock().at(&path)?;
        Ok(lock)
    }

    fn linked(&self, name: &str) -> Option<String> {
        let target = fs::read_link(self.data_dir.join(name)).ok()?;
        Some(target.file_name()?.to_str()?.into())
    }

    fn link(&self, name: &str, build: &str) -> Result<(), UpdateError> {
        let next = self.data_dir.join(format!(".{name}"));
        match fs::remove_file(&next) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error).at(&next),
            _ => {}
        }
        symlink(Path::new(RELEASES).join(build), &next).at(&next)?;
        let link = self.data_dir.join(name);
        fs::rename(&next, &link).at(&link)?;
        sync_dir(&self.data_dir)
    }
}

pub fn launch_path(exe: PathBuf) -> PathBuf {
    let mut folders = exe.ancestors().skip(2);
    if let (Some(release), Some(releases), Some(data_dir)) =
        (folders.next(), folders.next(), folders.next())
        && releases.ends_with(RELEASES)
        && let Ok(program) = exe.strip_prefix(release)
        && data_dir.join(CURRENT).join(program).exists()
    {
        return data_dir.join(CURRENT).join(program);
    }
    exe
}

fn fill(release: &Path, source: &Source, signed: &SignedManifest) -> Result<(), UpdateError> {
    let feed = release.join("feed");
    fs::create_dir_all(&feed).at(&feed)?;
    for file in &signed.manifest().files {
        let blob = feed.join(&file.sha256);
        if !blob.exists() {
            source.download(file, &blob)?;
        }
    }
    let mut folders = BTreeSet::from([release.to_path_buf(), feed.clone()]);
    for file in signed.manifest().local_files() {
        let target = release.join(&file.path);
        let parent = target.parent().expect("a bundled path has a parent");
        fs::create_dir_all(parent).at(parent)?;
        fs::hard_link(feed.join(&file.sha256), &target).at(&target)?;
        let inside = parent.ancestors().take_while(|folder| *folder != release);
        folders.extend(inside.map(Path::to_path_buf));
    }
    write_synced(&feed.join(BUNDLE_FILE), signed.text().as_bytes())?;
    folders.iter().try_for_each(|folder| sync_dir(folder))
}

fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), UpdateError> {
    let mut file = File::create(path).at(path)?;
    file.write_all(bytes).at(path)?;
    file.sync_all().at(path)
}

fn read_number(path: &Path) -> Result<u64, UpdateError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text.parse().unwrap_or_default()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error).at(path),
    }
}

fn sync_dir(path: &Path) -> Result<(), UpdateError> {
    File::open(path).and_then(|dir| dir.sync_all()).at(path)
}
