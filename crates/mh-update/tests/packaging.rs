use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const PACKAGING: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging");

const SSH: &str = r#"#!/bin/sh
shift
command=$(printf '%s' "$*" | sed 's/--no-mac-metadata//')
case "$FAILS:$command" in
  fetch:*"/stage ."*) sh -c "$command" | head -c 700; exit 255 ;;
  *) exec sh -c "$command" ;;
esac
"#;

const NOMAC: &str = r#"#!/bin/sh
state="$NOMAC_STATE"
case "$1" in
  status)
    if [ -f "$state" ]; then
      printf '{"session":{"state":"%s"}}\n' "$(cat "$state")"
      exit 0
    fi
    exit 1
    ;;
  start)
    if [ "${NOMAC_PROVISION_ONCE:-0}" = 1 ] && [ ! -f "$state" ]; then
      printf 'provisioning' > "$state"
      echo "started" >> "$NOMAC_LOG"
    else
      printf 'ready' > "$state"
      if ! grep -q '^started$' "$NOMAC_LOG" 2>/dev/null || [ "$(tail -n 1 "$NOMAC_LOG" 2>/dev/null)" = stopped ]; then
        echo "started" >> "$NOMAC_LOG"
      fi
    fi
    ;;
  stop)
    rm -f "$state"
    echo "stopped" >> "$NOMAC_LOG"
    ;;
  ssh)
    shift
    [ "${1:-}" = "--" ] && shift
    command=$(printf '%s' "$*" | sed 's/--no-mac-metadata//')
    case "$FAILS:$command" in
      fetch:*"/stage ."*) sh -c "$command" | head -c 700; exit 255 ;;
      *) exec sh -c "$command" ;;
    esac
    ;;
  *)
    exit 2
    ;;
esac
"#;

const CARGO: &str = r#"#!/bin/sh
root=$(dirname "$3")
mkdir -p "$CARGO_TARGET_DIR/release"
built=$CARGO_TARGET_DIR/built
if [ ! -e "$built" ] || [ "$root/Cargo.toml" -nt "$built" ]; then
  for program in mango-harness mango-harnessd mh mh-session; do
    cp "$root/Cargo.toml" "$CARGO_TARGET_DIR/release/$program"
  done
  touch "$built"
fi
"#;

const SIGN: &str = r#"#!/bin/sh
[ "$(cat "$MH_SIGN_P12" "$MH_SIGN_P12_PASSWORD" "$MH_NOTARY_KEY")" = "secret secret secret " ] || exit 9
[ "$FAILS" != sign ] || exit 1
mkdir -p "$2/Mango Harness.app/Contents/MacOS" "$2/Mango Harness.app/Contents/Helpers"
cp "$2/bin/mango-harness" "$2/Mango Harness.app/Contents/MacOS/mango-harness"
cp "$2/bin/mango-harnessd" "$2/Mango Harness.app/Contents/Helpers/mango-harnessd"
if [ -n "${3:-}" ]; then
  [ "$FAILS" != dmg ] || exit 1
  printf 'dmg-%s' "$1" > "$3"
fi
"#;

struct Remote {
    dir: tempfile::TempDir,
}

