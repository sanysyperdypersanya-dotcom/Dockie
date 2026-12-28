//! User preferences (`prefs.json`).

use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

pub const DEFAULT_SEARCH_URL: &str = "https://duckduckgo.com/?q={query}";

/// Search engines offered on the settings page: (name, URL template).
pub const SEARCH_PRESETS: &[(&str, &str)] = &[
    ("DuckDuckGo", "https://duckduckgo.com/?q={query}"),
    ("Google", "https://www.google.com/search?q={query}"),
    ("Bing", "https://www.bing.com/search?q={query}"),
    ("Brave", "https://search.brave.com/search?q={query}"),
    ("Startpage", "https://www.startpage.com/sp/search?query={query}"),
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Prefs {
    /// Search engine template; `{query}` is replaced with the encoded query.
    pub search_url: String,
    /// Run each page in a separate process (Servo `Opts::multiprocess`).
    pub multiprocess: bool,
    /// Restore the previous session's tabs on start instead of a fresh start page.
    pub restore_session: bool,
    /// Record visited pages into `history.txt`.
    pub save_history: bool,
    /// The Ship sidebar is collapsed (hidden behind the toolbar toggle).
    pub sidebar_collapsed: bool,
    /// Block ad/tracker subresource requests using the local filter list.
    pub adblock_enabled: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            search_url: DEFAULT_SEARCH_URL.to_string(),
            multiprocess: true,
            restore_session: true,
            save_history: true,
            sidebar_collapsed: false,
            adblock_enabled: true,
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
        prefs.search_url = normalize_search_template(&prefs.search_url)
            .unwrap_or_else(|| DEFAULT_SEARCH_URL.to_string());
        prefs
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        crate::write_json_atomic(path, self)
    }
}

/// Trims a search URL template and checks that it is an http(s) URL with a
/// `{query}` placeholder. Returns the cleaned template or `None`.
pub fn normalize_search_template(input: &str) -> Option<String> {
    let trimmed = input.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return None;
    }
    if !trimmed.contains("{query}") {
        return None;
    }
    Some(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_duckduckgo_multiprocess_and_local_first() {
        let prefs = Prefs::default();
        assert_eq!(prefs.search_url, "https://duckduckgo.com/?q={query}");
        assert!(prefs.multiprocess);
        assert!(prefs.restore_session);
        assert!(prefs.save_history);
        assert!(!prefs.sidebar_collapsed);
        assert!(prefs.adblock_enabled);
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
        assert!(prefs.restore_session);
        assert!(prefs.save_history);
        assert!(!prefs.sidebar_collapsed);
        assert!(prefs.adblock_enabled);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn old_prefs_without_adblock_field_enable_adblock_by_default() {
        let dir = crate::test_dir("prefs-old-no-adblock");
        let path = dir.join("prefs.json");
        std::fs::write(
            &path,
            r#"{"search_url":"https://duckduckgo.com/?q={query}","multiprocess":false,"restore_session":true,"save_history":true,"sidebar_collapsed":false}"#,
        )
        .unwrap();
        assert!(Prefs::load_from(&path).adblock_enabled);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn invalid_search_url_in_file_falls_back_to_default() {
        let dir = crate::test_dir("prefs-bad-search");
        let path = dir.join("prefs.json");
        for bad in ["", "   ", "not a url", "https://example.org/without-placeholder", "ftp://x/{query}"] {
            std::fs::write(&path, format!(r#"{{"search_url": {}}}"#, serde_json::to_string(bad).unwrap())).unwrap();
            let prefs = Prefs::load_from(&path);
            assert_eq!(prefs.search_url, DEFAULT_SEARCH_URL, "bad template {bad:?}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = crate::test_dir("prefs-save");
        let path = dir.join("nested").join("prefs.json");
        let prefs = Prefs {
            search_url: "https://example.org/find?q={query}".into(),
            multiprocess: false,
            restore_session: false,
            save_history: false,
            sidebar_collapsed: true,
            adblock_enabled: false,
        };
        prefs.save_to(&path).unwrap();
        assert_eq!(Prefs::load_from(&path), prefs);
        // Saving again overwrites the file.
        prefs.save_to(&path).unwrap();
        assert_eq!(Prefs::load_from(&path), prefs);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn presets_are_valid_templates() {
        for (name, template) in SEARCH_PRESETS {
            assert!(!name.is_empty());
            assert_eq!(normalize_search_template(template).as_deref(), Some(*template));
        }
        assert!(SEARCH_PRESETS.iter().any(|(_, template)| *template == DEFAULT_SEARCH_URL));
    }

    #[test]
    fn normalizes_only_http_templates_with_query_placeholder() {
        assert_eq!(
            normalize_search_template("  https://example.org/search?q={query}&lang=uk  "),
            Some("https://example.org/search?q={query}&lang=uk".to_string())
        );
        assert_eq!(normalize_search_template("http://localhost:8080/?q={query}"), Some("http://localhost:8080/?q={query}".into()));
        assert_eq!(normalize_search_template("https://example.org/search"), None);
        assert_eq!(normalize_search_template("https://example.org/{query}").as_deref(), Some("https://example.org/{query}"));
        assert_eq!(normalize_search_template("javascript:{query}"), None);
        assert_eq!(normalize_search_template(""), None);
    }
}
