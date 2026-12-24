use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, bail};
use mh_update::{SecretKey, bundle};

const USAGE: &str = "usage:
  mh-bundle keygen <secret-key-file>
  mh-bundle pubkey <secret-key-file>
  mh-bundle write <secret-key-file> <build> <out-dir> <platform>=<folder>...

A folder holds what the release installs, as packaging/stage.sh and packaging/macos/build-app.sh leave
it. Platforms look like linux-x86_64 and macos-aarch64. Files under the platform 'any' go to every
platform.";

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["keygen", secret] => {
            let key = SecretKey::generate()?;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(secret)
                .with_context(|| format!("cannot create {secret}"))?
                .write_all(key.to_hex().as_bytes())?;
            println!("{}", key.public());
        }
        ["pubkey", secret] => {
            let key: SecretKey = std::fs::read_to_string(secret)
                .with_context(|| format!("cannot read {secret}"))?
                .parse()?;
            println!("{}", key.public());
        }
        ["write", secret, build, out, ref trees @ ..] if !trees.is_empty() => {
            let key: SecretKey = std::fs::read_to_string(secret)
                .with_context(|| format!("cannot read {secret}"))?
                .parse()?;
            let trees = trees
                .iter()
                .map(|tree| {
                    let (platform, folder) = tree.split_once('=').context(USAGE)?;
                    Ok((platform.to_string(), PathBuf::from(folder)))
                })
                .collect::<anyhow::Result<Vec<_>>>()?;
            let release = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
            let signed = bundle::write(out.as_ref(), build, release, &trees, &key)?;
            for file in &signed.manifest().files {
                println!("{} {} {}", file.sha256, file.platform, file.path);
            }
        }
        _ => bail!(USAGE),
    }
    Ok(())
}
