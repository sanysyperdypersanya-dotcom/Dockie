//! Minimal local ad/tracker blocker: parses a small filter syntax and decides
//! whether a subresource request URL should be cancelled.
//!
//! Supported rules (one per line, case-insensitive):
//! - `||domain^` (or `||domain`) blocks the host and its subdomains;
//! - `@@` prefix marks an exception checked before block rules;
//! - any other line is matched as a substring of the full URL (for example
//!   `/pagead/`).
//! Empty lines and lines starting with `!` or `#` are comments.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use url::Url;

pub const FILTERS_FILE: &str = "filters.txt";

/// Curated starter list: common ad/tracker hosts and a few ad paths.
pub const BUILTIN_RULES: &str = "\
||doubleclick.net^
||googlesyndication.com^
||googleadservices.com^
||google-analytics.com^
||googletagmanager.com^
||amazon-adsystem.com^
||criteo.com^
||criteo.net^
||taboola.com^
||outbrain.com^
||scorecardresearch.com^
||adnxs.com^
||adsrvr.org^
||pubmatic.com^
||rubiconproject.com^
||openx.net^
||casalemedia.com^
||quantserve.com^
||moatads.com^
||hotjar.com^
||mixpanel.com^
||adfox.ru^
||an.yandex.ru^
||yabs.yandex.ru^
||propellerads.com^
||popads.net^
||exoclick.com^
/pagead/
/adservice/
/adsbygoogle.js
";

const FILTERS_TEMPLATE: &str = "\
! Dockie filters.txt
! Один рядок — одне правило; порожні рядки та рядки з ! або # ігноруються.
! ||example.com^       — блокувати домен і всі його піддомени
! @@||example.com^     — виняток: дозволити домен і піддомени
! /pagead/             — блокувати URL, що містить цей підрядок
! Вбудований список працює завжди; цей файл додає власні правила.
";

#[derive(Clone, Debug, PartialEq, Eq)]
enum Rule {
    Domain(String),
    Substring(String),
}

