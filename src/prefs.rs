//! User preferences (`prefs.json`).

use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

pub const DEFAULT_SEARCH_URL: &str = "https://duckduckgo.com/?q={query}";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Prefs {
    /// Search engine template; `{query}` is replaced with the encoded query.
    pub search_url: String,
    /// Run each page in a separate process (Servo `Opts::multiprocess`).
    pub multiprocess: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            search_url: DEFAULT_SEARCH_URL.to_string(),
            multiprocess: true,
        }
    }
}

impl Prefs {
    /// Missing or corrupted file gives the defaults, never an error.
    pub fn load_from(path: &Path) -> Self {
        let mut prefs: Prefs = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        if prefs.search_url.trim().is_empty() {
            prefs.search_url = DEFAULT_SEARCH_URL.to_string();
        }
        prefs
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        crate::write_json_atomic(path, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_duckduckgo_and_multiprocess() {
        let prefs = Prefs::default();
        assert_eq!(prefs.search_url, "https://duckduckgo.com/?q={query}");
        assert!(prefs.multiprocess);
    }

    #[test]
    fn missing_and_corrupt_files_give_defaults() {
        let dir = crate::test_dir("prefs");
        let path = dir.join("prefs.json");
        assert_eq!(Prefs::load_from(&path), Prefs::default());
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Prefs::load_from(&path), Prefs::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn partial_file_keeps_defaults_for_missing_fields() {
        let dir = crate::test_dir("prefs-partial");
        let path = dir.join("prefs.json");
        std::fs::write(&path, r#"{"multiprocess": false}"#).unwrap();
        let prefs = Prefs::load_from(&path);
        assert!(!prefs.multiprocess);
        assert_eq!(prefs.search_url, DEFAULT_SEARCH_URL);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = crate::test_dir("prefs-save");
        let path = dir.join("nested").join("prefs.json");
        let prefs = Prefs {
            search_url: "https://example.org/find?q={query}".into(),
            multiprocess: false,
        };
        prefs.save_to(&path).unwrap();
        assert_eq!(Prefs::load_from(&path), prefs);
        // Saving again overwrites the file.
        prefs.save_to(&path).unwrap();
        assert_eq!(Prefs::load_from(&path), prefs);
        let _ = std::fs::remove_dir_all(dir);
    }
}
