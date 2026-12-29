use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use chrono::DateTime;
use mh_protocol::UnixMs;
use mh_protocol::agents::{DiffLine, FileDiff, LineKind, PullRequest};
use serde::Deserialize;
use tokio::process::Command;

const FETCH_LIMIT: Duration = Duration::from_secs(20);
const COMMAND_LIMIT: Duration = Duration::from_secs(60);
const MAX_LINES_PER_FILE: usize = 400;
const MAX_TOTAL_LINES: usize = 4_000;
const MAX_DIFF_BYTES: usize = 512 * 1024;
const CHECKS_APPEAR_MS: i64 = 10 * 60 * 1000;
const DIFF: [&str; 5] = [
    "-c",
    "core.quotePath=false",
    "diff",
    "--no-color",
    "--no-ext-diff",
];

pub(crate) type Env<'a> = &'a [(String, String)];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Worktree {
    pub path: PathBuf,
    pub base: String,
    pub upstream: Option<String>,
}

pub(crate) async fn run(
    program: &str,
    args: &[&str],
    cwd: &Path,
    env: Env<'_>,
    limit: Duration,
) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(env.iter().cloned())
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(limit, output)
        .await
        .map_err(|_| format!("{program} did not answer"))?
        .map_err(|error| format!("{program}: {error}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

async fn git(args: &[&str], cwd: &Path, env: Env<'_>) -> Result<String, String> {
    run("git", args, cwd, env, COMMAND_LIMIT).await
}

pub(crate) async fn is_repository(repo: &Path, env: Env<'_>) -> bool {
    git(&["rev-parse", "--git-dir"], repo, env).await.is_ok()
}

pub(crate) async fn has_no_commits(repo: &Path, env: Env<'_>) -> bool {
    let found = git(&["rev-list", "--all", "--max-count=1"], repo, env).await;
    found.is_ok_and(|commit| commit.is_empty())
}

pub(crate) async fn in_place(repo: &Path, env: Env<'_>) -> Result<Worktree, String> {
    let found = with_all_staged(&["write-tree"], repo, env).await?;
    Ok(Worktree {
        path: repo.to_owned(),
        base: found.trim().to_owned(),
        upstream: None,
    })
}

pub(crate) async fn add_worktree(
    repo: &Path,
    path: &Path,
    branch: &str,
    env: Env<'_>,
) -> Result<Worktree, String> {
    let remote_head = git(
        &[
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ],
        repo,
        env,
    )
    .await;
    let upstream = remote_head.ok().map(|head| head.trim().to_owned());
    if let Some(name) = upstream
        .as_ref()
        .and_then(|head| head.strip_prefix("origin/"))
    {
        let fetch = ["fetch", "--quiet", "origin", name];
        if let Err(error) = run("git", &fetch, repo, env, FETCH_LIMIT).await {
            tracing::warn!(%error, repo = %repo.display(), "the worktree starts from the last fetched commit");
        }
    }
    let start = upstream.as_deref().unwrap_or("HEAD");
    let base = git(
        &["rev-parse", "--verify", &format!("{start}^{{commit}}")],
        repo,
        env,
    )
    .await?
    .trim()
    .to_owned();
    let shown = path.display().to_string();
    let leftover = ["worktree", "remove", "--force", "--force", &shown];
    if git(&leftover, repo, env).await.is_err() && path.exists() {
        std::fs::remove_dir_all(path).map_err(|error| error.to_string())?;
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    git(
        &[
            "worktree",
            "add",
            "--quiet",
            "--no-track",
            "-B",
            branch,
            &shown,
            &base,
        ],
        repo,
        env,
    )
    .await?;
    Ok(Worktree {
        path: path.to_owned(),
        base,
        upstream,
    })
}

pub(crate) async fn remove_worktree(repo: &Path, path: &Path, env: Env<'_>) -> Result<(), String> {
    git(
        &["worktree", "remove", &path.display().to_string()],
        repo,
        env,
    )
    .await
    .map(drop)
}

pub(crate) async fn fork_point(
    worktree: &Path,
    upstream: Option<&str>,
    start: &str,
    env: Env<'_>,
) -> String {
    let Some(upstream) = upstream else {
        return start.to_owned();
    };
    match git(&["merge-base", "HEAD", upstream], worktree, env).await {
        Ok(commit) => commit.trim().to_owned(),
        Err(error) => {
            tracing::warn!(%error, upstream, "a diff starts from the first commit of the worktree");
            start.to_owned()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ParsedDiff {
    pub files: Vec<FileDiff>,
    pub truncated: bool,
}

pub(crate) async fn committed(
    worktree: &Path,
    base: &str,
    env: Env<'_>,
) -> Result<ParsedDiff, String> {
    let mut args = DIFF.to_vec();
    args.extend([base, "HEAD", "--"]);
    git(&args, worktree, env)
        .await
        .map(|text| parse_diff(&text))
}

pub(crate) async fn diff(
    worktree: &Path,
    base: &str,
    paths: &[String],
    env: Env<'_>,
) -> Result<ParsedDiff, String> {
    let mut args = DIFF.to_vec();
    args.extend(["--cached", base, "--"]);
    args.extend(paths.iter().map(String::as_str));
    let text = with_all_staged(&args, worktree, env).await?;
    Ok(parse_diff(&text))
}

async fn with_all_staged(args: &[&str], worktree: &Path, env: Env<'_>) -> Result<String, String> {
    let index = git(&["rev-parse", "--git-path", "index"], worktree, env).await?;
    let index = worktree.join(index.trim());
    let staged = index.with_extension(format!("mh-{}", crate::random()));
    unless_missing(std::fs::copy(&index, &staged).map(drop))?;
    let mut scratch = env.to_vec();
    scratch.push(("GIT_INDEX_FILE".to_owned(), staged.display().to_string()));
    let result = async {
        git(&["add", "--all"], worktree, &scratch).await?;
        git(args, worktree, &scratch).await
    }
    .await;
    unless_missing(std::fs::remove_file(&staged))?;
    result
}

fn unless_missing(done: std::io::Result<()>) -> Result<(), String> {
    match done {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error.to_string()),
        _ => Ok(()),
    }
}

pub(crate) fn parse_diff(text: &str) -> ParsedDiff {
    let mut files: Vec<FileDiff> = Vec::new();
    let mut total_lines = 0usize;
    let mut total_bytes = 0usize;
    let mut truncated = false;
    let (mut old, mut new) = (0, 0);
    let mut in_hunk = false;
    for line in text.lines() {
        if let Some(names) = line.strip_prefix("diff --git ") {
            in_hunk = false;
            let path = names.rsplit_once(" b/").map_or(names, |(_, path)| path);
            files.push(FileDiff {
                path: path.trim_end_matches('"').to_owned(),
                additions: 0,
                deletions: 0,
                lines: Vec::new(),
            });
            continue;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        if let Some(starts) = hunk(line) {
            (old, new) = starts;
            in_hunk = true;
            truncated |= !push(
                file,
                &mut total_lines,
                &mut total_bytes,
                LineKind::Hunk,
                None,
                None,
                line,
            );
            continue;
        }
        if !in_hunk {
            continue;
        }
        let (kind, rest) = match line.split_at_checked(1) {
            Some(("+", rest)) => (LineKind::Add, rest),
            Some(("-", rest)) => (LineKind::Del, rest),
            Some((" ", rest)) => (LineKind::Context, rest),
            _ => continue,
        };
        let (old_no, new_no) = match kind {
            LineKind::Add => (None, Some(new)),
            LineKind::Del => (Some(old), None),
            _ => (Some(old), Some(new)),
        };
        old += u32::from(old_no.is_some());
        new += u32::from(new_no.is_some());
        file.additions += u32::from(kind == LineKind::Add);
        file.deletions += u32::from(kind == LineKind::Del);
        truncated |= !push(
            file,
            &mut total_lines,
            &mut total_bytes,
            kind,
            old_no,
            new_no,
            rest,
        );
    }
    ParsedDiff { files, truncated }
}

fn push(
    file: &mut FileDiff,
    total_lines: &mut usize,
    total_bytes: &mut usize,
    kind: LineKind,
    old: Option<u32>,
    new: Option<u32>,
    text: &str,
) -> bool {
    let line_bytes = text.len() + 32;
    if file.lines.len() < MAX_LINES_PER_FILE
        && *total_lines < MAX_TOTAL_LINES
        && total_bytes.saturating_add(line_bytes) <= MAX_DIFF_BYTES
    {
        file.lines.push(DiffLine {
            kind,
            old_no: old,
            new_no: new,
            text: text.to_owned(),
        });
        *total_lines += 1;
        *total_bytes += line_bytes;
        true
    } else {
        false
    }
}

fn hunk(line: &str) -> Option<(u32, u32)> {
    let ranges = line.strip_prefix("@@ -")?;
    let (old, rest) = ranges.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    let start = |range: &str| range.split(',').next().and_then(|n| n.parse().ok());
    Some((start(old)?, start(new)?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GhPullRequest {
    number: u32,
    title: String,
    url: String,
    head_ref_name: String,
    base_ref_name: String,
    additions: u32,
    deletions: u32,
    mergeable: String,
    updated_at: String,
    status_check_rollup: Vec<GhCheck>,
}

#[derive(Deserialize)]
struct GhCheck {
    #[serde(default)]
    conclusion: Option<String>,
    #[serde(default)]
    state: Option<String>,
}

impl GhCheck {
    fn result(&self) -> &str {
        self.conclusion
            .as_deref()
            .or(self.state.as_deref())
            .unwrap_or("")
    }
}

const PR_FIELDS: &str = "number,title,url,headRefName,baseRefName,additions,deletions,mergeable,updatedAt,statusCheckRollup";

pub(crate) async fn pull_request(
    worktree: &Path,
    env: Env<'_>,
) -> Result<Option<(PullRequest, bool)>, String> {
    let reply = run(
        "gh",
        &["pr", "view", "--json", PR_FIELDS],
        worktree,
        env,
        COMMAND_LIMIT,
    )
    .await;
    match reply {
        Ok(text) => parse_pull_request(&text, crate::now_ms()).map(Some),
        Err(error) if error.contains("no pull requests found") => Ok(None),
        Err(error) if error.contains("no git remotes found") => Ok(None),
        Err(error) => Err(error),
    }
}

fn parse_pull_request(text: &str, now: UnixMs) -> Result<(PullRequest, bool), String> {
    let pr: GhPullRequest = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let checks = &pr.status_check_rollup;
    let passed = |check: &&GhCheck| matches!(check.result(), "SUCCESS" | "NEUTRAL" | "SKIPPED");
    let updated_at = DateTime::parse_from_rfc3339(&pr.updated_at)
        .map_err(|error| error.to_string())?
        .timestamp_millis();
    let running = |check: &GhCheck| matches!(check.result(), "" | "PENDING" | "EXPECTED");
    let pending = if checks.is_empty() {
        now - updated_at < CHECKS_APPEAR_MS
    } else {
        checks.iter().any(running)
    };
    Ok((
        PullRequest {
            number: pr.number,
            title: pr.title,
            url: pr.url,
            branch: pr.head_ref_name,
            base: pr.base_ref_name,
            additions: pr.additions,
            deletions: pr.deletions,
            checks_passed: checks.iter().filter(passed).count() as u32,
            checks_total: checks.len() as u32,
            mergeable: match pr.mergeable.as_str() {
                "MERGEABLE" => Some(true),
                "CONFLICTING" => Some(false),
                _ => None,
            },
            updated_at,
            files: Vec::new(),
            diff_omitted: false,
        },
        pending,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const UPDATED: UnixMs = 1_797_883_200_000;
    const PATCH: &str = "diff --git a/src/a.ts b/src/a.ts
index 1..2 100644
--- a/src/a.ts
+++ b/src/a.ts
@@ -43,3 +43,4 @@ fn x
-old one
+new one
+--- not a header
 kept
@@ -90 +91 @@
-gone
+back
\\ No newline at end of file
diff --git a/db/new.sql b/db/new.sql
new file mode 100644
--- /dev/null
+++ b/db/new.sql
@@ -0,0 +1,1 @@
+create table t ();
diff --git a/logo.png b/logo.png
Binary files a/logo.png and b/logo.png differ
";

    #[test]
    fn a_diff_keeps_files_counts_and_both_line_numbers() {
        let parsed = parse_diff(PATCH);
        assert!(!parsed.truncated);
        let files = parsed.files;
        let shown: Vec<_> = files
            .iter()
            .map(|f| (f.path.as_str(), f.additions, f.deletions))
            .collect();
        assert_eq!(
            shown,
            [("src/a.ts", 3, 2), ("db/new.sql", 1, 0), ("logo.png", 0, 0)]
        );
        let lines: Vec<_> = files[0]
            .lines
            .iter()
            .map(|l| (l.kind, l.old_no, l.new_no, l.text.as_str()))
            .collect();
        assert_eq!(
            lines[..5],
            [
                (LineKind::Hunk, None, None, "@@ -43,3 +43,4 @@ fn x"),
                (LineKind::Del, Some(43), None, "old one"),
                (LineKind::Add, None, Some(43), "new one"),
                (LineKind::Add, None, Some(44), "--- not a header"),
                (LineKind::Context, Some(44), Some(45), "kept"),
            ]
        );
        assert_eq!(lines[6], (LineKind::Del, Some(90), None, "gone"));
    }

    #[test]
    fn a_large_diff_caps_total_stored_lines_while_keeping_all_file_counts() {
        let mut raw = String::new();
        for idx in 0..30 {
            raw.push_str(&format!(
                "diff --git a/f{idx}.txt b/f{idx}.txt\n--- a/f{idx}.txt\n+++ b/f{idx}.txt\n@@ -1,50 +1,150 @@\n"
            ));
            for line in 0..50 {
                raw.push_str(&format!("-old {idx}-{line}\n"));
            }
            for line in 0..150 {
                raw.push_str(&format!("+new {idx}-{line}\n"));
            }
        }
        let parsed = parse_diff(&raw);
        assert!(parsed.truncated);
        let files = parsed.files;
        assert_eq!(files.len(), 30);
        assert!(
            files
                .iter()
                .all(|f| f.additions == 150 && f.deletions == 50)
        );
        let stored_lines: usize = files.iter().map(|f| f.lines.len()).sum();
        assert_eq!(stored_lines, MAX_TOTAL_LINES);
        assert_eq!(files[0].lines.len(), 201);
        assert_eq!(files[19].lines.len(), 181);
        assert!(files[20].lines.is_empty());
        assert!(files.last().unwrap().lines.is_empty());
    }

    fn pr(checks: &str, now: UnixMs) -> (PullRequest, bool) {
        parse_pull_request(&format!(
            r#"{{"number":219,"title":"Webhook","url":"u","headRefName":"fix/w","baseRefName":"main",
            "additions":84,"deletions":31,"mergeable":"MERGEABLE","updatedAt":"2026-12-21T20:00:00Z",
            "statusCheckRollup":{checks}}}"#
        ), now)
        .unwrap()
    }

    #[test]
    fn checks_count_runs_and_statuses_and_report_what_is_pending() {
        let (done, pending) = pr(
            r#"[{"conclusion":"SUCCESS"},{"conclusion":"SKIPPED"},{"state":"SUCCESS"},{"conclusion":"FAILURE"}]"#,
            UPDATED,
        );
        assert_eq!(
            (done.checks_passed, done.checks_total, pending),
            (3, 4, false)
        );
        assert_eq!(done.mergeable, Some(true));
        assert_eq!(done.updated_at, UPDATED);
        let (running, pending) = pr(r#"[{"conclusion":"","status":"IN_PROGRESS"}]"#, UPDATED);
        assert_eq!((running.checks_passed, pending), (0, true));
        assert!(pr("[]", UPDATED + 1000).1);
        assert!(!pr("[]", UPDATED + CHECKS_APPEAR_MS).1);
    }

    #[tokio::test]
    async fn a_rebased_branch_shows_only_its_own_changes() {
        let dir = tempfile::tempdir().unwrap();
        let env: Vec<_> = std::env::vars().collect();
        let env = env.as_slice();
        let (repo, tree) = (dir.path().join("repo"), dir.path().join("tree"));
        std::fs::create_dir(&repo).unwrap();
        let commit = async |cwd: &Path, file: &str| {
            std::fs::write(cwd.join(file), "x\n").unwrap();
            git(&["add", "."], cwd, env).await.unwrap();
            let who = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
            let args = [&who[..], &["commit", "--quiet", "-m", file]].concat();
            git(&args, cwd, env).await.unwrap();
        };
        git(&["init", "--quiet", "-b", "main"], &repo, env)
            .await
            .unwrap();
        commit(&repo, "first.md").await;
        for args in [
            &["update-ref", "refs/remotes/origin/main", "HEAD"][..],
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/main",
            ],
        ] {
            git(args, &repo, env).await.unwrap();
        }
        let made = add_worktree(&repo, &tree, "work/x", env).await.unwrap();
        assert_eq!(made.upstream.as_deref(), Some("origin/main"));
        commit(&repo, "upstream.md").await;
        let main = ["update-ref", "refs/remotes/origin/main", "main"];
        git(&main, &repo, env).await.unwrap();
        git(&["reset", "--quiet", "--hard", "main"], &tree, env)
            .await
            .unwrap();
        commit(&tree, "diseño.md").await;
        std::fs::write(tree.join("draft.md"), "x\n").unwrap();

        let base = fork_point(&tree, made.upstream.as_deref(), &made.base, env).await;
        let paths =
            |parsed: ParsedDiff| parsed.files.into_iter().map(|f| f.path).collect::<Vec<_>>();
        assert_eq!(
            paths(committed(&tree, &base, env).await.unwrap()),
            ["diseño.md"]
        );
        assert_eq!(
            paths(diff(&tree, &base, &[], env).await.unwrap()),
            ["diseño.md", "draft.md"]
        );
    }

    #[tokio::test]
    async fn a_half_made_worktree_is_made_again_and_the_owners_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let env: Vec<_> = std::env::vars().collect();
        let (repo, tree) = (dir.path().join("repo"), dir.path().join("tree"));
        std::fs::create_dir(&repo).unwrap();
        for args in [
            &["init", "--quiet"][..],
            &[
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@example.com",
                "commit",
                "--quiet",
                "--allow-empty",
                "-m",
                "first",
            ],
        ] {
            git(args, &repo, &env).await.unwrap();
        }
        let (own, moved) = (dir.path().join("own"), dir.path().join("moved"));
        let path = own.display().to_string();
        let add = ["worktree", "add", "--quiet", "--detach", &path];
        git(&add, &repo, &env).await.unwrap();
        std::fs::rename(&own, &moved).unwrap();
        for _ in 0..2 {
            let made = add_worktree(&repo, &tree, "work/x", &env).await.unwrap();
            assert!(made.path.join(".git").is_file());
            assert_eq!(made.upstream, None);
            let path = tree.display().to_string();
            let lock = ["worktree", "lock", "--reason", "initializing", &path];
            git(&lock, &repo, &env).await.unwrap();
        }
        std::fs::rename(&moved, &own).unwrap();
        git(&["status"], &own, &env).await.unwrap();
    }
}
