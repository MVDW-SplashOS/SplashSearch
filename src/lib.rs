//! Finds files by their name, the words in them, and what can be seen in
//! pictures and films. [`scan`] looks at each file once and keeps what it
//! found ([`store`]); [`query`] answers from that. Nothing leaves the computer.

pub mod again;
pub mod content;
pub mod eye;
pub mod film;
pub mod picture;
pub mod query;
pub mod scan;
pub mod serve;
pub mod store;
pub mod tags;
pub mod tokens;
pub mod walk;

pub use splash_search_client::Settings;
use std::path::{Path, PathBuf};

pub fn models() -> PathBuf {
    std::env::var_os("SPLASH_SEARCH_MODELS").map_or("/usr/share/splash-search".into(), PathBuf::from)
}

/// Without it, or when nobody wants it, everything is still found by name,
/// words and tags.
pub fn eyes() -> bool {
    Settings::load().see && models().join(scan::EYE).exists()
}

fn dir(name: &str, or: &str) -> PathBuf {
    let from = |v: &str| std::env::var_os(v).map(PathBuf::from).filter(|p| p.is_absolute());
    from(name).unwrap_or_else(|| from("HOME").unwrap_or("/".into()).join(or)).join("splash-search")
}

/// Where the index is: it took long to make, so it is no cache.
pub fn data() -> PathBuf {
    dir("XDG_DATA_HOME", ".local/share")
}

/// Small pictures of what was found.
pub fn cache() -> PathBuf {
    dir("XDG_CACHE_HOME", ".cache")
}

pub fn private_dir(p: &Path) -> Result<(), String> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(p).map_err(|e| format!("{}: {e}", p.display()))
}
