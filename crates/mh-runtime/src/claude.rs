use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use tokio::sync::Mutex;

use crate::git::{Env, run};
use crate::host::{find_program, path_of};
use crate::rules::version;

pub(crate) const EXECUTABLE: &str = "CLAUDE_CODE_EXECUTABLE";
pub(crate) const CUSTOM_MODEL: &str = "ANTHROPIC_CUSTOM_MODEL_OPTION";
const LIMIT: Duration = Duration::from_secs(20);

struct Shipped {
    command: Vec<String>,
    changed: SystemTime,
    version: [u64; 3],
}

#[derive(Default)]
pub(crate) struct Claude {
    shipped: Mutex<Option<Shipped>>,
}

impl Claude {
    pub(crate) async fn installed(
        &self,
        command: &[String],
        cwd: &Path,
        env: Env<'_>,
    ) -> Option<PathBuf> {
        let newer = tokio::time::timeout(LIMIT, self.newer(command, cwd, env)).await;
        newer.unwrap_or_else(|_| {
            tracing::warn!("a Claude CLI did not tell its version");
            None
        })
    }

    async fn newer(&self, command: &[String], cwd: &Path, env: Env<'_>) -> Option<PathBuf> {
        let chosen = env.iter().rfind(|(key, _)| key == EXECUTABLE);
        if chosen.is_some_and(|(_, value)| !value.is_empty()) {
            return None;
        }
        let program = find_program("claude", path_of(env)).filter(|file| is_native(file))?;
        let installed = ask(&program.display().to_string(), &["--version"], cwd, env).await?;
        let shipped = self.shipped(command, cwd, env).await?;
        if installed < shipped {
            tracing::info!(?installed, ?shipped, "the installed Claude CLI is older");
            return None;
        }
        Some(program)
    }

    async fn shipped(&self, command: &[String], cwd: &Path, env: Env<'_>) -> Option<[u64; 3]> {
        let (program, args) = command.split_first()?;
        let changed = std::fs::metadata(program).and_then(|file| file.modified());
        let changed = changed.ok()?;
        let mut known = self.shipped.lock().await;
        if let Some(known) = &*known
            && known.command == command
            && known.changed == changed
        {
            return Some(known.version);
        }
        let args = args.iter().map(String::as_str);
        let args: Vec<_> = args.chain(["--cli", "--version"]).collect();
        let version = ask(program, &args, cwd, env).await?;
        *known = Some(Shipped {
            command: command.to_vec(),
            changed,
            version,
        });
        Some(version)
    }
}

fn is_native(program: &Path) -> bool {
    let mut start = [0; 2];
    let read = File::open(program).and_then(|mut file| file.read_exact(&mut start));
    read.is_ok() && start != *b"#!"
}

async fn ask(program: &str, args: &[&str], cwd: &Path, env: Env<'_>) -> Option<[u64; 3]> {
    let answer = run(program, args, cwd, env, LIMIT).await;
    let found = answer
        .as_deref()
        .ok()
        .and_then(|text| version(text.split_whitespace().next()?));
    if found.is_none() {
        tracing::warn!(?answer, program, "cannot read the version of a Claude CLI");
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_shipped_version_is_read_again_only_after_an_update() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("claude-agent-acp");
        let script = r#"printf '#!/bin/sh\n[ "$*" = "a --cli --version" ] && cat "${0%%/*}/version"\n' > "$0" && chmod +x "$0""#;
        let made = std::process::Command::new("sh")
            .args(["-c", script])
            .arg(&program)
            .status();
        assert!(made.unwrap().success());
        let install = |version: &str, at: u64| {
            std::fs::write(dir.path().join("version"), version).unwrap();
            let changed = SystemTime::UNIX_EPOCH + Duration::from_secs(at);
            File::open(&program).unwrap().set_modified(changed).unwrap();
        };
        let claude = Claude::default();
        let command = [program.display().to_string(), "a".to_owned()];
        let env = [("PATH".to_owned(), "/usr/bin:/bin".to_owned())];
        let mut seen = Vec::new();
        for (version, at) in [
            ("broken", 1),
            ("2.1.353 (Claude Code)", 1),
            ("2.1.360 (Claude Code)", 1),
            ("2.1.361 (Claude Code)", 2),
        ] {
            install(version, at);
            seen.push(claude.shipped(&command, dir.path(), &env).await);
        }
        assert_eq!(
            seen,
            [
                None,
                Some([2, 1, 353]),
                Some([2, 1, 353]),
                Some([2, 1, 361])
            ]
        );
    }
}
