use std::env;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};

const BROWSERS: [&str; 5] = [
    "google-chrome-stable",
    "google-chrome",
    "chromium",
    "chromium-browser",
    "chrome",
];

#[derive(Clone, Debug)]
pub struct Programs {
    pub xvfb: PathBuf,
    pub browser: PathBuf,
    pub voxl: PathBuf,
}

impl Programs {
    pub fn find() -> Result<Self> {
        Ok(Self {
            xvfb: on_path("Xvfb").ok_or(Error::Missing("Xvfb"))?,
            browser: chosen("MANGO_HARNESS_BROWSER")
                .or_else(|| BROWSERS.into_iter().find_map(on_path))
                .ok_or(Error::Missing("Chromium"))?,
            voxl: chosen("MANGO_HARNESS_VOXL")
                .or_else(|| bundled("voxl"))
                .or_else(|| on_path("voxl"))
                .ok_or(Error::Missing("voxl"))?,
        })
    }
}

fn chosen(variable: &str) -> Option<PathBuf> {
    env::var_os(variable).map(PathBuf::from)
}

fn bundled(name: &str) -> Option<PathBuf> {
    let path = env::current_exe().ok()?.with_file_name(name);
    path.is_file().then_some(path)
}

fn on_path(name: &str) -> Option<PathBuf> {
    find_in(env::split_paths(&env::var_os("PATH")?), name)
}

fn find_in(dirs: impl Iterator<Item = PathBuf>, name: &str) -> Option<PathBuf> {
    dirs.map(|dir| dir.join(name))
        .find(|path| Path::is_file(path))
}
