//! Turns what the user typed into an address bar into a URL to open,
//! and computes the address bar suggestion list.

use crate::bookmarks::Bookmark;
use crate::history::HistoryEntry;
use crate::prefs::DEFAULT_SEARCH_URL;

/// Decides whether `input` is an address or a search query.
/// Returns the URL string to load. Empty input returns an empty string.
pub fn resolve(input: &str, search_url: &str) -> String {
    let input = input.trim();
    if input.is_empty() {
        return String::new();
    }

    let lower = input.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("file://")
        || lower.starts_with("about:")
        || lower.starts_with("dockie://")
    {
        return input.to_string();
    }

    if is_local_host(&lower) {
        return format!("http://{input}");
    }

    // Any other `scheme:` is not something the engine should load directly
    // (mailto:, javascript:, ftp: ...). A host with a port like
    // `example.com:8080` has a dot in the "scheme", so it falls through.
    if let Some(scheme) = scheme_prefix(input) {
        if !scheme.contains('.') {
            return search_query(input, search_url);
        }
    }

    if input.chars().any(char::is_whitespace) {
        return search_query(input, search_url);
    }

    if input.contains('.') {
        let candidate = format!("https://{input}");
        if url::Url::parse(&candidate).is_ok() {
            return candidate;
        }
    }

    search_query(input, search_url)
}

fn is_local_host(lower: &str) -> bool {
    for host in ["localhost", "127.0.0.1"] {
        if let Some(rest) = lower.strip_prefix(host) {
            if rest.is_empty()
                || rest.starts_with(':')
                || rest.starts_with('/')
                || rest.starts_with('?')
                || rest.starts_with('#')
            {
                return true;
            }
        }
    }
    false
}

/// `foo:` -> `Some("foo")`; only valid scheme characters count.
fn scheme_prefix(input: &str) -> Option<&str> {
    let (scheme, _) = input.split_once(':')?;
    let mut chars = scheme.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    if chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
        Some(scheme)
    } else {
        None
    }
}

fn search_query(query: &str, search_url: &str) -> String {
    let template = if search_url.trim().is_empty() {
        DEFAULT_SEARCH_URL
    } else {
        search_url
    };
    let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
    if template.contains("{query}") {
        template.replace("{query}", &encoded)
    } else if template.contains('?') {
        format!("{template}&q={encoded}")
    } else {
        format!("{template}?q={encoded}")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub url: String,
    pub title: String,
    /// True for a bookmark, false for a history entry.
    pub bookmarked: bool,
}

/// Up to `limit` suggestions: bookmarks first, then history newest first.
/// A candidate matches when the query is a prefix of its URL (with or without
/// the scheme) or every query word is a prefix of some word of its title.
pub fn suggestions(
    query: &str,
    bookmarks: &[Bookmark],
    history: &[HistoryEntry],
    limit: usize,
) -> Vec<Suggestion> {
    let query = query.trim().to_lowercase();
    if query.is_empty() || limit == 0 {
        return Vec::new();
    }
    let terms: Vec<&str> = query.split_whitespace().collect();
    let mut result: Vec<Suggestion> = Vec::new();

    let matches = |url: &str, title: &str| -> bool {
        let url_lower = url.to_lowercase();
        if url_lower.starts_with(&query) {
            return true;
        }
        let without_scheme = strip_scheme(&url_lower);
        if without_scheme.starts_with(&query) {
            return true;
        }
        if terms.is_empty() {
            return false;
        }
        let title_lower = title.to_lowercase();
        // Compare word beginnings only: punctuation around a word
        // ("(мова", "Rust,") must not hide it.
        let words: Vec<&str> = title_lower
            .split_whitespace()
            .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()))
            .filter(|word| !word.is_empty())
            .collect();
        terms
            .iter()
            .all(|term| words.iter().any(|word| word.starts_with(term)))
    };

    let mut seen: Vec<String> = Vec::new();
    for bookmark in bookmarks {
        if result.len() >= limit {
            return result;
        }
        if bookmark.url.is_empty() || seen.contains(&bookmark.url) {
            continue;
        }
        if matches(&bookmark.url, &bookmark.title) {
            seen.push(bookmark.url.clone());
            result.push(Suggestion {
                url: bookmark.url.clone(),
                title: bookmark.title.clone(),
                bookmarked: true,
            });
        }
    }

    for entry in history.iter().rev() {
        if result.len() >= limit {
            break;
        }
        if entry.url.is_empty() || seen.contains(&entry.url) {
            continue;
        }
        if matches(&entry.url, &entry.title) {
            seen.push(entry.url.clone());
            result.push(Suggestion {
                url: entry.url.clone(),
                title: if entry.title.is_empty() {
                    entry.url.clone()
                } else {
                    entry.title.clone()
                },
                bookmarked: false,
            });
        }
    }

    result
}

