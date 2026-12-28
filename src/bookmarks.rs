//! Bookmarks (`bookmarks.json`). No folders, no tags: a flat list.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    /// Unix time in seconds.
    pub added_at: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Bookmarks {
    items: Vec<Bookmark>,
}

impl Bookmarks {
    /// Missing or corrupted file gives an empty list.
    pub fn load_from(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        crate::write_json_atomic(path, self)
    }

    pub fn items(&self) -> &[Bookmark] {
        &self.items
    }

    pub fn contains(&self, url: &str) -> bool {
        self.items.iter().any(|item| item.url == url)
    }

    /// Adds a bookmark. Returns false if the URL is empty or already present.
    pub fn add(&mut self, url: &str, title: &str, added_at: u64) -> bool {
        if url.is_empty() || self.contains(url) {
            return false;
        }
        let title = title.trim();
        self.items.push(Bookmark {
            url: url.to_string(),
            title: if title.is_empty() {
                url.to_string()
            } else {
                title.to_string()
            },
            added_at,
        });
        true
    }

    pub fn remove(&mut self, url: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.url != url);
        self.items.len() != before
    }

    /// Adds the bookmark if missing, removes it otherwise.
    /// Returns true when the URL is bookmarked afterwards.
    pub fn toggle(&mut self, url: &str, title: &str, added_at: u64) -> bool {
        if self.remove(url) {
            false
        } else {
            self.add(url, title, added_at);
            self.contains(url)
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_adds_and_removes() {
        let mut bookmarks = Bookmarks::default();
        assert!(bookmarks.toggle("https://a.example/", "A", 1));
        assert!(bookmarks.contains("https://a.example/"));
        assert!(!bookmarks.toggle("https://a.example/", "A", 2));
        assert!(!bookmarks.contains("https://a.example/"));
        assert!(bookmarks.is_empty());
    }

    #[test]
    fn add_rejects_duplicates_and_empty_title_falls_back_to_url() {
        let mut bookmarks = Bookmarks::default();
        assert!(bookmarks.add("https://a.example/", "  ", 1));
        assert!(!bookmarks.add("https://a.example/", "Again", 2));
        assert!(!bookmarks.add("", "Empty", 3));
        assert_eq!(bookmarks.len(), 1);
        assert_eq!(bookmarks.items()[0].title, "https://a.example/");
    }

    #[test]
    fn save_load_roundtrip_and_corrupt_file() {
        let dir = crate::test_dir("bookmarks");
        let path = dir.join("bookmarks.json");
        let mut bookmarks = Bookmarks::default();
        bookmarks.add("https://a.example/", "A", 10);
        bookmarks.add("https://b.example/", "B", 20);
        bookmarks.save_to(&path).unwrap();
        let loaded = Bookmarks::load_from(&path);
        assert_eq!(loaded.items(), bookmarks.items());

        std::fs::write(&path, "[broken").unwrap();
        assert!(Bookmarks::load_from(&path).is_empty());

        bookmarks.save_to(&path).unwrap();
        assert_eq!(Bookmarks::load_from(&path).len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }
}
