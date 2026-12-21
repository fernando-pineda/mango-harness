use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};

use anyhow::{Context, ensure};
use mh_protocol::envelope::BUILD;
use mh_update::paths;
use serde::Deserialize;

use crate::auth;

pub const DEFAULT_PORT: u16 = 4870;

pub struct Config {
    pub bind: Vec<SocketAddr>,
    pub public_url: Option<String>,
    pub data_dir: PathBuf,
    pub token: String,
    pub build: String,
    pub connectors: mh_connectors::Options,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ConfigFile {
    bind: Option<Vec<SocketAddr>>,
    public_url: Option<String>,
    data_dir: Option<PathBuf>,
}

impl Config {
    pub fn load(path: Option<&Path>) -> anyhow::Result<Self> {
        let config_dir = paths::config_dir().context("HOME is not set")?;
        let file = match path {
            Some(path) => read(path)?,
            None => {
                let path = config_dir.join("daemon.toml");
                if path.exists() {
                    read(&path)?
                } else {
                    ConfigFile::default()
                }
            }
        };
        Ok(Self {
            bind: file
                .bind
                .unwrap_or_else(|| vec![(Ipv4Addr::LOCALHOST, DEFAULT_PORT).into()]),
            public_url: file.public_url,
            data_dir: file
                .data_dir
                .or_else(paths::data_dir)
                .context("HOME is not set")?,
            token: auth::load_or_create_token(&config_dir.join("token"))?,
            build: BUILD.into(),
            connectors: mh_connectors::Options::from_env(),
        })
    }
}

fn read(path: &Path) -> anyhow::Result<ConfigFile> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let file: ConfigFile =
        toml::from_str(&text).with_context(|| format!("invalid config {}", path.display()))?;
    if let Some(url) = &file.public_url {
        ensure!(
            url.starts_with("https://") || url.starts_with("http://"),
            "public_url in {} must start with http:// or https://",
            path.display()
        );
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_config_file_sets_every_listener() {
        let file: ConfigFile = toml::from_str(
            r#"
            bind = ["127.0.0.1:4870", "100.64.0.7:4870"]
            data_dir = "/srv/mango"
            "#,
        )
        .unwrap();
        assert_eq!(file.bind.unwrap().len(), 2);
        assert_eq!(file.data_dir.unwrap(), Path::new("/srv/mango"));
    }

    #[test]
    fn a_misspelled_key_is_an_error() {
        assert!(toml::from_str::<ConfigFile>("binds = []").is_err());
    }
}
