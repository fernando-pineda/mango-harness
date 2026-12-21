use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use mh_update::{
    ANY_PLATFORM, Releases, SecretKey, SignedManifest, Source, UpdateError, bundle, launch_path,
};

struct Bench {
    dir: tempfile::TempDir,
    key: SecretKey,
}

impl Bench {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            key: SecretKey::generate().unwrap(),
        }
    }

    fn feed(&self) -> PathBuf {
        self.dir.path().join("feed")
    }

    fn source(&self) -> Source {
        Source::Folder(self.feed())
    }

    fn releases(&self) -> Releases {
        Releases::new(self.dir.path().join("data"))
    }

    fn publish(&self, build: &str, release: u64) -> SignedManifest {
        let here = self.dir.path().join(build).join("here");
        let other = self.dir.path().join(build).join("other");
        let any = self.dir.path().join(build).join("any");
        executable(&here.join("bin/mango-harnessd"), &format!("daemon {build}"));
        executable(&here.join("bin/mango-harness"), &format!("client {build}"));
        executable(&other.join("bin/mango-harness"), &format!("other {build}"));
        fs::create_dir_all(any.join("skill/assets")).unwrap();
        fs::write(any.join("skill/index.html"), build).unwrap();
        fs::write(any.join("skill/assets/app.js"), "js").unwrap();
        let trees = [
            (mh_update::platform(), here),
            ("plan9-mips".into(), other),
            (ANY_PLATFORM.into(), any),
        ];
        bundle::write(&self.feed(), build, release, &trees, &self.key).unwrap()
    }

    fn install(&self, build: &str, release: u64) {
        let signed = self.publish(build, release);
        let releases = self.releases();
        releases.install(&self.source(), &signed).unwrap();
        releases.activate(build).unwrap();
    }
}

