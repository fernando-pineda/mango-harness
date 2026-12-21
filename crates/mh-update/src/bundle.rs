use std::fs::{self, File};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::{
    BUNDLE_FILE, BundledFile, FileContext, Manifest, SecretKey, SignedManifest, UpdateError, hex,
};

pub fn write(
    out: &Path,
    build: &str,
    release: u64,
    trees: &[(String, PathBuf)],
    key: &SecretKey,
) -> Result<SignedManifest, UpdateError> {
    fs::create_dir_all(out).at(out)?;
    let mut files = Vec::new();
    for (platform, root) in trees {
        for path in walk(root)? {
            let bytes = fs::read(&path).at(&path)?;
            let sha256 = hex::encode(&Sha256::digest(&bytes));
            put(out, &sha256, &bytes)?;
            let relative = path.strip_prefix(root).expect("walked from the root");
            let relative = relative
                .to_str()
                .ok_or_else(|| UpdateError::Unsafe(format!("path {relative:?}")))?;
            let mode = fs::metadata(&path).at(&path)?.permissions().mode();
            files.push(BundledFile {
                platform: platform.clone(),
                path: relative.into(),
                sha256,
                size: bytes.len() as u64,
                executable: mode & 0o111 != 0,
            });
        }
    }
    let manifest = Manifest {
        release,
        build: build.into(),
        files,
    };
    let signed = SignedManifest::sign(manifest, key)?;
    put(out, BUNDLE_FILE, signed.text().as_bytes())?;
    Ok(signed)
}

fn put(out: &Path, name: &str, bytes: &[u8]) -> Result<(), UpdateError> {
    let staged = out.join(".staged");
    fs::write(&staged, bytes).at(&staged)?;
    File::open(&staged)
        .and_then(|file| file.sync_all())
        .at(&staged)?;
    let target = out.join(name);
    fs::rename(&staged, &target).at(&target)
}

fn walk(root: &Path) -> Result<Vec<PathBuf>, UpdateError> {
    let mut entries = fs::read_dir(root)
        .and_then(Iterator::collect::<io::Result<Vec<_>>>)
        .at(root)?;
    entries.sort_by_key(fs::DirEntry::file_name);
    let mut files = Vec::new();
    for entry in entries {
        let path = entry.path();
        if fs::metadata(&path).at(&path)?.is_dir() {
            files.extend(walk(&path)?);
        } else {
            files.push(path);
        }
    }
    Ok(files)
}
