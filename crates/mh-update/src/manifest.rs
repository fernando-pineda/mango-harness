use std::io::ErrorKind;
use std::path::{Component, Path};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{APP, FileContext, PublicKey, SecretKey, UpdateError, hex, platform};

pub const ANY_PLATFORM: &str = "any";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub release: u64,
    pub build: String,
    pub files: Vec<BundledFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundledFile {
    pub platform: String,
    pub path: String,
    pub sha256: String,
    pub size: u64,
    pub executable: bool,
}

impl BundledFile {
    pub fn is_at(&self, path: &Path) -> Result<bool, UpdateError> {
        match std::fs::read(path) {
            Ok(bytes) => Ok(hex::encode(&Sha256::digest(&bytes)) == self.sha256),
            Err(error) => match error.kind() {
                ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::IsADirectory => {
                    Ok(false)
                }
                _ => Err(error).at(path),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Envelope {
    manifest: String,
    signature: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedManifest {
    manifest: Manifest,
    text: String,
}

impl Manifest {
    pub fn local_files(&self) -> impl Iterator<Item = &BundledFile> {
        let here = platform();
        self.files
            .iter()
            .filter(move |file| file.platform == here || file.platform == ANY_PLATFORM)
    }

    pub fn local_file(&self, path: &str) -> Result<&BundledFile, UpdateError> {
        self.local_files()
            .find(|file| file.path == path)
            .ok_or_else(|| UpdateError::Missing {
                path: path.into(),
                platform: platform(),
            })
    }

    pub fn app_files(&self) -> Result<Vec<(&BundledFile, &Path)>, UpdateError> {
        let files: Vec<_> = self
            .local_files()
            .filter_map(|file| Some((file, Path::new(&file.path).strip_prefix(APP).ok()?)))
            .collect();
        if files.is_empty() {
            return Err(UpdateError::Missing {
                path: APP.into(),
                platform: platform(),
            });
        }
        Ok(files)
    }

    fn check(&self) -> Result<(), UpdateError> {
        let build = Path::new(&self.build);
        let mut parts = build.components();
        if !matches!(
            (parts.next(), parts.next()),
            (Some(Component::Normal(_)), None)
        ) || self.build.starts_with('.')
        {
            return Err(UpdateError::Unsafe(format!("build {:?}", self.build)));
        }
        for file in &self.files {
            let mut parts = Path::new(&file.path).components().peekable();
            let inside =
                parts.peek().is_some() && parts.all(|part| matches!(part, Component::Normal(_)));
            if !inside {
                return Err(UpdateError::Unsafe(format!("path {:?}", file.path)));
            }
            if hex::decode::<32>(&file.sha256).is_none() {
                return Err(UpdateError::Unsafe(format!("checksum {:?}", file.sha256)));
            }
        }
        Ok(())
    }
}

impl SignedManifest {
    pub fn sign(manifest: Manifest, key: &SecretKey) -> Result<Self, UpdateError> {
        manifest.check()?;
        let payload = serde_json::to_string(&manifest)?;
        let envelope = Envelope {
            signature: key.sign(payload.as_bytes()),
            manifest: payload,
        };
        Ok(Self {
            manifest,
            text: serde_json::to_string(&envelope)?,
        })
    }

    pub fn verify(text: String, key: &PublicKey) -> Result<Self, UpdateError> {
        let envelope: Envelope = serde_json::from_str(&text)?;
        key.verify(envelope.manifest.as_bytes(), &envelope.signature)?;
        let manifest: Manifest = serde_json::from_str(&envelope.manifest)?;
        manifest.check()?;
        Ok(Self { manifest, text })
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(build: &str, path: &str) -> Manifest {
        Manifest {
            release: 1,
            build: build.into(),
            files: vec![BundledFile {
                platform: ANY_PLATFORM.into(),
                path: path.into(),
                sha256: "0".repeat(64),
                size: 0,
                executable: false,
            }],
        }
    }

    #[test]
    fn only_the_right_key_opens_a_bundle() {
        let key = SecretKey::generate().unwrap();
        let signed = SignedManifest::sign(manifest("b1", "bin/voxl"), &key).unwrap();
        let text = signed.text().to_string();
        assert_eq!(
            SignedManifest::verify(text.clone(), &key.public()).unwrap(),
            signed
        );
        let stranger = SecretKey::generate().unwrap().public();
        assert!(matches!(
            SignedManifest::verify(text.clone(), &stranger),
            Err(UpdateError::Signature)
        ));
        let tampered = text.replace("b1", "b2");
        assert_ne!(tampered, text);
        assert!(matches!(
            SignedManifest::verify(tampered, &key.public()),
            Err(UpdateError::Signature)
        ));
    }

    #[test]
    fn names_that_leave_the_release_folder_are_refused() {
        let key = SecretKey::generate().unwrap();
        for (build, path) in [
            ("../b1", "bin/voxl"),
            ("a/b", "bin/voxl"),
            ("", "bin/voxl"),
            (".staging", "bin/voxl"),
            ("b1", "../voxl"),
            ("b1", "/bin/voxl"),
            ("b1", ""),
        ] {
            assert!(
                matches!(
                    SignedManifest::sign(manifest(build, path), &key),
                    Err(UpdateError::Unsafe(_))
                ),
                "{build:?} {path:?}"
            );
        }
    }

    #[test]
    fn keys_survive_their_text_form() {
        let key = SecretKey::generate().unwrap();
        let copy: SecretKey = key.to_hex().parse().unwrap();
        assert_eq!(copy.public(), key.public());
        assert_eq!(
            key.public().to_string().parse::<PublicKey>().unwrap(),
            key.public()
        );
        assert!("abc".parse::<PublicKey>().is_err());
    }
}
