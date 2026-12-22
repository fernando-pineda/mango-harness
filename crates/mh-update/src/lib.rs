pub mod bundle;
pub mod hex;
pub mod http;
mod key;
mod manifest;
pub mod paths;
mod releases;
mod source;

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rustix::fs::{CWD, RenameFlags, renameat_with};

pub use key::{PublicKey, SecretKey};
pub use manifest::{ANY_PLATFORM, BundledFile, Manifest, SignedManifest};
pub use releases::{Releases, launch_path};
pub use source::Source;

pub const BUNDLE_FILE: &str = "bundle.json";
pub const APP: &str = "Mango Harness.app";
const ABANDONED_AFTER: Duration = Duration::from_hours(24);
pub const PUBLIC_KEY: Option<&str> = option_env!("MH_UPDATE_PUBLIC_KEY");

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("{path}: {source}")]
    File { path: PathBuf, source: io::Error },
    #[error("download failed: {0}")]
    Http(#[from] ureq::Error),
    #[error("unreadable bundle: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the bundle signature is not valid")]
    Signature,
    #[error("invalid key: expected {expected} hex characters")]
    Key { expected: usize },
    #[error("unsafe bundle: {0}")]
    Unsafe(String),
    #[error("{0} does not match its signed checksum")]
    Checksum(String),
    #[error("the bundle has no {path} for {platform}")]
    Missing { path: String, platform: String },
    #[error("the daemon offers build {offered}, expected {expected}")]
    WrongBuild { offered: String, expected: String },
}

pub(crate) trait FileContext<T> {
    fn at(self, path: &Path) -> Result<T, UpdateError>;
}

impl<T> FileContext<T> for io::Result<T> {
    fn at(self, path: &Path) -> Result<T, UpdateError> {
        self.map_err(|source| UpdateError::File {
            path: path.into(),
            source,
        })
    }
}

pub fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

pub fn replace(source: &Source, file: &BundledFile, target: &Path) -> Result<(), UpdateError> {
    let staged = staged_beside(target)?;
    let replaced = source
        .download(file, &staged)
        .and_then(|()| std::fs::rename(&staged, target).at(target));
    if replaced.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    replaced
}

pub fn app_folder(exe: &Path) -> Option<&Path> {
    let mut folders = exe.ancestors().skip(1);
    folders.find(|folder| {
        folder
            .extension()
            .is_some_and(|extension| extension == "app")
    })
}

pub fn replace_app(source: &Source, manifest: &Manifest, app: &Path) -> Result<(), UpdateError> {
    let files = manifest.app_files()?;
    let mut is_current = true;
    for (file, path) in &files {
        is_current = is_current && file.is_at(&app.join(path))?;
    }
    if is_current {
        return Ok(());
    }
    let staged = staged_beside(app)?;
    let replaced = files
        .iter()
        .try_for_each(|(file, path)| {
            let target = staged.join(path);
            let folder = target.parent().expect("a bundled path has a parent");
            std::fs::create_dir_all(folder).at(folder)?;
            source.download(file, &target)
        })
        .and_then(|()| {
            renameat_with(CWD, &staged, CWD, app, RenameFlags::EXCHANGE)
                .map_err(io::Error::from)
                .at(app)
        });
    let removed = std::fs::remove_dir_all(&staged);
    replaced?;
    removed.at(&staged)
}

fn staged_beside(target: &Path) -> Result<PathBuf, UpdateError> {
    let mut suffix = [0; 8];
    getrandom::fill(&mut suffix)
        .map_err(io::Error::from)
        .at(target)?;
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let prefix = format!(".{name}.");
    remove_abandoned(target.parent().unwrap_or(target), &prefix)?;
    Ok(target.with_file_name(format!("{prefix}{}.update", hex::encode(&suffix))))
}

fn remove_abandoned(folder: &Path, prefix: &str) -> Result<(), UpdateError> {
    for entry in std::fs::read_dir(folder).at(folder)? {
        let entry = entry.at(folder)?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let is_abandoned = || {
            let staged_at = entry.metadata().and_then(|metadata| metadata.modified());
            staged_at.is_ok_and(|at| at.elapsed().is_ok_and(|age| age > ABANDONED_AFTER))
        };
        if name.starts_with(prefix) && name.ends_with(".update") && is_abandoned() {
            let path = entry.path();
            if path.is_dir() {
                std::fs::remove_dir_all(&path).at(&path)?;
            } else {
                std::fs::remove_file(&path).at(&path)?;
            }
        }
    }
    Ok(())
}