impl Rule {
    fn matches(&self, host: &str, full_url: &str) -> bool {
        match self {
            Rule::Domain(domain) => {
                host == domain
                    || host
                        .strip_suffix(domain)
                        .is_some_and(|prefix| prefix.ends_with('.'))
            },
            Rule::Substring(needle) => full_url.contains(needle),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AdBlocker {
    enabled: bool,
    rules: Vec<Rule>,
    exceptions: Vec<Rule>,
}

fn valid_domain(domain: &str) -> bool {
    !domain.is_empty()
        && domain.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

fn parse_rule_token(token: &str) -> Option<(bool, Rule)> {
    let trimmed = token.trim();
    if trimmed.is_empty() || trimmed.starts_with('!') || trimmed.starts_with('#') {
        return None;
    }
    let (is_exception, body) = match trimmed.strip_prefix("@@") {
        Some(rest) => (true, rest.trim()),
        None => (false, trimmed),
    };
    if body.is_empty() {
        return None;
    }
    if let Some(rest) = body.strip_prefix("||") {
        let domain = rest
            .strip_suffix('^')
            .unwrap_or(rest)
            .trim()
            .to_ascii_lowercase();
        if !valid_domain(&domain) {
            return None;
        }
        return Some((is_exception, Rule::Domain(domain)));
    }
    if body.starts_with('[') && body.ends_with(']') {
        return None;
    }
    if body.contains(char::is_whitespace)
        || body.contains('$')
        || body.contains('*')
        || body.contains("##")
        || body.contains("#@#")
        || body.contains("#?#")
    {
        return None;
    }
    Some((is_exception, Rule::Substring(body.to_ascii_lowercase())))
}

fn parse_rules(text: &str, rules: &mut Vec<Rule>, exceptions: &mut Vec<Rule>) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for line in text.lines() {
        if let Some((is_exception, rule)) = parse_rule_token(line) {
            if is_exception {
                exceptions.push(rule);
            } else {
                rules.push(rule);
            }
        }
    }
}

impl AdBlocker {
    pub fn from_rules(enabled: bool, builtin: &str, user: &str) -> Self {
        let mut rules = Vec::new();
        let mut exceptions = Vec::new();
        parse_rules(builtin, &mut rules, &mut exceptions);
        parse_rules(user, &mut rules, &mut exceptions);
        Self {
            enabled,
            rules,
            exceptions,
        }
    }

    /// Loads built-in rules plus the local `filters.txt`. Returns a warning
    /// when the filters file couldn't be created or read (built-ins still work).
    pub fn load(data_dir: &Path, enabled: bool) -> (Self, Option<String>) {
        if let Err(error) = ensure_filters_file(data_dir) {
            return (
                Self::from_rules(enabled, BUILTIN_RULES, ""),
                Some(format!("{FILTERS_FILE}: {error}")),
            );
        }
        let path = data_dir.join(FILTERS_FILE);
        match fs::read_to_string(&path) {
            Ok(text) => (Self::from_rules(enabled, BUILTIN_RULES, &text), None),
            Err(error) => (
                Self::from_rules(enabled, BUILTIN_RULES, ""),
                Some(format!("{FILTERS_FILE}: {error}")),
            ),
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn rule_count(&self) -> usize {
        self.rules.len() + self.exceptions.len()
    }

    pub fn should_block(&self, url: &Url) -> bool {
        if !self.enabled {
            return false;
        }
        if !matches!(url.scheme(), "http" | "https") {
            return false;
        }
        let host = url.host_str().unwrap_or("").to_ascii_lowercase();
        let full_url = url.as_str().to_ascii_lowercase();
        if self
            .exceptions
            .iter()
            .any(|rule| rule.matches(&host, &full_url))
        {
            return false;
        }
        self.rules
            .iter()
            .any(|rule| rule.matches(&host, &full_url))
    }
}

/// Main-frame navigations are never blocked; only subresources are checked.
pub fn should_block_request(blocker: &AdBlocker, is_main_frame: bool, url: &Url) -> bool {
    !is_main_frame && blocker.should_block(url)
}

/// Creates `filters.txt` with a commented template if it doesn't exist yet.
pub fn ensure_filters_file(data_dir: &Path) -> io::Result<PathBuf> {
    let path = data_dir.join(FILTERS_FILE);
    if path.exists() {
        return Ok(path);
    }
    fs::create_dir_all(data_dir)?;
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(mut file) => {
            use std::io::Write;
            file.write_all(FILTERS_TEMPLATE.as_bytes())?;
        },
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {},
        Err(error) => return Err(error),
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    fn blocker(builtin: &str, user: &str) -> AdBlocker {
        AdBlocker::from_rules(true, builtin, user)
    }

    #[test]
    fn domain_anchor_matches_domain_and_subdomains_but_not_suffix_tricks() {
        let b = blocker("||doubleclick.net^", "");
        assert!(b.should_block(&url("https://doubleclick.net/ad.js")));
        assert!(b.should_block(&url("https://stats.g.doubleclick.net/x")));
        assert!(!b.should_block(&url("https://notdoubleclick.net/x")));
        assert!(!b.should_block(&url("https://example.com/?u=doubleclick.net")));
    }

    #[test]
    fn substring_path_rules_and_case_insensitivity() {
        let b = blocker("/pagead/", "");
        assert!(b.should_block(&url("https://example.com/PAGEAD/js/x.js")));
        assert!(!b.should_block(&url("https://example.com/page/ads")));
    }

    #[test]
    fn exceptions_override_builtin_and_user_rules() {
        let b = blocker("||doubleclick.net^", "@@||doubleclick.net^\n/pagead/");
        assert!(!b.should_block(&url("https://doubleclick.net/ad.js")));
        assert!(b.should_block(&url("https://example.com/pagead/x")));
        assert_eq!(b.rule_count(), 3); // 2 rules + 1 exception
    }

    #[test]
    fn comments_blank_and_unsupported_lines_are_ignored() {
        let b = blocker(
            "! comment\n# comment\n||ads.example^\nbad line with spaces\n||example.com##.banner\n||x.com^$third-party\n",
            "",
        );
        assert!(b.should_block(&url("https://ads.example/a")));
        assert_eq!(b.rule_count(), 1);
    }

    #[test]
    fn disabled_and_non_http_schemes_never_block() {
        let mut b = blocker("||example.com^", "");
        assert!(b.should_block(&url("https://example.com/x")));
        b.set_enabled(false);
        assert!(!b.should_block(&url("https://example.com/x")));
        assert!(!b.enabled());
        b.set_enabled(true);
        assert!(!b.should_block(&url("file:///C:/example.com/x")));
        assert!(!b.should_block(&url("dockie://settings")));
        assert!(!b.should_block(&url("data:text/html,example.com")));
    }

    #[test]
    fn main_frame_is_never_blocked_request_helper() {
        let b = blocker("||doubleclick.net^", "");
        let ad = url("https://doubleclick.net/landing");
        assert!(!should_block_request(&b, true, &ad));
        assert!(should_block_request(&b, false, &ad));
    }

    #[test]
    fn builtin_rules_block_known_ad_hosts_and_allow_normal_sites() {
        let b = blocker(BUILTIN_RULES, "");
        assert!(b.should_block(&url(
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js"
        )));
        assert!(b.should_block(&url("https://ad.doubleclick.net/ddm/x")));
        assert!(!b.should_block(&url("https://example.com/")));
        assert!(!b.should_block(&url("https://github.com/")));
    }

    #[test]
    fn filters_file_is_created_with_template_and_not_overwritten() {
        let dir = crate::test_dir("adblock-create");
        let path = ensure_filters_file(&dir).unwrap();
        assert_eq!(path, dir.join(FILTERS_FILE));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("||example.com^"));
        std::fs::write(&path, "||custom.test^\r\n").unwrap();
        ensure_filters_file(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "||custom.test^\r\n");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn load_reads_user_file_with_bom_and_combines_builtin() {
        let dir = crate::test_dir("adblock-load");
        std::fs::write(
            dir.join(FILTERS_FILE),
            "\u{feff}||custom.test^\r\n@@||allowed.test^\r\n/ads.js\r\n",
        )
        .unwrap();
        let (b, warning) = AdBlocker::load(&dir, true);
        assert!(warning.is_none());
        assert!(b.should_block(&url("https://custom.test/a")));
        assert!(b.should_block(&url("https://site.example/ads.js")));
        assert!(b.should_block(&url("https://ad.doubleclick.net/x")));
        assert!(!b.should_block(&url("https://allowed.test/a")));
        assert!(b.rule_count() >= 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn load_creates_missing_filters_file_and_warns_on_unreadable_path() {
        let dir = crate::test_dir("adblock-load-missing");
        let (b, warning) = AdBlocker::load(&dir, true);
        assert!(warning.is_none());
        assert!(dir.join(FILTERS_FILE).is_file());
        assert!(b.should_block(&url("https://ad.doubleclick.net/x")));
        let _ = std::fs::remove_dir_all(dir);

        let dir = crate::test_dir("adblock-load-dir");
        std::fs::create_dir_all(dir.join(FILTERS_FILE)).unwrap();
        let (b, warning) = AdBlocker::load(&dir, true);
        assert!(warning.is_some());
        assert!(b.should_block(&url("https://ad.doubleclick.net/x")));
        let _ = std::fs::remove_dir_all(dir);
    }
}
