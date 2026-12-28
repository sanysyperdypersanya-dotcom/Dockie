//! Browsing history (`history.json`). Entries are stored oldest first.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

pub const MAX_ENTRIES: usize = 10_000;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    /// Unix time in seconds.
    pub visited_at: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    entries: Vec<HistoryEntry>,
}

impl History {
    /// Missing or corrupted file gives an empty history.
    pub fn load_from(path: &Path) -> Self {
        let mut history: History = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        if history.entries.len() > MAX_ENTRIES {
            let extra = history.entries.len() - MAX_ENTRIES;
            history.entries.drain(0..extra);
        }
        history
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        crate::write_json_atomic(path, self)
    }

    /// Records a visit to an http(s) page. Revisiting a URL moves it to the
    /// newest position instead of creating a duplicate. Returns true if recorded.
    pub fn record(&mut self, url: &str, title: &str, visited_at: u64) -> bool {
        if !is_web_url(url) {
            return false;
        }
        self.entries.retain(|entry| entry.url != url);
        self.entries.push(HistoryEntry {
            url: url.to_string(),
            title: title.trim().to_string(),
            visited_at,
        });
        if self.entries.len() > MAX_ENTRIES {
            let extra = self.entries.len() - MAX_ENTRIES;
            self.entries.drain(0..extra);
        }
        true
    }

    /// Updates the title of an already recorded page (for example when the
    /// title arrives after the load completed). Returns true if changed.
    pub fn update_title(&mut self, url: &str, title: &str) -> bool {
        let title = title.trim();
        if title.is_empty() {
            return false;
        }
        if let Some(entry) = self.entries.iter_mut().rev().find(|entry| entry.url == url) {
            if entry.title != title {
                entry.title = title.to_string();
                return true;
            }
        }
        false
    }

    /// Oldest first, newest last.
    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

pub fn is_web_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_dedupes_and_moves_to_newest() {
        let mut history = History::default();
        assert!(history.record("https://a.example/", "A", 1));
        assert!(history.record("https://b.example/", "B", 2));
        assert!(history.record("https://a.example/", "A new", 3));
        let urls: Vec<&str> = history.entries().iter().map(|e| e.url.as_str()).collect();
        assert_eq!(urls, ["https://b.example/", "https://a.example/"]);
        assert_eq!(history.entries()[1].title, "A new");
        assert_eq!(history.entries()[1].visited_at, 3);
    }

    #[test]
    fn non_web_urls_are_not_recorded() {
        let mut history = History::default();
        assert!(!history.record("data:text/html,hi", "Start", 1));
        assert!(!history.record("about:blank", "", 1));
        assert!(!history.record("file:///C:/x", "File", 1));
        assert!(!history.record("", "Empty", 1));
        assert!(history.is_empty());
    }

    #[test]
    fn length_is_capped_dropping_oldest() {
        let mut history = History::default();
        for i in 0..(MAX_ENTRIES + 5) {
            history.record(&format!("https://example.test/{i}"), "T", i as u64);
        }
        assert_eq!(history.len(), MAX_ENTRIES);
        assert_eq!(history.entries()[0].url, "https://example.test/5");
        assert_eq!(
            history.entries()[MAX_ENTRIES - 1].url,
            format!("https://example.test/{}", MAX_ENTRIES + 4)
        );
    }

    #[test]
    fn update_title_changes_existing_entry_only() {
        let mut history = History::default();
        history.record("https://a.example/", "", 1);
        assert!(history.update_title("https://a.example/", "Title"));
        assert_eq!(history.entries()[0].title, "Title");
        assert!(!history.update_title("https://a.example/", "  "));
        assert!(!history.update_title("https://missing.example/", "X"));
    }

    #[test]
    fn save_load_roundtrip_and_corrupt_file() {
        let dir = crate::test_dir("history");
        let path = dir.join("history.json");
        let mut history = History::default();
        history.record("https://a.example/", "A", 10);
        history.save_to(&path).unwrap();
        let loaded = History::load_from(&path);
        assert_eq!(loaded.entries(), history.entries());

        std::fs::write(&path, "this is not json").unwrap();
        assert!(History::load_from(&path).is_empty());

        // Corrupt file is replaced on the next save.
        history.save_to(&path).unwrap();
        assert_eq!(History::load_from(&path).len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn oversized_file_is_truncated_on_load() {
        let dir = crate::test_dir("history-big");
        let path = dir.join("history.json");
        let entries: Vec<HistoryEntry> = (0..(MAX_ENTRIES + 3))
            .map(|i| HistoryEntry {
                url: format!("https://example.test/{i}"),
                title: String::new(),
                visited_at: i as u64,
            })
            .collect();
        let json = serde_json::to_string(&History { entries }).unwrap();
        std::fs::write(&path, json).unwrap();
        let loaded = History::load_from(&path);
        assert_eq!(loaded.len(), MAX_ENTRIES);
        assert_eq!(loaded.entries()[0].url, "https://example.test/3");
        let _ = std::fs::remove_dir_all(dir);
    }
}
