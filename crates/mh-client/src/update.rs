use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use mh_update::{PublicKey, Source, UpdateError};

use crate::Endpoint;

const UPDATED_TO: &str = "MANGO_HARNESS_UPDATED_TO";

#[derive(Clone, Debug)]
pub struct Updater {
    pub key: PublicKey,
    pub exe: PathBuf,
    pub relaunch: fn(&Path, &str) -> io::Error,
}

impl Updater {
    pub fn for_this_program(key: PublicKey) -> io::Result<Self> {
        Ok(Self {
            key,
            exe: mh_update::launch_path(std::env::current_exe()?),
            relaunch,
        })
    }

    pub fn install(&self, endpoint: &Endpoint, build: &str) -> Result<(), UpdateError> {
        let source = Source::Http {
            url: endpoint.url("/v1/update"),
            token: Some(endpoint.token.clone()),
        };
        let signed = source.manifest(&self.key)?;
        let manifest = signed.manifest();
        if manifest.build != build {
            return Err(UpdateError::WrongBuild {
                offered: manifest.build.clone(),
                expected: build.into(),
            });
        }
        let program = self.exe.file_name().unwrap_or_default().to_string_lossy();
        let file = manifest.local_file(&format!("bin/{program}"))?;
        if file.is_at(&self.exe)? {
            return Ok(());
        }
        mh_update::replace(&source, file, &self.exe)
    }
}

pub(crate) fn was_updated_to(build: &str) -> bool {
    std::env::var(UPDATED_TO).is_ok_and(|updated| updated == build)
}

fn relaunch(exe: &Path, build: &str) -> io::Error {
    Command::new(exe)
        .args(std::env::args_os().skip(1))
        .env(UPDATED_TO, build)
        .exec()
}
