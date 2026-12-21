use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use crate::{BUNDLE_FILE, FileContext, PublicKey, SignedManifest, Source, UpdateError};

const CURRENT: &str = "current";
const STAGING: &str = ".staging";

#[derive(Clone, Debug)]
pub struct Releases {
    data_dir: PathBuf,
}

impl Releases {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { data_dir }
    }

    pub fn dir(&self, build: &str) -> PathBuf {
        self.data_dir.join("releases").join(build)
    }

    pub fn feed_dir(&self, build: &str) -> PathBuf {
        self.dir(build).join("feed")
    }

    pub fn current(&self, key: &PublicKey) -> Result<Option<SignedManifest>, UpdateError> {
        let path = self.data_dir.join(CURRENT).join("feed").join(BUNDLE_FILE);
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
        let manifest = signed.manifest();
        let release = self.dir(&manifest.build);
        if release.exists() {
            return Ok(release);
        }
        let staging = self.dir(STAGING);
        if staging.exists() {
            fs::remove_dir_all(&staging).at(&staging)?;
        }
        let feed = staging.join("feed");
        fs::create_dir_all(&feed).at(&feed)?;
        for file in &manifest.files {
            let blob = feed.join(&file.sha256);
            if !blob.exists() {
                source.download(file, &blob)?;
            }
        }
        for file in manifest.local_files() {
            let target = staging.join(&file.path);
            let parent = target.parent().expect("a bundled path has a parent");
            fs::create_dir_all(parent).at(parent)?;
            fs::hard_link(feed.join(&file.sha256), &target).at(&target)?;
        }
        let bundle = feed.join(BUNDLE_FILE);
        fs::write(&bundle, signed.text()).at(&bundle)?;
        fs::rename(&staging, &release).at(&release)?;
        sync_dir(&self.data_dir.join("releases"))?;
        Ok(release)
    }

    pub fn activate(&self, build: &str) -> Result<(), UpdateError> {
        let next = self.data_dir.join(".current");
        match fs::remove_file(&next) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error).at(&next),
            _ => {}
        }
        symlink(Path::new("releases").join(build), &next).at(&next)?;
        let current = self.data_dir.join(CURRENT);
        fs::rename(&next, &current).at(&current)?;
        sync_dir(&self.data_dir)
    }

    pub fn prune(&self, running: &str) -> Result<(), UpdateError> {
        let releases = self.data_dir.join("releases");
        if !releases.exists() {
            return Ok(());
        }
        let current = fs::read_link(self.data_dir.join(CURRENT)).ok();
        let current = current.as_deref().and_then(Path::file_name);
        for entry in fs::read_dir(&releases).at(&releases)? {
            let entry = entry.at(&releases)?;
            let name = entry.file_name();
            if name != running && Some(name.as_os_str()) != current {
                fs::remove_dir_all(entry.path()).at(&entry.path())?;
            }
        }
        Ok(())
    }
}

fn sync_dir(path: &Path) -> Result<(), UpdateError> {
    File::open(path).and_then(|dir| dir.sync_all()).at(path)
}
