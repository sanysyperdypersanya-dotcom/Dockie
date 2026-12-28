//! Persisted session state (`session.json`): open tabs in the top strip,
//! stored tabs in container shelves, pause state and the active tab.
//! Restored on the next start, like a local volume.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SessionTab {
    /// Page URL; empty for the built-in start page ("Нова вкладка").
    pub url: String,
    /// True when an open tab is paused (ignored for stored tabs).
    pub paused: bool,
    /// Saved title of a stored tab.
    pub title: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SessionContainer {
    pub name: String,
    pub collapsed: bool,
    pub tabs: Vec<SessionTab>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SessionState {
    /// Legacy flat list; migrated into open tabs on load.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<SessionTab>,
    /// Container shelves with stored tabs.
    pub containers: Vec<SessionContainer>,
    /// Open tabs in top strip order.
    pub open: Vec<SessionTab>,
    /// Index of the active open tab.
    pub active: usize,
}

/// Raw file shape used only on load so we can tell an old file (no `open`
/// field) from the new format.
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawSession {
    tabs: Vec<SessionTab>,
    containers: Vec<SessionContainer>,
    open: Option<Vec<SessionTab>>,
    active: usize,
}

fn clamp_active(active: usize, open_len: usize) -> usize {
    if open_len == 0 {
        0
    } else {
        active.min(open_len - 1)
    }
}

fn clear_stored_pause(containers: &mut [SessionContainer]) {
    for container in containers {
        for tab in &mut container.tabs {
            tab.paused = false;
        }
    }
}

impl SessionState {
    /// Missing or corrupted file gives an empty session.
    ///
    /// Old files without `open`:
    /// - containers with tabs migrate into open tabs (flat container/tab
    ///   order, keeping `paused` and `active`) and keep copies of those tabs
    ///   as stored tabs in the same containers;
    /// - a legacy flat `tabs` list becomes open tabs only.
    ///
    /// `active` is clamped to the number of open tabs.
    pub fn load_from(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let Ok(raw) = serde_json::from_str::<RawSession>(&text) else {
            return Self::default();
        };
        let mut containers = raw.containers;
        let (open, active) = match raw.open {
            Some(open) => {
                clear_stored_pause(&mut containers);
                let active = clamp_active(raw.active, open.len());
                (open, active)
            },
            None => {
                let open = if !containers.is_empty() {
                    containers
                        .iter()
                        .flat_map(|container| container.tabs.iter().cloned())
                        .collect::<Vec<_>>()
                } else {
                    raw.tabs
                };
                clear_stored_pause(&mut containers);
                let active = clamp_active(raw.active, open.len());
                (open, active)
            },
        };
        Self {
            tabs: Vec::new(),
            containers,
            open,
            active,
        }
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        crate::write_json_atomic(path, self)
    }

    pub fn total_tabs(&self) -> usize {
        self.open.len()
            + self
                .containers
                .iter()
                .map(|container| container.tabs.len())
                .sum::<usize>()
    }

    pub fn is_empty(&self) -> bool {
        self.total_tabs() == 0
    }

    /// Number of open tabs that are not paused.
    pub fn running(&self) -> usize {
        self.open.iter().filter(|tab| !tab.paused).count()
    }

    /// Number of paused open tabs.
    pub fn paused(&self) -> usize {
        self.open.iter().filter(|tab| tab.paused).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(url: &str, paused: bool, title: &str) -> SessionTab {
        SessionTab {
            url: url.into(),
            paused,
            title: title.into(),
        }
    }

    #[test]
    fn missing_and_corrupt_files_give_empty_session() {
        let dir = crate::test_dir("session");
        let path = dir.join("session.json");
        assert!(SessionState::load_from(&path).is_empty());
        std::fs::write(&path, "not json at all").unwrap();
        assert!(SessionState::load_from(&path).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn new_format_roundtrip_keeps_open_stored_active_and_pause() {
        let dir = crate::test_dir("session-open-stored");
        let path = dir.join("session.json");
        let session = SessionState {
            tabs: vec![],
            containers: vec![SessionContainer {
                name: "Робота".into(),
                collapsed: true,
                tabs: vec![tab("https://stored/", false, "Stored")],
            }],
            open: vec![tab("https://open/", true, ""), tab("", false, "")],
            active: 1,
        };
        session.save_to(&path).unwrap();
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(raw.contains("\"open\""));
        assert!(raw.contains("\"Stored\""));
        assert_eq!(SessionState::load_from(&path), session);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn old_containers_migrate_to_open_tabs_plus_stored_copies() {
        let dir = crate::test_dir("session-migrate-containers");
        let path = dir.join("session.json");
        std::fs::write(
            &path,
            r#"{"containers":[
                {"name":"A","collapsed":true,"tabs":[{"url":"https://a/","paused":true}]},
                {"name":"B","tabs":[{"url":"https://b/"},{"url":"https://c/"}]}
            ],"active":2}"#,
        )
        .unwrap();
        let s = SessionState::load_from(&path);
        assert_eq!(
            s.open.iter().map(|t| t.url.as_str()).collect::<Vec<_>>(),
            vec!["https://a/", "https://b/", "https://c/"]
        );
        assert!(s.open[0].paused);
        assert!(!s.open[1].paused);
        assert_eq!(s.active, 2);
        assert_eq!(s.containers.len(), 2);
        assert!(s.containers[0].collapsed);
        assert_eq!(s.containers[0].tabs.len(), 1);
        assert_eq!(s.containers[1].tabs.len(), 2);
        assert!(s.containers[0].tabs.iter().all(|t| !t.paused));
        assert_eq!(s.containers[1].tabs[1].url, "https://c/");
        assert_eq!(s.total_tabs(), 6);
        assert_eq!(s.running(), 2);
        assert_eq!(s.paused(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn flat_legacy_session_becomes_open_tabs_without_container_copies() {
        let dir = crate::test_dir("session-migrate-flat");
        let path = dir.join("session.json");
        std::fs::write(
            &path,
            r#"{"tabs":[{"url":"https://a/","paused":true},{"url":"https://b/"}],"active":1}"#,
        )
        .unwrap();
        let s = SessionState::load_from(&path);
        assert_eq!(s.open.len(), 2);
        assert!(s.open[0].paused);
        assert_eq!(s.active, 1);
        assert!(s.containers.is_empty());
        assert_eq!(s.total_tabs(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn active_is_clamped_by_open_tabs_not_stored_tabs() {
        let dir = crate::test_dir("session-clamp-open");
        let path = dir.join("session.json");
        std::fs::write(
            &path,
            r#"{"open":[{"url":"https://a/"},{"url":"https://b/"}],
                "containers":[{"name":"A","tabs":[{"url":"https://stored/"}]}],
                "active":99}"#,
        )
        .unwrap();
        assert_eq!(SessionState::load_from(&path).active, 1);

        std::fs::write(
            &path,
            r#"{"open":[],"containers":[{"name":"A","tabs":[{"url":"https://stored/"}]}],"active":5}"#,
        )
        .unwrap();
        let stored_only = SessionState::load_from(&path);
        assert_eq!(stored_only.active, 0);
        assert!(!stored_only.is_empty());
        assert_eq!(stored_only.total_tabs(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn new_format_ignores_legacy_tabs_and_clears_stored_pause() {
        let dir = crate::test_dir("session-new-ignores-legacy");
        let path = dir.join("session.json");
        std::fs::write(
            &path,
            r#"{"tabs":[{"url":"https://legacy/"}],
                "open":[{"url":"https://open/"}],
                "containers":[{"name":"A","tabs":[{"url":"https://stored/","paused":true}]}],
                "active":0}"#,
        )
        .unwrap();
        let s = SessionState::load_from(&path);
        assert_eq!(s.open.len(), 1);
        assert_eq!(s.open[0].url, "https://open/");
        assert!(!s.containers[0].tabs[0].paused);
        let _ = std::fs::remove_dir_all(dir);
    }
}
