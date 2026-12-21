use std::convert::Infallible;
use std::fs::{File, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use sha2::{Digest, Sha256};

use crate::{
    BUNDLE_FILE, BundledFile, FileContext, PublicKey, SignedManifest, UpdateError, hex, http,
};

const MAX_MANIFEST: u64 = 4 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Folder(PathBuf),
    Http { url: String, token: Option<String> },
}

impl FromStr for Source {
    type Err = Infallible;

    fn from_str(text: &str) -> Result<Self, Infallible> {
        Ok(
            if text.starts_with("https://") || text.starts_with("http://") {
                Self::Http {
                    url: text.trim_end_matches('/').into(),
                    token: None,
                }
            } else {
                Self::Folder(text.into())
            },
        )
    }
}

impl Source {
    pub fn manifest(&self, key: &PublicKey) -> Result<SignedManifest, UpdateError> {
        let mut text = String::new();
        self.open(BUNDLE_FILE)?
            .take(MAX_MANIFEST)
            .read_to_string(&mut text)
            .at(Path::new(BUNDLE_FILE))?;
        SignedManifest::verify(text, key)
    }

    pub fn download(&self, file: &BundledFile, target: &Path) -> Result<(), UpdateError> {
        let mut input = self.open(&file.sha256)?.take(file.size + 1);
        let mut output = File::create(target).at(target)?;
        let mut hash = Sha256::new();
        let mut size = 0;
        let mut buffer = vec![0; 64 << 10];
        loop {
            let read = match input.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error).at(Path::new(&file.path)),
            };
            hash.update(&buffer[..read]);
            output.write_all(&buffer[..read]).at(target)?;
            size += read as u64;
        }
        if size != file.size || hex::encode(&hash.finalize()) != file.sha256 {
            drop(output);
            std::fs::remove_file(target).at(target)?;
            return Err(UpdateError::Checksum(file.path.clone()));
        }
        let mode = if file.executable { 0o755 } else { 0o644 };
        output
            .set_permissions(Permissions::from_mode(mode))
            .at(target)?;
        output.sync_all().at(target)
    }

    fn open(&self, name: &str) -> Result<Box<dyn Read>, UpdateError> {
        match self {
            Self::Folder(folder) => {
                let path = folder.join(name);
                Ok(Box::new(File::open(&path).at(&path)?))
            }
            Self::Http { url, token } => Ok(http::get(&format!("{url}/{name}"), token.as_deref())?),
        }
    }
}