fn strip_scheme(url: &str) -> &str {
    if let Some((_, rest)) = url.split_once("://") {
        rest
    } else {
        url
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DDG: &str = "https://duckduckgo.com/?q={query}";

    #[test]
    fn keeps_explicit_schemes() {
        assert_eq!(resolve("https://example.com/a?b=1", DDG), "https://example.com/a?b=1");
        assert_eq!(resolve("http://example.com", DDG), "http://example.com");
        assert_eq!(resolve("  https://example.com  ", DDG), "https://example.com");
        assert_eq!(resolve("file:///C:/notes/a.html", DDG), "file:///C:/notes/a.html");
        assert_eq!(resolve("about:blank", DDG), "about:blank");
        assert_eq!(resolve("dockie://history", DDG), "dockie://history");
        assert_eq!(resolve("dockie://settings", DDG), "dockie://settings");
        assert_eq!(resolve("HTTPS://Example.com", DDG), "HTTPS://Example.com");
    }

    #[test]
    fn empty_input_stays_empty() {
        assert_eq!(resolve("", DDG), "");
        assert_eq!(resolve("   ", DDG), "");
    }

    #[test]
    fn local_hosts_use_http() {
        assert_eq!(resolve("localhost", DDG), "http://localhost");
        assert_eq!(resolve("localhost:8080/path", DDG), "http://localhost:8080/path");
        assert_eq!(resolve("127.0.0.1:3000", DDG), "http://127.0.0.1:3000");
        assert_eq!(resolve("localhost.example.com", DDG), "https://localhost.example.com");
    }

    #[test]
    fn dot_in_last_word_is_an_address() {
        assert_eq!(resolve("example.com", DDG), "https://example.com");
        assert_eq!(resolve("example.com/path?x=1", DDG), "https://example.com/path?x=1");
        assert_eq!(resolve("docs.rs/serde", DDG), "https://docs.rs/serde");
        assert_eq!(resolve("example.com:8080", DDG), "https://example.com:8080");
        assert_eq!(resolve("sub.example.org:8080/x", DDG), "https://sub.example.org:8080/x");
    }

    #[test]
    fn words_without_dot_are_searched() {
        let result = resolve("rust", DDG);
        assert_eq!(result, "https://duckduckgo.com/?q=rust");
        let result = resolve("rust programming language", DDG);
        assert_eq!(result, "https://duckduckgo.com/?q=rust+programming+language");
        assert!(!result.contains(' '));
    }

    #[test]
    fn non_web_schemes_are_searched() {
        assert_eq!(
            resolve("mailto:a@b.com", DDG),
            "https://duckduckgo.com/?q=mailto%3Aa%40b.com"
        );
        assert_eq!(
            resolve("javascript:alert(1)", DDG),
            "https://duckduckgo.com/?q=javascript%3Aalert%281%29"
        );
    }

    #[test]
    fn cyrillic_query_is_percent_encoded() {
        let result = resolve("привіт світ", DDG);
        assert!(result.starts_with("https://duckduckgo.com/?q="));
        assert!(!result.contains(' '));
        assert!(result.contains("%D0%BF"), "unexpected encoding: {result}");
    }

    #[test]
    fn custom_search_template_is_respected() {
        let template = "https://search.example/find?query={query}&lang=uk";
        assert_eq!(
            resolve("hello world", template),
            "https://search.example/find?query=hello+world&lang=uk"
        );
        assert_eq!(resolve("hello", "https://search.example/?q="), "https://search.example/?q=&q=hello");
        assert_eq!(resolve("hello", "https://search.example/search"), "https://search.example/search?q=hello");
        assert_eq!(resolve("hello", ""), "https://duckduckgo.com/?q=hello");
    }

    fn bookmark(url: &str, title: &str) -> Bookmark {
        Bookmark { url: url.into(), title: title.into(), added_at: 0 }
    }

    fn visit(url: &str, title: &str, visited_at: u64) -> HistoryEntry {
        HistoryEntry { url: url.into(), title: title.into(), visited_at }
    }

    #[test]
    fn suggestions_put_bookmarks_before_history() {
        let bookmarks = vec![bookmark("https://rust-lang.org/", "Rust Programming Language")];
        let history = vec![
            visit("https://doc.rust-lang.org/", "Rust Documentation", 1),
            visit("https://example.com/rust", "Example Rust", 2),
            visit("https://news.example/", "Daily News", 3),
        ];
        let result = suggestions("rust", &bookmarks, &history, 8);
        let urls: Vec<&str> = result.iter().map(|s| s.url.as_str()).collect();
        assert_eq!(
            urls,
            [
                "https://rust-lang.org/",
                "https://example.com/rust",
                "https://doc.rust-lang.org/",
            ]
        );
        assert!(result[0].bookmarked);
        assert!(!result[1].bookmarked);
    }

    #[test]
    fn suggestions_match_title_words_and_newest_first() {
        let history = vec![
            visit("https://uk.wikipedia.org/wiki/Rust", "Rust (мова програмування)", 1),
            visit("https://old.example/", "Rust мова", 2),
            visit("https://other.example/", "Про Rust та все таке", 3),
        ];
        let result = suggestions("мова rust", &[], &history, 8);
        // The newest entry lacks the word "мова", so only the older two match;
        // the newest of those goes first. Parentheses around "(мова" are ignored.
        let urls: Vec<&str> = result.iter().map(|s| s.url.as_str()).collect();
        assert_eq!(urls, ["https://old.example/", "https://uk.wikipedia.org/wiki/Rust"]);
    }

    #[test]
    fn suggestions_are_limited_deduped_and_skip_empty_query() {
        let bookmarks = vec![bookmark("https://a.example/", "A")];
        let mut history = vec![visit("https://a.example/", "A", 1)];
        for i in 0..20 {
            history.push(visit(&format!("https://a{i}.example/"), "Site", 10 + i));
        }
        let result = suggestions("a", &bookmarks, &history, 8);
        assert_eq!(result.len(), 8);
        assert_eq!(result.iter().filter(|s| s.url == "https://a.example/").count(), 1);
        assert_eq!(result[0].url, "https://a.example/");
        assert_eq!(result[1].url, "https://a19.example/");
        assert!(suggestions("   ", &bookmarks, &history, 8).is_empty());
        assert!(suggestions("https://", &[], &[visit("https://x.example/", "X", 1)], 8).len() == 1);
    }

    #[test]
    fn suggestions_match_url_without_scheme() {
        let history = vec![visit("https://example.com/page", "Page", 1)];
        let result = suggestions("example", &[], &history, 8);
        assert_eq!(result.len(), 1);
        let result = suggestions("EXAMPLE.COM/P", &[], &history, 8);
        assert_eq!(result.len(), 1);
    }
}
