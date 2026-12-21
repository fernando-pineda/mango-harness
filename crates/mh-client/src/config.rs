use std::path::PathBuf;

use mh_protocol::envelope::{BUILD, ClientKind};
use mh_update::paths;
use serde::Deserialize;

use crate::update::Updater;

const DEFAULT_URL: &str = "http://127.0.0.1:4870";

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("HOME is not set")]
    NoHome,
    #[error("no se pudo leer {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} no es válido: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("{0} debe empezar con http://, usa la dirección del propio daemon")]
    Url(String),
    #[error("la clave de actualización no es válida: {0}")]
    UpdateKey(#[from] mh_update::UpdateError),
    #[error("no se encontró el archivo de este programa: {0}")]
    Program(std::io::Error),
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
    pub updater: Option<Updater>,
    pub outbox: Option<PathBuf>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ConfigFile {
    url: Option<String>,
    update_key: Option<String>,
}

impl Config {
    pub fn new(endpoint: Endpoint, kind: ClientKind) -> Self {
        Self {
            endpoint,
            kind,
            build: BUILD.into(),
            updater: None,
            outbox: None,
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
        if !url.starts_with("http://") {
            return Err(ConfigError::Url(url));
        }
        let token = match std::env::var("MANGO_HARNESS_TOKEN") {
            Ok(token) => token,
            Err(_) => read(paths::token_file().ok_or(ConfigError::NoHome)?)?,
        };
        let endpoint = Endpoint {
            url,
            token: token.trim().into(),
        };
        let key = file.update_key.as_deref().or(mh_update::PUBLIC_KEY);
        let updater = match key {
            Some(key) if kind == ClientKind::Desktop => {
                let updater = Updater::for_this_program(key.parse()?);
                Some(updater.map_err(ConfigError::Program)?)
            }
            _ => None,
        };
        let outbox = paths::data_dir().map(|dir| dir.join("outbox"));
        Ok(Self {
            updater,
            outbox: outbox.filter(|_| kind == ClientKind::Desktop),
            ..Self::new(endpoint, kind)
        })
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