fn executable(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn a_release_installs_this_platform_and_mirrors_the_rest() {
    let bench = Bench::new();
    bench.install("b1", 1);
    let current = bench.dir.path().join("data/current");
    let daemon = current.join("bin/mango-harnessd");
    assert_eq!(fs::read_to_string(&daemon).unwrap(), "daemon b1");
    assert_eq!(
        fs::metadata(&daemon).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert_eq!(
        fs::read_to_string(current.join("skill/assets/app.js")).unwrap(),
        "js"
    );

    let mirror = Source::Folder(bench.releases().feed_dir("b1"));
    let signed = mirror.manifest(&bench.key.public()).unwrap();
    let copy = bench.dir.path().join("copy");
    for file in &signed.manifest().files {
        mirror.download(file, &copy).unwrap();
    }
}

#[test]
fn a_new_release_swaps_in_and_old_ones_are_pruned() {
    let bench = Bench::new();
    for (build, release) in [("b1", 1), ("b2", 2), ("b3", 3)] {
        bench.install(build, release);
        bench.releases().prune(build).unwrap();
    }
    let releases = bench.releases();
    let key = bench.key.public();
    let current = releases.current(&key).unwrap().unwrap();
    assert_eq!(current.manifest().build, "b3");
    assert!(!releases.dir("b1").exists());
    assert!(releases.dir("b2").exists());
    assert!(releases.dir("b3").exists());
}

#[test]
fn a_release_that_keeps_failing_gives_way_to_the_previous_one() {
    let bench = Bench::new();
    let releases = bench.releases();
    bench.install("b1", 1);
    for _ in 0..9 {
        assert_eq!(releases.count_start("b1").unwrap(), None);
    }
    releases.trust("b1").unwrap();
    bench.install("b2", 2);
    for _ in 0..3 {
        assert_eq!(releases.count_start("b2").unwrap(), None);
    }
    assert_eq!(releases.count_start("b2").unwrap(), Some("b1".into()));
    releases.roll_back("b1", 2).unwrap();
    assert_eq!(releases.current_build().unwrap(), "b1");
    assert_eq!(releases.refused().unwrap(), 2);
    assert_eq!(releases.count_start("b1").unwrap(), None);

    bench.install("b3", 3);
    releases.trust("b3").unwrap();
    for _ in 0..9 {
        assert_eq!(releases.count_start("b3").unwrap(), None);
    }
}

#[test]
fn a_build_published_again_replaces_the_copy_on_disk() {
    let bench = Bench::new();
    bench.install("b1", 1);
    let refused = bench.publish("b2", 2);
    let releases = bench.releases();
    let release = releases.install(&bench.source(), &refused).unwrap();
    let daemon = release.join("bin/mango-harnessd");
    fs::write(&daemon, "a copy that was refused").unwrap();
    releases.install(&bench.source(), &refused).unwrap();
    assert_eq!(
        fs::read_to_string(&daemon).unwrap(),
        "a copy that was refused"
    );
    let fixed = bench.publish("b2", 3);
    releases.install(&bench.source(), &fixed).unwrap();
    assert_eq!(fs::read_to_string(&daemon).unwrap(), "daemon b2");
}

#[test]
fn a_program_inside_a_release_starts_from_the_current_one() {
    let bench = Bench::new();
    bench.install("b1", 1);
    let release = bench.releases().dir("b1").join("bin/mango-harness");
    bench.install("b2", 2);
    let current = bench.releases().current_dir().join("bin/mango-harness");
    assert_eq!(launch_path(release), current);
    let elsewhere = bench.dir.path().join("app/bin/mango-harness");
    assert_eq!(launch_path(elsewhere.clone()), elsewhere);
}

#[test]
fn two_windows_that_update_at_once_leave_a_whole_program() {
    let bench = Bench::new();
    let signed = bench.publish("b2", 2);
    let client = signed.manifest().local_file("bin/mango-harness").unwrap();
    let app = bench.dir.path().join("app");
    let target = app.join("mango-harness");
    executable(&target, "client b1");
    let body = fs::read(bench.feed().join(&client.sha256)).unwrap();

    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let source = Source::Http {
        url: format!("http://{}", server.local_addr().unwrap()),
        token: None,
    };
    let accept = || {
        let (mut stream, _) = server.accept().unwrap();
        let mut request = BufReader::new(&stream);
        let mut line = String::new();
        while line != "\r\n" {
            line.clear();
            request.read_line(&mut line).unwrap();
        }
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .unwrap();
        stream
    };
    let staged = |count| while fs::read_dir(&app).unwrap().count() <= count {};
    std::thread::scope(|threads| {
        let update = || mh_update::replace(&source, client, &target);
        let first = threads.spawn(update);
        let mut first_stream = accept();
        first_stream.write_all(&body[..5]).unwrap();
        staged(1);
        let second = threads.spawn(update);
        let second_stream = accept();
        staged(2);
        first_stream.write_all(&body[5..]).unwrap();
        first.join().unwrap().unwrap();
        drop(second_stream);
        assert!(second.join().unwrap().is_err());
    });
    assert_eq!(fs::read_to_string(&target).unwrap(), "client b2");
    assert_eq!(fs::read_dir(&app).unwrap().count(), 1);
}

#[test]
fn a_tampered_file_never_reaches_a_release() {
    let bench = Bench::new();
    bench.install("b1", 1);
    let signed = bench.publish("b2", 2);
    let daemon = signed.manifest().local_file("bin/mango-harnessd").unwrap();
    for content in ["daemon b9", "daemon b2 and then some"] {
        fs::write(bench.feed().join(&daemon.sha256), content).unwrap();
        assert!(matches!(
            bench.releases().install(&bench.source(), &signed),
            Err(UpdateError::Checksum(path)) if path == "bin/mango-harnessd"
        ));
    }
    let releases = bench.releases();
    assert!(!releases.dir("b2").exists());
    let current = releases.current(&bench.key.public()).unwrap().unwrap();
    assert_eq!(current.manifest().build, "b1");
}

#[test]
fn an_interrupted_install_starts_over() {
    let bench = Bench::new();
    let signed = bench.publish("b1", 1);
    let staging = bench.dir.path().join("data/releases/.staging/feed");
    fs::create_dir_all(&staging).unwrap();
    let daemon = signed.manifest().local_file("bin/mango-harnessd").unwrap();
    fs::write(staging.join(&daemon.sha256), "half").unwrap();
    let release = bench.releases().install(&bench.source(), &signed).unwrap();
    assert_eq!(
        fs::read_to_string(release.join("bin/mango-harnessd")).unwrap(),
        "daemon b1"
    );
}

#[test]
fn replacing_a_binary_is_all_or_nothing() {
    let bench = Bench::new();
    let signed = bench.publish("b2", 2);
    let target = bench.dir.path().join("mango-harness");
    executable(&target, "client b1");
    let client = signed.manifest().local_file("bin/mango-harness").unwrap();

    let blob = bench.feed().join(&client.sha256);
    let good = fs::read(&blob).unwrap();
    fs::write(&blob, "evil").unwrap();
    assert!(mh_update::replace(&bench.source(), client, &target).is_err());
    assert_eq!(fs::read_to_string(&target).unwrap(), "client b1");

    fs::write(&blob, good).unwrap();
    mh_update::replace(&bench.source(), client, &target).unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), "client b2");
    assert_eq!(fs::read_dir(bench.dir.path()).unwrap().count(), 3);
}
