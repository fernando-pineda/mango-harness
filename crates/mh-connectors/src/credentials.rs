use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use axum::http::{HeaderMap, HeaderName, HeaderValue, header};
use mh_i18n::Text;
use mh_protocol::connectors::{Credentials, Secret};

use crate::session::Session;
use crate::store::{Record, create_private_dir, write_private};
use crate::target::{Target, is_variable};
use crate::texts;

const WITH_VARIABLES: &str = r#". "$0" && exec "$@""#;

pub struct Vault {
    dir: PathBuf,
}

impl Vault {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.join("credentials"),
        }
    }

    pub fn load(&self, server: &str, target: &Target) -> io::Result<Credentials> {
        let bytes = match fs::read(self.file(server, target)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Credentials::default()),
            bytes => bytes?,
        };
        parse(target, &bytes).map_err(damaged)
    }

    pub fn keep_only<'a>(&self, records: impl Iterator<Item = &'a Record>) -> io::Result<()> {
        let files = |record: &Record| {
            let typed = record.target.as_ref().map(|t| self.file(&record.id, t));
            let login = record.connected.then(|| self.login_file(&record.id));
            [typed, login].into_iter().flatten()
        };
        let kept: Vec<_> = records.flat_map(files).collect();
        let files = match fs::read_dir(&self.dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            files => files?,
        };
        for file in files {
            let path = file?.path();
            if !kept.contains(&path) {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }

    pub fn save(&self, server: &str, target: &Target, credentials: &Credentials) -> io::Result<()> {
        if credentials.is_empty() {
            return self.remove(server, target);
        }
        let content = match target {
            Target::Remote { .. } => serde_json::to_vec_pretty(credentials)?,
            Target::Stdio { .. } => {
                let line = |(name, value): (&String, &Secret)| {
                    format!("export {name}={}\n", shell_words::quote(value.expose()))
                };
                let lines = credentials.variables.iter().map(line);
                lines.collect::<String>().into_bytes()
            }
        };
        create_private_dir(&self.dir)?;
        write_private(&self.file(server, target), &content)
    }

    pub fn remove(&self, server: &str, target: &Target) -> io::Result<()> {
        remove(&self.file(server, target))
    }

    pub fn load_login(&self, server: &str) -> io::Result<Session> {
        let bytes = fs::read(self.login_file(server))?;
        serde_json::from_slice(&bytes).map_err(|e| damaged(place(&e)))
    }

    pub fn save_login(&self, server: &str, session: &Session) -> io::Result<()> {
        create_private_dir(&self.dir)?;
        write_private(
            &self.login_file(server),
            &serde_json::to_vec_pretty(session)?,
        )
    }

    pub fn remove_login(&self, server: &str) -> io::Result<()> {
        remove(&self.login_file(server))
    }

    pub fn command(
        &self,
        server: &str,
        target: &Target,
        credentials: &Credentials,
    ) -> Option<(String, Vec<String>)> {
        let Target::Stdio { command, args } = target else {
            return None;
        };
        if credentials.variables.is_empty() {
            return Some((command.clone(), args.clone()));
        }
        let file = self.file(server, target).display().to_string();
        let loader = ["-c".into(), WITH_VARIABLES.into(), file, command.clone()];
        let args = loader.into_iter().chain(args.iter().cloned()).collect();
        Some(("sh".into(), args))
    }

    fn file(&self, server: &str, target: &Target) -> PathBuf {
        let extension = match target {
            Target::Remote { .. } => "json",
            Target::Stdio { .. } => "env",
        };
        self.dir.join(server).with_extension(extension)
    }

    fn login_file(&self, server: &str) -> PathBuf {
        self.dir.join(server).with_extension("login")
    }
}

fn remove(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn damaged(problem: String) -> io::Error {
    let problem = format!("the credentials file is damaged: {problem}");
    io::Error::new(io::ErrorKind::InvalidData, problem)
}

fn place(error: &serde_json::Error) -> String {
    format!("line {}, column {}", error.line(), error.column())
}

fn parse(target: &Target, bytes: &[u8]) -> Result<Credentials, String> {
    if let Target::Remote { .. } = target {
        return serde_json::from_slice(bytes).map_err(|e| place(&e));
    }
    let text = str::from_utf8(bytes).map_err(|_| "not text")?;
    let words = shell_words::split(text).map_err(|_| "an open quote")?;
    let variables = words.iter().filter_map(|word| word.split_once('='));
    Ok(Credentials {
        variables: variables
            .map(|(name, value)| (name.to_owned(), value.into()))
            .collect(),
        ..Credentials::default()
    })
}

pub fn used_by(target: &Target, given: Credentials) -> Result<Credentials, Text> {
    match target {
        Target::Remote { .. } => {
            let headers = given.headers.into_iter();
            let given = Credentials {
                headers: headers
                    .map(|(name, value)| (name.to_ascii_lowercase(), value))
                    .collect(),
                variables: BTreeMap::new(),
                ..given
            };
            for (name, value) in &given.headers {
                name.parse::<HeaderName>().map_err(|_| texts::BAD_NAME)?;
                HeaderValue::from_str(value.expose()).map_err(|_| texts::BAD_VALUE)?;
            }
            if let Some(token) = &given.token {
                bearer(token).ok_or(texts::BAD_VALUE)?;
            }
            Ok(given)
        }
        Target::Stdio { .. } => {
            for (name, value) in &given.variables {
                if !is_variable(name) {
                    return Err(texts::BAD_NAME);
                }
                if value.expose().contains('\0') {
                    return Err(texts::BAD_VALUE);
                }
            }
            Ok(Credentials {
                variables: given.variables,
                ..Credentials::default()
            })
        }
    }
}

pub fn headers(credentials: &Credentials) -> HeaderMap {
    let own = credentials.headers.iter().filter_map(|(name, value)| {
        let value = HeaderValue::from_str(value.expose()).ok()?;
        Some((name.parse::<HeaderName>().ok()?, value))
    });
    let token = credentials.token.as_ref().and_then(bearer);
    let mut headers = HeaderMap::new();
    for (name, mut value) in own.chain(token.map(|token| (header::AUTHORIZATION, token))) {
        value.set_sensitive(true);
        headers.insert(name, value);
    }
    headers
}

fn bearer(token: &Secret) -> Option<HeaderValue> {
    HeaderValue::from_str(&format!("Bearer {}", token.expose())).ok()
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    use super::*;

    fn target(input: &str) -> Target {
        Target::parse(input).unwrap().0
    }

    fn with_variable(value: &str) -> Credentials {
        Credentials {
            variables: [("KEY".to_owned(), value.into())].into(),
            ..Credentials::default()
        }
    }

    #[test]
    fn a_command_gets_its_variables_exactly_as_typed() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path());
        let print = target("printenv KEY");
        for value in ["plain", "it's \"x\" $HOME `id` \\ a=b", "two\nlines", " "] {
            let credentials = with_variable(value);
            vault.save("print", &print, &credentials).unwrap();
            assert_eq!(vault.load("print", &print).unwrap(), credentials);
            let (command, args) = vault.command("print", &print, &credentials).unwrap();
            assert!(!args.iter().any(|arg| arg.contains(value) && value != " "));
            let printed = Command::new(command).args(args).output().unwrap();
            assert_eq!(printed.stdout, format!("{value}\n").into_bytes());
        }
    }

    #[test]
    fn the_file_is_private_and_goes_away_with_its_content() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path());
        for (input, given) in [
            ("server", with_variable("v")),
            (
                "https://mcp.example.com/mcp",
                Credentials {
                    token: Some("t".into()),
                    ..Credentials::default()
                },
            ),
        ] {
            let target = target(input);
            vault.save("one", &target, &given).unwrap();
            let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            let files: Vec<_> = fs::read_dir(&vault.dir).unwrap().collect();
            assert_eq!(files.len(), 1, "{input}");
            assert_eq!(mode(&files[0].as_ref().unwrap().path()), 0o600);
            assert_eq!(mode(&vault.dir), 0o700);
            assert_eq!(vault.load("one", &target).unwrap(), given);

            let nothing = Credentials::default();
            vault.save("one", &target, &nothing).unwrap();
            assert_eq!(fs::read_dir(&vault.dir).unwrap().count(), 0);
            assert_eq!(vault.load("one", &target).unwrap(), nothing);
        }
    }

    #[test]
    fn a_damaged_file_never_shows_its_content() {
        for (input, content) in [
            ("https://h.dev/mcp", r#"{"token":["hidden"]}"#),
            ("server", "export KEY='hidden"),
        ] {
            let problem = parse(&target(input), content.as_bytes()).unwrap_err();
            assert!(!problem.contains("hidden"), "{problem}");
        }
    }

    #[test]
    fn a_server_keeps_only_what_it_can_use() {
        let given = Credentials {
            token: Some("t".into()),
            ..with_variable("v")
        };
        let kept = |input| {
            used_by(&target(input), given.clone())
                .unwrap()
                .names()
                .len()
        };
        assert_eq!((kept("server"), kept("https://h.dev/mcp")), (1, 1));
        assert!(headers(&given)[header::AUTHORIZATION].is_sensitive());
    }

    #[test]
    fn a_header_has_one_value_whatever_its_capitals() {
        let given = Credentials {
            token: Some("t".into()),
            headers: [
                ("Authorization".to_owned(), "Basic x".into()),
                ("X-Api-Key".to_owned(), "k".into()),
            ]
            .into(),
            ..Credentials::default()
        };
        let kept = used_by(&target("https://h.dev/mcp"), given).unwrap();
        assert!(kept.headers.contains_key("x-api-key"));
        let sent = headers(&kept);
        let sent: Vec<_> = sent.get_all(header::AUTHORIZATION).iter().collect();
        assert_eq!(sent, ["Bearer t"]);
    }

    #[test]
    fn values_that_break_a_request_or_a_shell_are_refused() {
        let remote = target("https://h.dev/mcp");
        let token = Credentials {
            token: Some("a\nb".into()),
            ..Credentials::default()
        };
        let header = |name: &str, value: &str| Credentials {
            headers: [(name.to_owned(), value.into())].into(),
            ..Credentials::default()
        };
        for given in [token, header("X-Key", "a\nb"), header("X Key", "a")] {
            assert!(used_by(&remote, given).is_err());
        }
        let named = |name: &str| Credentials {
            variables: [(name.to_owned(), "v".into())].into(),
            ..Credentials::default()
        };
        for given in [named("A;id"), named("1A"), named(""), with_variable("\0")] {
            assert!(used_by(&target("server"), given).is_err());
        }
    }
}
