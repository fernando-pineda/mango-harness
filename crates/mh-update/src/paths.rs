use std::path::PathBuf;

pub fn config_dir() -> Option<PathBuf> {
    under_home(".config/mango-harness")
}

pub fn data_dir() -> Option<PathBuf> {
    under_home(".local/share/mango-harness")
}

pub fn token_file() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("token"))
}

fn under_home(path: &str) -> Option<PathBuf> {
    std::env::home_dir().map(|home| home.join(path))
}
