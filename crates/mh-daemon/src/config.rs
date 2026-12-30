use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, ensure};
use mh_protocol::envelope::BUILD;
use mh_update::paths;
use serde::Deserialize;

use crate::auth;
use crate::tailscale::TailscaleMode;
use crate::update::UpdateConfig;

pub const DEFAULT_PORT: u16 = 4870;
const DEFAULT_UPDATE_MINUTES: u64 = 15;
const TRIAL: Duration = Duration::from_secs(60);
const QUIET: Duration = Duration::from_secs(60);

pub struct Config {
    pub bind: Vec<SocketAddr>,
    pub public_url: Option<String>,
    pub tailscale: TailscaleMode,
    pub data_dir: PathBuf,
    pub token: String,
    pub build: String,
    pub connectors: mh_connectors::Options,
    pub update: Option<UpdateConfig>,
    pub runtime: mh_runtime::Options,
    pub push: Option<mh_push::Relay>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ConfigFile {
    bind: Option<Vec<SocketAddr>>,
    public_url: Option<String>,
    data_dir: Option<PathBuf>,
    update: Option<UpdateSection>,
    push: Option<PushSection>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PushSection {
    url: String,
    token_file: PathBuf,
}

impl PushSection {
    fn resolve(self) -> anyhow::Result<mh_push::Relay> {
        let token = std::fs::read_to_string(&self.token_file)
            .with_context(|| format!("cannot read {}", self.token_file.display()))?;
        Ok(mh_push::Relay::new(self.url, token.trim()))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateSection {
    feed: String,
    key: Option<String>,
    every_minutes: Option<u64>,
}

impl UpdateSection {
    fn resolve(self, config_file: Option<&Path>) -> anyhow::Result<UpdateConfig> {
        let key = self.key.as_deref().or(mh_update::PUBLIC_KEY);
        let minutes = self.every_minutes.unwrap_or(DEFAULT_UPDATE_MINUTES).max(1);
        Ok(UpdateConfig {
            feed: self.feed.parse()?,
            key: key.context("update.key is not set")?.parse()?,
            every: Duration::from_secs(minutes * 60),
            trial: TRIAL,
            quiet: QUIET,
            check_args: config_file.map_or_else(Vec::new, |path| {
                vec!["--config".into(), path.as_os_str().into()]
            }),
        })
    }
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
        let bind = file
            .bind
            .unwrap_or_else(|| vec![(Ipv4Addr::LOCALHOST, DEFAULT_PORT).into()]);
        let tailscale = tailscale_mode_for(&bind, file.public_url.as_deref());
        Ok(Self {
            bind,
            public_url: file.public_url,
            tailscale,
            data_dir: file
                .data_dir
                .or_else(paths::data_dir)
                .context("HOME is not set")?,
            token: auth::load_or_create_token(&config_dir.join("token"))?,
            build: BUILD.into(),
            connectors: mh_connectors::Options::from_env(),
            update: file.update.map(|update| update.resolve(path)).transpose()?,
            runtime: mh_runtime::Options::default(),
            push: file.push.map(PushSection::resolve).transpose()?,
        })
    }
}

fn tailscale_mode_for(bind: &[SocketAddr], public_url: Option<&str>) -> TailscaleMode {
    let has_explicit_remote_bind = bind.iter().any(|addr| !addr.ip().is_loopback());
    if public_url.is_none() && !has_explicit_remote_bind {
        TailscaleMode::Auto
    } else {
        TailscaleMode::Disabled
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
    fn a_push_relay_reads_its_token_from_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let token = dir.path().join("push-token");
        let section = format!(
            "[push]\nurl = 'https://a.ts.net/push'\ntoken_file = '{}'",
            token.display()
        );
        let resolve = || {
            toml::from_str::<ConfigFile>(&section)
                .unwrap()
                .push
                .unwrap()
                .resolve()
        };
        assert!(resolve().is_err());
        std::fs::write(&token, "secret\n").unwrap();
        assert!(resolve().is_ok());
        assert!(toml::from_str::<ConfigFile>("[push]\nurl = 'https://a.ts.net/push'").is_err());
    }

    #[test]
    fn updates_need_a_feed_and_a_valid_key() {
        let key = mh_update::SecretKey::generate().unwrap().public();
        let resolve = |text: &str| {
            let file: ConfigFile = toml::from_str(text).unwrap();
            file.update.unwrap().resolve(Some(Path::new("/x.toml")))
        };
        let update = resolve(&format!("[update]\nfeed = '/srv/feed'\nkey = '{key}'")).unwrap();
        assert_eq!(update.feed, mh_update::Source::Folder("/srv/feed".into()));
        assert_eq!(update.key, key);
        assert_eq!(update.every, Duration::from_secs(15 * 60));
        assert_eq!(update.check_args, ["--config", "/x.toml"]);
        assert!(resolve("[update]\nfeed = '/srv/feed'\nkey = 'abc'").is_err());
        assert!(toml::from_str::<ConfigFile>("[update]\nkey = 'abc'").is_err());
    }

    #[test]
    fn a_misspelled_key_is_an_error() {
        assert!(toml::from_str::<ConfigFile>("binds = []").is_err());
    }

    #[test]
    fn tailscale_auto_mode_respects_explicit_remote_bind_and_public_url() {
        let dir = tempfile::tempdir().unwrap();
        let mode_for = |toml_text: &str| {
            let path = dir.path().join("daemon.toml");
            std::fs::write(&path, toml_text).unwrap();
            let file = read(&path).unwrap();
            let bind = file
                .bind
                .unwrap_or_else(|| vec![(Ipv4Addr::LOCALHOST, DEFAULT_PORT).into()]);
            match tailscale_mode_for(&bind, file.public_url.as_deref()) {
                TailscaleMode::Auto => "auto",
                TailscaleMode::Disabled => "disabled",
                TailscaleMode::Custom(_) => "custom",
            }
        };

        assert_eq!(mode_for(""), "auto");
        assert_eq!(mode_for(r#"bind = ["127.0.0.1:4870"]"#), "auto");
        assert_eq!(mode_for(r#"bind = ["[::1]:4870"]"#), "auto");
        assert_eq!(
            mode_for(r#"bind = ["127.0.0.1:4870", "100.117.74.1:4870"]"#),
            "disabled"
        );
        assert_eq!(mode_for(r#"bind = ["0.0.0.0:4870"]"#), "disabled");
        assert_eq!(
            mode_for(r#"public_url = "https://my-mac.tail1234.ts.net""#),
            "disabled"
        );
    }
}
