use std::collections::BTreeMap;
use std::path::Path;

use mh_core::DomainError;
use mh_protocol::connectors::Transport;
use serde::{Deserialize, Serialize};
use url::Url;

const TOKEN_LENGTH: usize = 20;
const RUNNERS: [&str; 6] = ["npx", "uvx", "bunx", "node", "python", "python3"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Remote {
        url: Url,
    },
    Stdio {
        command: String,
        args: Vec<String>,
        env: BTreeMap<String, String>,
    },
}

impl Target {
    pub fn parse(input: &str) -> Result<Self, DomainError> {
        let input = input.trim();
        if input.starts_with("http://") || input.starts_with("https://") {
            return remote(input);
        }
        if is_bare_endpoint(input) {
            return remote(&format!("https://{input}"));
        }
        let mut env = BTreeMap::new();
        let mut words = shell_words::split(input)
            .map_err(|_| DomainError::Invalid("el comando tiene comillas sin cerrar".into()))?
            .into_iter()
            .peekable();
        while let Some((key, value)) = words.peek().and_then(|w| assignment(w)) {
            env.insert(key, value);
            words.next();
        }
        let command = words
            .next()
            .ok_or_else(|| DomainError::Invalid("falta la URL remota o el comando stdio".into()))?;
        Ok(Self::Stdio {
            command,
            args: words.collect(),
            env,
        })
    }

    pub fn transport(&self) -> Transport {
        match self {
            Self::Remote { .. } => Transport::Remote,
            Self::Stdio { .. } => Transport::Stdio,
        }
    }

    pub fn is_slack(&self) -> bool {
        let Self::Remote { url } = self else {
            return false;
        };
        let host = url.host_str().unwrap_or_default().trim_end_matches('.');
        host == "slack.com" || host.ends_with(".slack.com")
    }

    pub fn endpoint(&self) -> String {
        match self {
            Self::Remote { url } => {
                let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
                let path: Vec<&str> = url
                    .path()
                    .trim_end_matches('/')
                    .split('/')
                    .map(|part| {
                        if part.len() < TOKEN_LENGTH {
                            part
                        } else {
                            "…"
                        }
                    })
                    .collect();
                let host = url.host_str().unwrap_or_default();
                format!("{host}{port}{}", path.join("/"))
            }
            Self::Stdio { command, args, .. } => {
                let command = file_name(command);
                let program = args
                    .iter()
                    .find(|a| !a.starts_with('-'))
                    .filter(|_| RUNNERS.contains(&command))
                    .map_or(command, |a| file_name(a));
                format!("stdio · {program}")
            }
        }
    }
}

pub fn hide_url(text: &str, url: &Url, endpoint: &str) -> String {
    let host = url.host_str().unwrap_or_default();
    text.split_inclusive([' ', '"', '\n'])
        .map(|word| {
            let bare = word.trim_end_matches([' ', '"', '\n']);
            if bare.contains("://") && bare.contains(host) {
                word.replace(bare, endpoint)
            } else {
                word.to_owned()
            }
        })
        .collect()
}

fn remote(input: &str) -> Result<Target, DomainError> {
    let url =
        Url::parse(input).map_err(|_| DomainError::Invalid("la URL remota no es válida".into()))?;
    Ok(Target::Remote { url })
}

fn is_bare_endpoint(input: &str) -> bool {
    !input.contains(char::is_whitespace)
        && input
            .split_once('/')
            .is_some_and(|(host, _)| host.contains('.') && !host.starts_with('.'))
}

fn assignment(word: &str) -> Option<(String, String)> {
    let (key, value) = word.split_once('=')?;
    let valid = key.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    valid.then(|| (key.to_owned(), value.to_owned()))
}

fn file_name(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_urls_and_bare_endpoints() {
        for input in ["https://mcp.linear.app/mcp", " mcp.linear.app/mcp "] {
            let target = Target::parse(input).unwrap();
            assert_eq!(target.transport(), Transport::Remote);
            assert_eq!(target.endpoint(), "mcp.linear.app/mcp");
        }
    }

    #[test]
    fn stdio_command_with_environment() {
        let target =
            Target::parse("DATABASE_URI='postgres://u:p@h/db' uvx postgres-mcp --access-mode=x")
                .unwrap();
        assert_eq!(
            target,
            Target::Stdio {
                command: "uvx".into(),
                args: vec!["postgres-mcp".into(), "--access-mode=x".into()],
                env: BTreeMap::from([("DATABASE_URI".into(), "postgres://u:p@h/db".into())]),
            }
        );
    }

    #[test]
    fn endpoint_never_shows_credentials() {
        for (input, endpoint) in [
            (
                "https://h.dev/api/s/secret0123456789secret/mcp",
                "h.dev/api/s/…/mcp",
            ),
            (
                "https://u:secret@h.dev:8443/mcp?key=secret",
                "h.dev:8443/mcp",
            ),
            (
                "TOKEN=secret /opt/bin/server --key secret",
                "stdio · server",
            ),
            ("npx -y @scope/pg postgres://u:secret@h/db", "stdio · pg"),
        ] {
            assert_eq!(Target::parse(input).unwrap().endpoint(), endpoint);
        }
    }

    #[test]
    fn errors_name_the_endpoint_instead_of_the_url() {
        let url = Url::parse("https://u:p@h.dev/mcp?key=secret").unwrap();
        let error = r#"failed: Post "https://u:***@h.dev/mcp?key=secret": refused"#;
        assert_eq!(
            hide_url(error, &url, "h.dev/mcp"),
            r#"failed: Post "h.dev/mcp": refused"#
        );
    }

    #[test]
    fn empty_or_unbalanced_input_is_rejected() {
        for input in ["", "  ", "KEY=value", "server 'open"] {
            assert!(matches!(Target::parse(input), Err(DomainError::Invalid(_))));
        }
    }
}
