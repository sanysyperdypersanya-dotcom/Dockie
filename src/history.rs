//! Browsing history (`history.txt`): a local, human-readable text document.
//! Entries are stored oldest first; one visit per line:
//! `YYYY-MM-DDTHH:MM:SSZ<TAB>title<TAB>url`. The old JSON file `history.json`
//! is migrated once when `history.txt` does not exist yet.

use crate::datetime::{format_iso_utc, parse_iso_utc};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

pub const MAX_ENTRIES: usize = 10_000;
/// Text file with the browser history (one visit per line).
pub const HISTORY_FILE: &str = "history.txt";
/// Legacy JSON history, read only for the one-time migration.
pub const LEGACY_FILE: &str = "history.json";

const HEADER: &str = "# Dockie history — локальна історія відвідувань\n\
# Один рядок = одне відвідування: час (UTC, ISO 8601) <TAB> назва <TAB> URL\n";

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
    /// Missing file gives an empty history. When the text file does not exist
    /// yet but a legacy `history.json` sits next to it, the old entries are
    /// migrated into `history.txt` and returned.
    pub fn load_from(path: &Path) -> Self {
        let mut entries = match std::fs::read_to_string(path) {
            Ok(text) => parse_text(strip_bom(&text)),
            Err(_) => {
                let legacy = path.with_file_name(LEGACY_FILE);
                let migrated = std::fs::read_to_string(&legacy)
                    .ok()
                    .and_then(|text| serde_json::from_str::<History>(strip_bom(&text)).ok())
                    .map(|history| history.entries)
                    .unwrap_or_default();
                if migrated.is_empty() {
                    Vec::new()
                } else {
                    let history = History { entries: migrated };
                    let _ = history.save_to(path);
                    history.entries
                }
            },
        };
        if entries.len() > MAX_ENTRIES {
            let extra = entries.len() - MAX_ENTRIES;
            entries.drain(0..extra);
        }
        History { entries }
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        crate::write_text_atomic(path, &self.format_text())
    }

    /// The text document written to `history.txt`.
    pub fn format_text(&self) -> String {
        let mut out = String::from(HEADER);
        for entry in &self.entries {
            out.push_str(&format_iso_utc(entry.visited_at));
            out.push('\t');
            out.push_str(&escape_field(&entry.title));
            out.push('\t');
            out.push_str(&escape_field(&entry.url));
            out.push('\n');
        }
        out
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

fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// Parses the text form produced by [`History::format_text`]. Comment lines
/// (starting with `#`), blank lines and damaged lines are skipped.
pub fn parse_text(text: &str) -> Vec<HistoryEntry> {
    let mut entries = Vec::new();
    for line in strip_bom(text).lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut fields = line.splitn(3, '\t');
        let (Some(time), Some(title), Some(url)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let Some(visited_at) = parse_iso_utc(time.trim()) else {
            continue;
        };
        let url = unescape_field(url.trim_end_matches('\r'));
        if url.is_empty() {
            continue;
        }
        entries.push(HistoryEntry {
            url,
            title: unescape_field(title),
            visited_at,
        });
    }
    entries
}

fn escape_field(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}

fn unescape_field(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('\\') => out.push('\\'),
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            },
            None => out.push('\\'),
        }
    }
    out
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
    fn text_format_is_readable_and_roundtrips() {
        let mut history = History::default();
        history.record("https://a.example/", "A", 1_700_000_000);
        history.record("https://b.example/", "B", 1_700_000_100);
        let text = history.format_text();
        assert!(text.starts_with("# Dockie history"));
        assert!(text.contains("2023-11-14T22:13:20Z\tA\thttps://a.example/\n"));
        assert_eq!(parse_text(&text), history.entries());
    }

    #[test]
    fn escapes_tabs_newlines_and_backslashes() {
        let mut history = History::default();
        let title = "A\tB\nC\\D\rE";
        let url = "https://example.test/path?q=a\\b";
        assert!(history.record(url, title, 1_700_000_000));
        let text = history.format_text();
        // The visit occupies exactly one line; raw tabs stay only as field separators.
        assert_eq!(text.lines().count(), 3);
        let parsed = parse_text(&text);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].title, title);
        assert_eq!(parsed[0].url, url);
        assert_eq!(parsed[0].visited_at, 1_700_000_000);
    }

    #[test]
    fn corrupt_lines_and_comments_are_skipped() {
        let text = "\
# comment\n\
\n\
not-a-line\n\
2023-13-01T00:00:00Z\tBad\t.jpg\thttps://bad.example/\n\
2023-11-14T22:13:20Z\tGood\thttps://good.example/\n\
2023-11-15T00:00:00Z\tNo url\n\
2023-11-16T00:00:00Z\t\t\n";
        let entries = parse_text(text);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "Good");
        assert_eq!(entries[0].url, "https://good.example/");
        assert_eq!(entries[0].visited_at, 1_700_000_000);
    }

    #[test]
    fn save_load_roundtrip_and_corrupt_file() {
        let dir = crate::test_dir("history");
        let path = dir.join(HISTORY_FILE);
        let mut history = History::default();
        history.record("https://a.example/", "A", 10);
        history.save_to(&path).unwrap();
        let loaded = History::load_from(&path);
        assert_eq!(loaded.entries(), history.entries());

        std::fs::write(&path, "this is not history").unwrap();
        assert!(History::load_from(&path).is_empty());

        // Corrupt file is replaced on the next save.
        history.save_to(&path).unwrap();
        assert_eq!(History::load_from(&path).len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn legacy_json_history_is_migrated_once() {
        let dir = crate::test_dir("history-migrate");
        let txt = dir.join(HISTORY_FILE);
        let legacy = dir.join(LEGACY_FILE);
        let old = History {
            entries: vec![
                HistoryEntry {
                    url: "https://old.example/".into(),
                    title: "Old".into(),
                    visited_at: 1_700_000_000,
                },
                HistoryEntry {
                    url: "https://older.example/".into(),
                    title: "Older".into(),
                    visited_at: 1_699_000_000,
                },
            ],
        };
        std::fs::write(&legacy, serde_json::to_string_pretty(&old).unwrap()).unwrap();

        let loaded = History::load_from(&txt);
        assert_eq!(loaded.entries(), old.entries());
        assert!(txt.exists(), "migration writes history.txt");
        assert!(std::fs::read_to_string(&txt).unwrap().contains("https://old.example/"));

        // Once history.txt exists, the legacy JSON is ignored.
        std::fs::write(&legacy, r#"{"entries":[{"url":"https://other.example/","title":"Other","visited_at":1}]}"#).unwrap();
        let again = History::load_from(&txt);
        assert_eq!(again.entries(), old.entries());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn bom_prefixed_text_and_legacy_json_are_accepted() {
        // Notepad and PowerShell 5 can save UTF-8 files with a BOM.
        let text = format!("\u{feff}{}", {
            let mut h = History::default();
            h.record("https://bom.example/", "Bom", 1_700_000_000);
            h.format_text()
        });
        let parsed = parse_text(&text);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].url, "https://bom.example/");

        let dir = crate::test_dir("history-bom");
        let txt = dir.join(HISTORY_FILE);
        let legacy = dir.join(LEGACY_FILE);
        let json = r#"{"entries":[{"url":"https://legacy.example/","title":"Legacy","visited_at":1700000000}]}"#;
        std::fs::write(&legacy, format!("\u{feff}{json}")).unwrap();
        let loaded = History::load_from(&txt);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded.entries()[0].url, "https://legacy.example/");
        assert!(txt.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn oversized_text_file_keeps_newest_entries() {
        let dir = crate::test_dir("history-big");
        let path = dir.join(HISTORY_FILE);
        let mut text = String::from(HEADER);
        for i in 0..(MAX_ENTRIES + 3) {
            text.push_str(&format!("2023-11-14T22:13:20Z\tT\thttps://example.test/{i}\n"));
        }
        std::fs::write(&path, text).unwrap();
        let loaded = History::load_from(&path);
        assert_eq!(loaded.len(), MAX_ENTRIES);
        assert_eq!(loaded.entries()[0].url, "https://example.test/3");
        assert_eq!(
            loaded.entries()[MAX_ENTRIES - 1].url,
            format!("https://example.test/{}", MAX_ENTRIES + 2)
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
