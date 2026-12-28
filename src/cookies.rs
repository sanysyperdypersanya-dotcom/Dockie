//! Persistence format for cookies (`cookies.json`). The engine owns the real
//! cookie jar; the app copies cookies out of it on exit and back in on start.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CookieRecord {
    pub name: String,
    pub value: String,
    /// Empty for a host-only cookie (no `Domain` attribute).
    #[serde(default)]
    pub domain: String,
    #[serde(default = "default_path")]
    pub path: String,
    #[serde(default)]
    pub secure: bool,
    #[serde(default)]
    pub http_only: bool,
    /// "Strict", "Lax", "None" or empty when the attribute was not set.
    #[serde(default)]
    pub same_site: String,
    /// Absolute expiration as Unix time in seconds; `None` for a session cookie.
    #[serde(default)]
    pub expires: Option<i64>,
}

fn default_path() -> String {
    "/".to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SiteCookies {
    /// Site name as reported by the engine, also used as `https://{site}/`
    /// when the cookie is given back to the engine on startup.
    pub site: String,
    #[serde(default)]
    pub cookies: Vec<CookieRecord>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CookieStore {
    pub sites: Vec<SiteCookies>,
}

/// Absolute expiration of a cookie. `Max-Age` wins over `Expires` (RFC 6265).
/// A value `<= now` means the cookie is already expired.
pub fn effective_expiry(now: i64, expires: Option<i64>, max_age: Option<i64>) -> Option<i64> {
    match max_age {
        Some(seconds) => Some(now.saturating_add(seconds)),
        None => expires,
    }
}

impl CookieStore {
    /// Missing or corrupted file gives an empty store.
    pub fn load_from(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        crate::write_json_atomic(path, self)
    }

    /// Drops expired cookies and sites that became empty.
    /// Returns how many cookies were removed.
    pub fn prune_expired(&mut self, now: i64) -> usize {
        let before: usize = self.sites.iter().map(|site| site.cookies.len()).sum();
        for site in &mut self.sites {
            site.cookies
                .retain(|cookie| cookie.expires.is_none_or(|expires| expires > now));
        }
        self.sites.retain(|site| !site.cookies.is_empty());
        let after: usize = self.sites.iter().map(|site| site.cookies.len()).sum();
        before - after
    }

    /// Total number of cookies in the store.
    pub fn len(&self) -> usize {
        self.sites.iter().map(|site| site.cookies.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(name: &str, expires: Option<i64>) -> CookieRecord {
        CookieRecord {
            name: name.into(),
            value: "v".into(),
            domain: String::new(),
            path: "/".into(),
            secure: false,
            http_only: false,
            same_site: String::new(),
            expires,
        }
    }

    #[test]
    fn max_age_wins_over_expires() {
        assert_eq!(effective_expiry(1000, Some(5000), None), Some(5000));
        assert_eq!(effective_expiry(1000, None, Some(60)), Some(1060));
        assert_eq!(effective_expiry(1000, Some(5000), Some(60)), Some(1060));
        assert_eq!(effective_expiry(1000, None, None), None);
        // Max-Age=0 expires immediately; negative max-age too.
        assert_eq!(effective_expiry(1000, Some(5000), Some(0)), Some(1000));
        assert_eq!(effective_expiry(1000, None, Some(-5)), Some(995));
    }

    #[test]
    fn prune_removes_expired_and_keeps_session_cookies() {
        let mut store = CookieStore {
            sites: vec![
                SiteCookies {
                    site: "a.example".into(),
                    cookies: vec![
                        record("session", None),
                        record("future", Some(2000)),
                        record("edge", Some(1000)),
                        record("past", Some(999)),
                    ],
                },
                SiteCookies {
                    site: "b.example".into(),
                    cookies: vec![record("gone", Some(500))],
                },
            ],
        };
        assert_eq!(store.prune_expired(1000), 3);
        assert_eq!(store.sites.len(), 1);
        let names: Vec<&str> = store.sites[0].cookies.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["session", "future"]);
        assert_eq!(store.len(), 2);
    }

    #[test]
    fn save_load_roundtrip_and_corrupt_file() {
        let dir = crate::test_dir("cookies");
        let path = dir.join("cookies.json");
        let store = CookieStore {
            sites: vec![SiteCookies {
                site: "example.com".into(),
                cookies: vec![CookieRecord {
                    name: "sid".into(),
                    value: "abc".into(),
                    domain: "example.com".into(),
                    path: "/".into(),
                    secure: true,
                    http_only: true,
                    same_site: "Lax".into(),
                    expires: Some(1_900_000_000),
                }],
            }],
        };
        store.save_to(&path).unwrap();
        assert_eq!(CookieStore::load_from(&path), store);

        std::fs::write(&path, "{{{{").unwrap();
        let empty = CookieStore::load_from(&path);
        assert!(empty.is_empty());
        assert!(empty.sites.is_empty());

        store.save_to(&path).unwrap();
        assert_eq!(CookieStore::load_from(&path), store);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_fields_in_old_file_use_defaults() {
        let dir = crate::test_dir("cookies-partial");
        let path = dir.join("cookies.json");
        std::fs::write(
            &path,
            r#"{"sites":[{"site":"example.com","cookies":[{"name":"a","value":"b"}]}]}"#,
        )
        .unwrap();
        let store = CookieStore::load_from(&path);
        assert_eq!(store.len(), 1);
        let cookie = &store.sites[0].cookies[0];
        assert_eq!(cookie.path, "/");
        assert_eq!(cookie.expires, None);
        assert!(!cookie.secure);
        let _ = std::fs::remove_dir_all(dir);
    }
}
