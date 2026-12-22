use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use mh_update::{PublicKey, Source, UpdateError};

use crate::Endpoint;

const UPDATED_TO: &str = "MANGO_HARNESS_UPDATED_TO";
const OPEN_INACTIVE: &str = "RUNE_OPEN_INACTIVE";
const OPEN_AFTER_EXIT: &str = r#"
while kill -0 "$1" 2>/dev/null; do sleep 0.05; done
shift
exec /usr/bin/open -n "$@"
"#;

#[derive(Clone, Debug)]
pub struct Updater {
    pub key: PublicKey,
    pub exe: PathBuf,
    pub relaunch: fn(&Path, &str, bool) -> io::Error,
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
        if let Some(app) = mh_update::app_folder(&self.exe) {
            return mh_update::replace_app(&source, manifest, app);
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

fn relaunch(exe: &Path, build: &str, in_use: bool) -> io::Error {
    let mut restart = restart(exe, build, in_use);
    if mh_update::app_folder(exe).is_none() {
        return restart.exec();
    }
    let opened = restart
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
    match opened {
        Ok(_) => std::process::exit(0),
        Err(error) => error,
    }
}

fn restart(exe: &Path, build: &str, in_use: bool) -> Command {
    let mut vars = vec![(UPDATED_TO, build)];
    if !in_use {
        vars.push((OPEN_INACTIVE, "1"));
    }
    let mut command = match mh_update::app_folder(exe) {
        None => Command::new(exe),
        Some(app) => {
            let mut open = Command::new("/bin/sh");
            open.args(["-c", OPEN_AFTER_EXIT, "mango-harness"])
                .arg(std::process::id().to_string());
            for (name, value) in &vars {
                open.arg("--env").arg(format!("{name}={value}"));
            }
            if !in_use {
                open.arg("-g");
            }
            open.arg(app).arg("--args");
            open
        }
    };
    command
        .args(std::env::args_os().skip(1))
        .env_remove(OPEN_INACTIVE)
        .envs(vars);
    command
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    #[test]
    fn a_restart_stays_behind_unless_the_window_was_in_use() {
        let app = "/Applications/Mango Harness.app";
        let inside = format!("{app}/Contents/MacOS/mango-harness");
        for (exe, in_use) in [
            ("/opt/mango-harness", false),
            ("/opt/mango-harness", true),
            (&inside, false),
            (&inside, true),
        ] {
            let command = restart(Path::new(exe), "b2", in_use);
            let var = |name: &str| command.get_envs().find(|(key, _)| *key == name).unwrap().1;
            assert_eq!(var(UPDATED_TO), Some(OsStr::new("b2")));
            assert_eq!(var(OPEN_INACTIVE), (!in_use).then_some(OsStr::new("1")));

            let is_app = command.get_program() == "/bin/sh";
            assert_eq!(is_app, exe == inside);
            if is_app {
                let args: Vec<_> = command.get_args().map(|a| a.to_string_lossy()).collect();
                let end = args.iter().position(|arg| arg == "--args").unwrap();
                let mut expected = vec!["--env", "MANGO_HARNESS_UPDATED_TO=b2"];
                if !in_use {
                    expected.extend(["--env", "RUNE_OPEN_INACTIVE=1", "-g"]);
                }
                expected.push(app);
                assert_eq!(args[4..end], expected);
            }
        }
    }
}
