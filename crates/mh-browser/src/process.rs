use std::os::fd::OwnedFd;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader, Lines};
use tokio::net::UnixStream;
use tokio::process::{Child, Command};
use tokio::sync::watch;

use crate::error::{Error, Result};

const STARTING: Duration = Duration::from_secs(20);
const STOPPING: Duration = Duration::from_secs(8);

const BROWSER_GUARD: &str = r#"
lock=$1; shift
exec 9>"$lock"
flock 9
setsid "$@" </dev/null 3<&1 4>&1 >/dev/null 9>&- & child=$!
exec >/dev/null 2>&1
read -r order
[ "$order" = closing ] || kill "$child"
tries=250
while kill -s 0 -- "-$child" && [ "$tries" -gt 0 ]; do
  tries=$((tries - 1))
  sleep 0.02
done
kill -s KILL -- "-$child"
"#;

const DISPLAY_GUARD: &str = r#"
lock=$1; shift
"$@" </dev/null 2>&1 & child=$!
exec >/dev/null 2>&1
read -r _
flock -w 6 "$lock" true
kill "$child"
wait "$child"
"#;

const VOXL_GUARD: &str = r#"
"$@" </dev/null & child=$!
exec >/dev/null 2>&1
read -r _
kill "$child"
wait "$child"
"#;

pub fn browser(program: &Path, lock: &Path) -> Command {
    guard(BROWSER_GUARD, &[lock, program])
}

pub fn display(program: &Path, lock: &Path) -> Command {
    guard(DISPLAY_GUARD, &[lock, program])
}

pub fn voxl(program: &Path) -> Command {
    guard(VOXL_GUARD, &[program])
}

fn guard(script: &str, arguments: &[&Path]) -> Command {
    let mut command = Command::new("sh");
    command.args(["-c", script, "guard"]).args(arguments);
    command
}

#[derive(Clone, Copy)]
pub enum Output {
    Stdout,
    Stderr,
}

pub struct Process {
    child: Child,
    output: watch::Receiver<String>,
}

impl Process {
    pub fn talk(command: &mut Command) -> Result<(Self, UnixStream)> {
        let (ours, theirs) = std::os::unix::net::UnixStream::pair()?;
        ours.set_nonblocking(true)?;
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(OwnedFd::from(theirs))
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()?;
        let stderr = child.stderr.take().expect("it was just piped");
        let output = listen(BufReader::new(stderr).lines());
        Ok((Self { child, output }, UnixStream::from_std(ours)?))
    }

    pub async fn start<T>(
        name: &'static str,
        command: &mut Command,
        output: Output,
        ready: impl FnMut(&str) -> Option<T>,
    ) -> Result<(Self, T)> {
        command.stdin(Stdio::piped()).process_group(0);
        match output {
            Output::Stdout => command.stdout(Stdio::piped()).stderr(Stdio::null()),
            Output::Stderr => command.stdout(Stdio::null()).stderr(Stdio::piped()),
        };
        let mut child = command.spawn()?;
        let found = match (child.stdout.take(), child.stderr.take()) {
            (Some(stdout), _) => scan(stdout, ready).await,
            (_, Some(stderr)) => scan(stderr, ready).await,
            (None, None) => None,
        };
        match found {
            Some(Ok((value, output))) => Ok((Self { child, output }, value)),
            Some(Err(last)) => Err(Error::Start(name, last)),
            None => Err(Error::Start(name, "no output".into())),
        }
    }

    pub fn ended(&self) -> impl Future<Output = ()> + use<> {
        let mut output = self.output.clone();
        async move { while output.changed().await.is_ok() {} }
    }

    pub async fn last_words(self) -> String {
        let (output, ended) = (self.output.clone(), self.ended());
        self.finish().await;
        let _ = tokio::time::timeout(STOPPING, ended).await;
        output.borrow().clone()
    }

    pub async fn finish(mut self) {
        drop(self.child.stdin.take());
        if tokio::time::timeout(STOPPING, self.child.wait())
            .await
            .is_err()
        {
            tracing::warn!("a browser process outlived its stop signal");
        }
    }

    pub async fn finish_closing(mut self) {
        if let Some(stdin) = &mut self.child.stdin
            && let Err(error) = stdin.write_all(b"closing\n").await
        {
            tracing::warn!(%error, "a browser process ended before its guard");
        }
        self.finish().await;
    }
}

fn listen(
    mut lines: Lines<BufReader<impl AsyncRead + Unpin + Send + 'static>>,
) -> watch::Receiver<String> {
    let (said, output) = watch::channel(String::new());
    tokio::spawn(async move {
        while let Ok(Some(line)) = lines.next_line().await {
            said.send_replace(line);
        }
    });
    output
}

