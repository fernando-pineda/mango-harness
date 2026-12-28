use std::fs::File;
use std::net::{Ipv4Addr, TcpListener};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};

use mh_client::Endpoint;
use mh_protocol::settings::{Command as Settings, Project, ProviderConfig};
use tempfile::TempDir;

const TOKEN: &str = "0123456789abcdef0123456789abcdef";
const SYSTEM: &str = "/usr/bin:/bin";
const REPOSITORY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
const AGENT_TOOLS: [&str; 7] = ["env", "sh", "git", "curl", "jq", "sed", "tail"];
const AGENT_SCRIPTS: [&str; 3] = ["browser", "publish", "amend"];

pub struct World {
    daemon: Option<Child>,
    pub endpoint: Endpoint,
    dir: TempDir,
}

impl World {
    pub fn new(site: &str) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("mh-journey-")
            .tempdir()
            .unwrap();
        let port = free_port();
        let world = Self {
            endpoint: Endpoint {
                url: format!("http://127.0.0.1:{port}"),
                token: TOKEN.into(),
            },
            daemon: None,
            dir,
        };
        for folder in ["bin", "fake", "home/.config/mango-harness", "shield"] {
            std::fs::create_dir_all(world.path(folder)).unwrap();
        }
        let path = world.path("bin");
        world.write(
            "home/.profile",
            &format!("export PATH='{}' SITE='{site}'\n", path.display()),
        );
        world.write(
            "home/.config/mango-harness/daemon.toml",
            &format!("bind = [\"127.0.0.1:{port}\"]\n"),
        );
        world.write("home/.config/mango-harness/token", TOKEN);
        world.write("fake/forbidden", TOKEN);
        world.write("shield/policy.sql", "using (true);\n");
        world.git(&["init", "--quiet", "--initial-branch=main"]);
        world.git(&["add", "."]);
        world.git(&["commit", "--quiet", "--message=first"]);
        for tool in AGENT_TOOLS {
            symlink(system(tool), path.join(tool)).unwrap();
        }
        let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/journey/agent");
        for script in AGENT_SCRIPTS {
            symlink(scripts.join(script), path.join(script)).unwrap();
        }
        symlink(built("mh-fake-agent"), path.join("claude-agent-acp")).unwrap();
        world
    }

    pub fn settings(&self) -> [Settings; 2] {
        let provider = ProviderConfig {
            id: "anthropic".into(),
            enabled: true,
            command: format!(
                "claude-agent-acp acp '{}' resume,load,system",
                self.path("fake").display()
            ),
            default_model: String::new(),
            default_effort: String::new(),
        };
        let project = Project {
            id: "shield".into(),
            name: "Shield".into(),
            path: self.path("shield").display().to_string(),
            instructions: String::new(),
        };
        [
            Settings::SetProvider(provider),
            Settings::UpsertProject(project),
        ]
    }

    pub fn start(&mut self) {
        let log = File::options()
            .create(true)
            .append(true)
            .open(self.path("daemon.log"));
        let chosen = ["MANGO_HARNESS_VOXL", "MANGO_HARNESS_BROWSER"]
            .into_iter()
            .filter_map(|name| Some((name, std::env::var_os(name)?)));
        let daemon = Command::new(built("mango-harnessd"))
            .current_dir(REPOSITORY)
            .env_clear()
            .env("HOME", self.path("home"))
            .env("PATH", SYSTEM)
            .env("MANGO_HARNESS_URL", &self.endpoint.url)
            .env("MANGO_HARNESS_GATEWAY_ADDR", "127.0.0.1:0")
            .envs(chosen)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log.unwrap())
            .spawn();
        self.daemon = Some(daemon.unwrap());
    }

    pub fn stop(&mut self) {
        let ended = terminate(self.daemon.take().unwrap()).unwrap();
        assert!(ended.success(), "the daemon failed: {ended}");
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.path(name), text).unwrap();
    }

    fn git(&self, args: &[&str]) {
        let done = Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(args)
            .env_clear()
            .env("HOME", self.path("home"))
            .env("PATH", SYSTEM)
            .current_dir(self.path("shield"))
            .status();
        assert!(done.unwrap().success(), "git {args:?}");
    }
}

impl Drop for World {
    fn drop(&mut self) {
        if std::thread::panicking() {
            for log in ["daemon.log", "agent.log"] {
                let text = std::fs::read_to_string(self.path(log)).unwrap_or_default();
                eprintln!("{log}:\n{text}");
            }
        }
        if let Some(daemon) = self.daemon.take() {
            let _ = hard_stop(daemon);
        }
    }
}

fn terminate(mut daemon: Child) -> std::io::Result<ExitStatus> {
    Command::new("kill")
        .args(["-s", "TERM", &daemon.id().to_string()])
        .status()?;
    daemon.wait()
}

fn hard_stop(mut daemon: Child) -> std::io::Result<ExitStatus> {
    let _ = Command::new("kill")
        .args(["-s", "INT", &daemon.id().to_string()])
        .status();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if let Some(status) = daemon.try_wait()? {
            return Ok(status);
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let _ = daemon.kill();
    daemon.wait()
}

fn free_port() -> u16 {
    let first = 20_000 + (std::process::id() % 10_000) as u16;
    (first..32_000)
        .find(|port| TcpListener::bind((Ipv4Addr::LOCALHOST, *port)).is_ok())
        .unwrap()
}

fn system(tool: &str) -> PathBuf {
    std::env::split_paths(SYSTEM)
        .map(|dir| dir.join(tool))
        .find(|path| path.is_file())
        .unwrap_or_else(|| panic!("{tool} is not installed"))
}

fn built(program: &str) -> PathBuf {
    let test = std::env::current_exe().unwrap();
    let path = test.ancestors().nth(2).unwrap().join(program);
    assert!(
        path.is_file(),
        "run scripts/journey.sh, it builds {program}"
    );
    path
}
