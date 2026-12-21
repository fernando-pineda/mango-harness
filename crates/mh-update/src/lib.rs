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

pub use key::{PublicKey, SecretKey};
pub use manifest::{ANY_PLATFORM, BundledFile, Manifest, SignedManifest};
pub use releases::{Releases, launch_path};
pub use source::Source;

pub const BUNDLE_FILE: &str = "bundle.json";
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
    let mut suffix = [0; 8];
    getrandom::fill(&mut suffix)
        .map_err(io::Error::from)
        .at(target)?;
    let staged = target.with_extension(format!("{}.update", hex::encode(&suffix)));
    let replaced = source
        .download(file, &staged)
        .and_then(|()| std::fs::rename(&staged, target).at(target));
    if replaced.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    replaced
}
