//! What somebody wants to be searched. SplashSettings writes it down, in
//! `~/.config/splash-search/settings.json`.

use serde_json::{json, Value};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// files are looked at, and found by apps
    pub on: bool,
    /// also by what pictures and films show, and the words in pictures
    pub see: bool,
    /// the folders with what is below them
    pub folders: Vec<PathBuf>,
    /// but not these
    pub without: Vec<PathBuf>,
}

fn from(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute())
}

pub fn home() -> PathBuf {
    from("HOME").unwrap_or_else(|| "/".into())
}

fn file() -> PathBuf {
    from("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config")).join("splash-search/settings.json")
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { on: true, see: true, folders: vec![home()], without: vec![] }
    }
}

impl Settings {
    pub fn load() -> Settings {
        std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).map(|v| Settings::parse(&v)).unwrap_or_default()
    }

    fn parse(v: &Value) -> Settings {
        let or = Settings::default();
        let paths = |name: &str| v[name].as_array().map(|a| a.iter().filter_map(Value::as_str).map(PathBuf::from).filter(|p| p.is_absolute()).collect::<Vec<_>>());
        Settings { on: v["on"].as_bool().unwrap_or(or.on), see: v["see"].as_bool().unwrap_or(or.see), folders: paths("folders").unwrap_or(or.folders), without: paths("without").unwrap_or(or.without) }
    }

    /// The scanner reads it when it starts: restart `splash-search.service`.
    pub fn save(&self) -> std::io::Result<()> {
        let to = file();
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let v = json!({"on": self.on, "see": self.see, "folders": self.folders, "without": self.without});
        let new = to.with_extension("new");
        std::fs::write(&new, format!("{v:#}\n"))?;
        std::fs::rename(new, to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_missing_is_as_usual() {
        let p = |t: &str| Settings::parse(&serde_json::from_str(t).unwrap());
        assert_eq!(p("{}"), Settings::default());
        assert_eq!(p(r#"{"on": false, "folders": ["/a", "b", 3], "without": 1}"#), Settings { on: false, folders: vec!["/a".into()], ..Settings::default() });
        assert!(p(r#"{"folders": []}"#).folders.is_empty());
    }
}