async fn scan<T>(
    output: impl AsyncRead + Unpin + Send + 'static,
    mut ready: impl FnMut(&str) -> Option<T>,
) -> Option<Result<(T, watch::Receiver<String>), String>> {
    let mut lines = BufReader::new(output).lines();
    let mut last = None;
    let search = async {
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(value) = ready(&line) {
                return Some(value);
            }
            last = Some(line);
        }
        None
    };
    if let Ok(Some(value)) = tokio::time::timeout(STARTING, search).await {
        return Some(Ok((value, listen(lines))));
    }
    last.map(Err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    fn shell(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    #[tokio::test]
    async fn start_returns_what_the_ready_line_says() {
        let (process, port) = Process::start(
            "server",
            &mut shell("echo booting; echo port 81; read -r _"),
            Output::Stdout,
            |line| line.strip_prefix("port ")?.parse::<u16>().ok(),
        )
        .await
        .unwrap();
        assert_eq!(port, 81);
        process.finish().await;
    }

    #[tokio::test]
    async fn start_reports_the_last_line_of_a_program_that_gives_up() {
        let error = Process::start(
            "server",
            &mut shell("echo one >&2; echo 'no display' >&2"),
            Output::Stderr,
            |_| None::<()>,
        )
        .await
        .err()
        .unwrap();
        assert_eq!(error.to_string(), "server did not start: no display");
    }

    #[tokio::test]
    async fn a_program_that_dies_is_noticed() {
        let (process, ()) = Process::start(
            "server",
            &mut shell("echo up; read -r _"),
            Output::Stdout,
            |line| (line == "up").then_some(()),
        )
        .await
        .unwrap();
        let mut ended = std::pin::pin!(process.ended());
        tokio::select! {
            biased;
            () = &mut ended => unreachable!("it still runs"),
            () = std::future::ready(()) => {}
        }
        process.finish().await;
        ended.await;
    }

    #[tokio::test]
    async fn a_browser_that_never_starts_is_reported_at_once() {
        let lock = std::env::temp_dir().join(format!("mh-early-{}", std::process::id()));
        let (browser, mut messages) =
            Process::talk(browser(Path::new("sh"), &lock).args(["-c", "echo 'no display' >&2"]))
                .unwrap();
        assert_eq!(messages.read_to_end(&mut Vec::new()).await.unwrap(), 0);
        assert_eq!(browser.last_words().await, "no display");
        std::fs::remove_file(lock).unwrap();
    }

    #[tokio::test]
    async fn the_browser_reads_and_writes_its_messages_on_the_pipe() {
        let lock = std::env::temp_dir().join(format!("mh-pipe-{}", std::process::id()));
        let (browser, mut messages) = Process::talk(
            browser(Path::new("sh"), &lock)
                .args(["-c", "read -r line <&3; echo \"got $line\" >&4"]),
        )
        .unwrap();
        messages.write_all(b"hello\n").await.unwrap();
        let mut answer = String::new();
        messages.read_to_string(&mut answer).await.unwrap();
        assert_eq!(answer, "got hello\n");
        browser.finish().await;
        std::fs::remove_file(lock).unwrap();
    }

    #[tokio::test]
    async fn the_browser_is_gone_only_when_its_last_process_has_saved() {
        let dir = std::env::temp_dir().join(format!("mh-saver-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("log");
        let script = format!(
            "main=$$; (while kill -0 $main; do sleep 0.01; done; echo saved > {}) & echo up >&2; wait",
            log.display()
        );
        let (browser, ()) = Process::start(
            "browser",
            browser(Path::new("sh"), &dir.join("lock")).args(["-c", &script]),
            Output::Stderr,
            |line| (line == "up").then_some(()),
        )
        .await
        .unwrap();
        browser.finish().await;
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "saved\n");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn a_browser_that_is_closing_gets_no_signal() {
        let dir = std::env::temp_dir().join(format!("mh-closing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (go, log) = (dir.join("go"), dir.join("log"));
        let script = format!(
            "echo up >&2; while [ ! -e {} ]; do sleep 0.01; done; echo saved > {}",
            go.display(),
            log.display()
        );
        let (browser, ()) = Process::start(
            "browser",
            browser(Path::new("sh"), &dir.join("lock")).args(["-c", &script]),
            Output::Stderr,
            |line| (line == "up").then_some(()),
        )
        .await
        .unwrap();
        let close = async { std::fs::write(&go, "").unwrap() };
        tokio::join!(browser.finish_closing(), close);
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "saved\n");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn the_display_outlives_the_browser_when_both_are_released() {
        let dir = std::env::temp_dir().join(format!("mh-guard-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (lock, log) = (dir.join("lock"), dir.join("log"));
        let child = |name: &str| {
            format!(
                "trap 'echo {name} >> {}; exit' TERM; echo up >&2; while :; do sleep 0.01; done",
                log.display()
            )
        };
        let sh = Path::new("sh");
        let up = |line: &str| (line == "up").then_some(());
        let (x, ()) = Process::start(
            "display",
            display(sh, &lock).args(["-c", &child("display")]),
            Output::Stdout,
            up,
        )
        .await
        .unwrap();
        let (chrome, ()) = Process::start(
            "browser",
            browser(sh, &lock).args(["-c", &child("browser")]),
            Output::Stderr,
            up,
        )
        .await
        .unwrap();
        tokio::join!(x.finish(), chrome.finish());
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "browser\ndisplay\n");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
