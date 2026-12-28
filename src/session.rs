//! Persisted session state (`session.json`): the open containers and which of
//! them are paused. Restored on the next start, like a local volume.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionTab {
    /// Page URL; empty for the built-in start page ("Нова вкладка").
    #[serde(default)]
    pub url: String,
    /// True when the container was paused.
    #[serde(default)]
    pub paused: bool,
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
    /// Legacy flat list; migrated into a default container on load.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<SessionTab>,
    pub containers: Vec<SessionContainer>,
    /// Index of the active tab across all containers, in visual order.
    pub active: usize,
}

impl SessionState {
    /// Missing or corrupted file gives an empty session; an out-of-range
    /// active index is clamped to the last tab. Old flat sessions become one
    /// "container 1" folder.
    pub fn load_from(path: &Path) -> Self {
        let mut session: SessionState = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        if session.containers.is_empty() && !session.tabs.is_empty() {
            let tabs = std::mem::take(&mut session.tabs);
            session.containers.push(SessionContainer {
                name: "container 1".to_string(),
                collapsed: false,
                tabs,
            });
        }
        let total = session.total_tabs();
        if total == 0 {
            session.active = 0;
        } else if session.active >= total {
            session.active = total - 1;
        }
        session
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        crate::write_json_atomic(path, self)
    }

    pub fn total_tabs(&self) -> usize {
        self.containers.iter().map(|container| container.tabs.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.total_tabs() == 0
    }

    /// Number of containers that are not paused.
    pub fn running(&self) -> usize {
        self.containers
            .iter()
            .flat_map(|container| &container.tabs)
            .filter(|tab| !tab.paused)
            .count()
    }

    /// Number of paused containers.
    pub fn paused(&self) -> usize {
        self.containers
            .iter()
            .flat_map(|container| &container.tabs)
            .filter(|tab| tab.paused)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn save_load_roundtrip() {
        let dir = crate::test_dir("session-save");
        let path = dir.join("nested").join("session.json");
        let session = SessionState {
            containers: vec![SessionContainer {
                name: "container 1".into(),
                collapsed: false,
                tabs: vec![
                    SessionTab { url: String::new(), paused: false },
                    SessionTab { url: "https://example.com/".into(), paused: true },
                    SessionTab { url: "https://docs.rs/".into(), paused: false },
                ],
            }],
            tabs: vec![],
            active: 2,
        };
        session.save_to(&path).unwrap();
        assert_eq!(SessionState::load_from(&path), session);
        assert_eq!(session.running(), 2);
        assert_eq!(session.paused(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn legacy_flat_session_becomes_default_container() {
        let dir = crate::test_dir("session-legacy");
        let path = dir.join("session.json");
        std::fs::write(
            &path,
            r#"{"tabs":[{"url":"https://a.example/","paused":true},{"url":"https://b.example/"}],"active":1}"#,
        )
        .unwrap();
        let session = SessionState::load_from(&path);
        assert_eq!(session.containers.len(), 1);
        assert_eq!(session.containers[0].name, "container 1");
        assert!(!session.containers[0].collapsed);
        assert_eq!(session.containers[0].tabs.len(), 2);
        assert!(session.containers[0].tabs[0].paused);
        assert_eq!(session.active, 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn containers_roundtrip_with_collapsed_and_pause() {
        let dir = crate::test_dir("session-containers");
        let path = dir.join("session.json");
        let session = SessionState {
            containers: vec![
                SessionContainer {
                    name: "Робота".into(),
                    collapsed: false,
                    tabs: vec![SessionTab {
                        url: "https://a.example/".into(),
                        paused: false,
                    }],
                },
                SessionContainer {
                    name: "Читання".into(),
                    collapsed: true,
                    tabs: vec![],
                },
            ],
            active: 0,
            tabs: vec![],
        };
        session.save_to(&path).unwrap();
        let loaded = SessionState::load_from(&path);
        assert_eq!(loaded.containers, session.containers);
        assert!(loaded.containers[1].collapsed);
        assert_eq!(loaded.total_tabs(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn active_is_clamped_across_all_containers() {
        let dir = crate::test_dir("session-clamp-containers");
        let path = dir.join("session.json");
        std::fs::write(
            &path,
            r#"{"containers":[
                {"name":"A","tabs":[{"url":"https://a.example/"}]},
                {"name":"B","collapsed":true,"tabs":[{"url":"https://b.example/"}]}
            ],"active":99}"#,
        )
        .unwrap();
        let session = SessionState::load_from(&path);
        assert_eq!(session.total_tabs(), 2);
        assert_eq!(session.active, 1);
        assert!(session.containers[1].collapsed);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn active_index_is_clamped_and_missing_fields_default() {
        let dir = crate::test_dir("session-clamp");
        let path = dir.join("session.json");
        std::fs::write(
            &path,
            r#"{"tabs":[{"url":"https://a.example/"},{"url":"https://b.example/"}],"active":7}"#,
        )
        .unwrap();
        let session = SessionState::load_from(&path);
        assert_eq!(session.total_tabs(), 2);
        assert_eq!(session.containers[0].tabs.len(), 2);
        assert_eq!(session.active, 1);
        assert!(!session.containers[0].tabs[0].paused);
        assert_eq!(session.containers[0].tabs[0].url, "https://a.example/");

        // Empty tab list keeps active at zero.
        std::fs::write(&path, r#"{"tabs":[],"active":5}"#).unwrap();
        assert_eq!(SessionState::load_from(&path).active, 0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
