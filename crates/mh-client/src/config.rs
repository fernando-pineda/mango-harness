use std::path::PathBuf;

use mh_protocol::envelope::{BUILD, ClientKind};
use mh_update::paths;
use serde::Deserialize;

const DEFAULT_URL: &str = "http://127.0.0.1:4870";

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("HOME is not set")]
    NoHome,
    #[error("cannot read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid {path}: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
}

#[derive(Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub url: String,
    pub token: String,
}

impl std::fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Endpoint")
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

impl Endpoint {
    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.url.trim_end_matches('/'))
    }

    pub fn ws(&self, path: &str) -> String {
        let separator = if path.contains('?') { '&' } else { '?' };
        let url = self.url(path).replacen("http", "ws", 1);
        format!("{url}{separator}token={}", self.token)
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub endpoint: Endpoint,
    pub kind: ClientKind,
    pub build: String,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ConfigFile {
    url: Option<String>,
}

impl Config {
    pub fn new(endpoint: Endpoint, kind: ClientKind) -> Self {
        Self {
            endpoint,
            kind,
            build: BUILD.into(),
        }
    }

    pub fn load(kind: ClientKind) -> Result<Self, ConfigError> {
        let path = paths::config_dir()
            .ok_or(ConfigError::NoHome)?
            .join("client.toml");
        let file = if path.exists() {
            toml::from_str(&read(path.clone())?)
                .map_err(|source| ConfigError::Parse { path, source })?
        } else {
            ConfigFile::default()
        };
        let url = std::env::var("MANGO_HARNESS_URL")
            .ok()
            .or(file.url)
            .unwrap_or_else(|| DEFAULT_URL.into());
        let token = match std::env::var("MANGO_HARNESS_TOKEN") {
            Ok(token) => token,
            Err(_) => read(paths::token_file().ok_or(ConfigError::NoHome)?)?,
        };
        let endpoint = Endpoint {
            url,
            token: token.trim().into(),
        };
        Ok(Self::new(endpoint, kind))
    }
}

fn read(path: PathBuf) -> Result<String, ConfigError> {
    std::fs::read_to_string(&path).map_err(|source| ConfigError::Read { path, source })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_hides_the_token() {
        let endpoint = Endpoint {
            url: "http://127.0.0.1:4870".into(),
            token: "secret".into(),
        };
        assert!(!format!("{endpoint:?}").contains("secret"));
    }

    #[test]
    fn socket_urls_carry_the_token() {
        let endpoint = Endpoint {
            url: "http://100.64.0.7:4870/".into(),
            token: "abc".into(),
        };
        assert_eq!(
            endpoint.ws("/v1/ws"),
            "ws://100.64.0.7:4870/v1/ws?token=abc"
        );
        assert_eq!(
            endpoint.ws("/v1/browser/nico/stream?fps=60"),
            "ws://100.64.0.7:4870/v1/browser/nico/stream?fps=60&token=abc"
        );
    }
}