impl Remote {
    fn new() -> Self {
        let remote = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        script(&remote.path("bin/ssh"), SSH);
        script(&remote.path("bin/nomac"), NOMAC);
        script(&remote.path("home/.cargo/bin/cargo"), CARGO);
        script(
            &remote.path("repo/scripts/fetch-mcpjungle.sh"),
            "#!/bin/sh\ntouch \"$1/mcpjungle\" \"$1/mcpjungle.LICENSE\"\n",
        );
        script(
            &remote.path("repo/scripts/build-voxl.sh"),
            "#!/bin/sh\ntouch \"$1/voxl\" \"$1/voxl.LICENSE\" \"$1/voxl.x264-COPYING\"\n",
        );
        for file in [
            "docs/third-party.md",
            "apps/desktop/assets/fonts/Geist-OFL.txt",
        ] {
            write(&remote.path("repo").join(file), "");
        }
        for secret in ["id.p12", "id.pass", "id.p8"] {
            write(&remote.path("my keys").join(secret), "secret ");
        }
        fs::create_dir(remote.path("tmp")).unwrap();
        run(Command::new("cp")
            .args(["-R", PACKAGING])
            .arg(remote.path("repo")));
        script(&remote.path("repo/packaging/macos/build-app.sh"), SIGN);
        remote.git(&["init", "-q"], "");
        remote
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn git(&self, args: &[&str], date: &str) {
        let mut git = Command::new("git");
        git.args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(self.path("repo"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_COMMITTER_DATE", date);
        run(&mut git);
    }

    fn commit(&self, code: &str, date: &str) {
        write(&self.path("repo/Cargo.toml"), code);
        self.git(&["add", "-A"], "");
        self.git(&["commit", "-q", "-m", code], date);
    }

    fn build(&self, out: &Path, fails: &str) -> bool {
        self.build_with_dmg(out, None, fails)
    }

    fn build_with_dmg(&self, out: &Path, dmg: Option<&Path>, fails: &str) -> bool {
        self.build_on("mac", out, dmg, fails)
    }

    fn build_on(&self, host: &str, out: &Path, dmg: Option<&Path>, fails: &str) -> bool {
        let path = std::env::var("PATH").unwrap();
        let mut cmd = Command::new(self.path("repo/packaging/macos/remote.sh"));
        cmd.args([host, "b1", "key"]).arg(out);
        if let Some(dmg) = dmg {
            cmd.arg(dmg);
        }
        cmd.env("PATH", format!("{}:{path}", self.path("bin").display()))
            .env("HOME", self.path("home"))
            .env("TMPDIR", self.path("tmp"))
            .env("FAILS", fails)
            .env("NOMAC_STATE", self.path("nomac.running"))
            .env("NOMAC_LOG", self.path("nomac.log"))
            .env("MH_SIGN_P12", self.path("my keys/id.p12"))
            .env("MH_SIGN_P12_PASSWORD", self.path("my keys/id.pass"))
            .env("MH_NOTARY_KEY", self.path("my keys/id.p8"))
            .env("MH_NOTARY_KEY_ID", "id")
            .env("MH_NOTARY_ISSUER_ID", "issuer")
            .output()
            .unwrap()
            .status
            .success()
    }

    fn left_on_the_mac(&self) -> usize {
        fs::read_dir(self.path("tmp")).unwrap().count()
    }
}

fn run(command: &mut Command) {
    assert!(command.status().unwrap().success(), "{command:?}");
}

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn script(path: &Path, content: &str) {
    write(path, content);
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn an_older_commit_is_built_from_its_own_code() {
    let remote = Remote::new();
    for (code, date) in [
        ("newer", "2026-12-20T00:00:00Z"),
        ("older", "2026-01-01T00:00:00Z"),
    ] {
        remote.commit(code, date);
        let out = remote.path(code);
        assert!(remote.build(&out, ""));
        let daemon = fs::read_to_string(out.join("bin/mango-harnessd")).unwrap();
        assert_eq!(daemon, code);
        assert_eq!(remote.left_on_the_mac(), 0);
    }
}

#[test]
fn a_step_that_fails_leaves_no_release_and_no_secret() {
    let remote = Remote::new();
    remote.commit("code", "2026-12-20T00:00:00Z");
    fs::create_dir(remote.path("releases")).unwrap();
    for step in ["sign", "fetch"] {
        assert!(!remote.build(&remote.path("releases/b1/"), step), "{step}");
        let releases = fs::read_dir(remote.path("releases")).unwrap();
        assert_eq!(releases.count(), 0, "{step}");
        assert_eq!(remote.left_on_the_mac(), 0, "{step}");
    }
}

#[test]
fn remote_builds_and_fetches_the_dmg_and_cleans_up_on_failure() {
    let remote = Remote::new();
    remote.commit("dmg-code", "2026-12-20T00:00:00Z");
    fs::create_dir(remote.path("releases")).unwrap();

    let dmg = remote.path("releases/mango-harness-b1-macos-aarch64.dmg");
    assert!(!remote.build_with_dmg(&remote.path("releases/b1"), Some(&dmg), "dmg"));
    assert_eq!(fs::read_dir(remote.path("releases")).unwrap().count(), 0);
    assert_eq!(remote.left_on_the_mac(), 0);

    let out = remote.path("releases/b1");
    assert!(remote.build_with_dmg(&out, Some(&dmg), ""));
    assert_eq!(fs::read_to_string(&dmg).unwrap(), "dmg-b1");
    assert_eq!(
        fs::read_to_string(out.join("bin/mango-harnessd")).unwrap(),
        "dmg-code"
    );
    assert_eq!(remote.left_on_the_mac(), 0);
}

#[test]
fn nomac_target_starts_builds_dmg_and_stops_vm_on_success_and_failure() {
    let remote = Remote::new();
    remote.commit("nomac-code", "2026-12-20T00:00:00Z");
    fs::create_dir(remote.path("releases")).unwrap();

    let dmg = remote.path("releases/mango-harness-b1-macos-aarch64.dmg");
    assert!(!remote.build_on("nomac", &remote.path("releases/b1"), Some(&dmg), "dmg"));
    assert!(!remote.path("nomac.running").exists());
    assert_eq!(
        fs::read_to_string(remote.path("nomac.log")).unwrap(),
        "started\nstopped\n"
    );
    assert_eq!(remote.left_on_the_mac(), 0);

    let out = remote.path("releases/b1");
    assert!(remote.build_on("nomac", &out, Some(&dmg), ""));
    assert_eq!(fs::read_to_string(&dmg).unwrap(), "dmg-b1");
    assert!(!remote.path("nomac.running").exists());
    assert_eq!(
        fs::read_to_string(remote.path("nomac.log")).unwrap(),
        "started\nstopped\nstarted\nstopped\n"
    );
    assert_eq!(remote.left_on_the_mac(), 0);
}

#[test]
fn release_script_handles_relative_out_and_nomac_provisioning_transition() {
    let remote = Remote::new();
    remote.commit("rel-code", "2026-12-20T00:00:00Z");
    let path = std::env::var("PATH").unwrap();
    let status = Command::new(remote.path("repo/packaging/release.sh"))
        .args([
            "--build",
            "0.0.15",
            "--mac",
            "nomac",
            "--update-public-key",
            "pubkey",
            "--skip-feed",
            "--out",
            "./rel-out",
        ])
        .current_dir(remote.path("repo"))
        .env(
            "PATH",
            format!(
                "{}:{}:{path}",
                remote.path("bin").display(),
                remote.path("home/.cargo/bin").display()
            ),
        )
        .env("CARGO_TARGET_DIR", remote.path("cargo-target"))
        .env("HOME", remote.path("home"))
        .env("TMPDIR", remote.path("tmp"))
        .env("FAILS", "")
        .env("NOMAC_STATE", remote.path("nomac.running"))
        .env("NOMAC_LOG", remote.path("nomac.log"))
        .env("NOMAC_PROVISION_ONCE", "1")
        .env("MH_SIGN_P12", remote.path("my keys/id.p12"))
        .env("MH_SIGN_P12_PASSWORD", remote.path("my keys/id.pass"))
        .env("MH_NOTARY_KEY", remote.path("my keys/id.p8"))
        .env("MH_NOTARY_KEY_ID", "id")
        .env("MH_NOTARY_ISSUER_ID", "issuer")
        .status()
        .unwrap();
    assert!(status.success());
    let out = remote.path("repo/rel-out");
    assert!(
        out.join("mango-harness-0.0.15-linux-x86_64.tar.gz")
            .is_file()
    );
    assert!(out.join("mango-harness-0.0.15-macos-aarch64.zip").is_file());
    assert_eq!(
        fs::read_to_string(out.join("mango-harness-0.0.15-macos-aarch64.dmg")).unwrap(),
        "dmg-0.0.15"
    );
    assert!(out.join("SHA256SUMS").is_file());
    assert!(!remote.path("nomac.running").exists());
    assert_eq!(
        fs::read_to_string(remote.path("nomac.log")).unwrap(),
        "started\nstopped\n"
    );
}
