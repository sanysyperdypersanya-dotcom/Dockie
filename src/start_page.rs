//! Built-in start page: a `data:` URL with a search form and the bookmarks.

use dockie::bookmarks::Bookmark;

/// Prefix that marks a URL as the built-in start page.
pub const START_PREFIX: &str = "data:text/html";

pub fn is_start_url(url: &str) -> bool {
    url.starts_with(START_PREFIX)
}

/// Builds the `data:text/html;charset=utf-8,...` URL of the start page.
pub fn start_url(bookmarks: &[Bookmark]) -> String {
    let bookmarks_html = if bookmarks.is_empty() {
        "<p class=\"hint\">Закладок ще немає. Відкрийте сторінку й натисніть ☆ в адресному рядку.</p>"
            .to_string()
    } else {
        let mut list = String::from("<ul>");
        for bookmark in bookmarks {
            list.push_str(&format!(
                "<li><a href=\"{}\" title=\"{}\">{}</a></li>",
                escape_html(&bookmark.url),
                escape_html(&bookmark.url),
                escape_html(&bookmark.title)
            ));
        }
        list.push_str("</ul>");
        list
    };

    let html = format!(
        "<!doctype html>\
<html lang=\"uk\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
<title>Нова вкладка</title>\
<style>\
*{{box-sizing:border-box}}\
body{{margin:0;font-family:\"Segoe UI\",system-ui,sans-serif;background:#f4f6f8;color:#1f2933}}\
main{{max-width:720px;margin:0 auto;padding:12vh 24px 48px}}\
h1{{font-size:34px;font-weight:600;letter-spacing:-0.5px;margin:0 0 24px;text-align:center;color:#243b53}}\
form{{display:flex;gap:8px}}\
input[type=search]{{flex:1;font:inherit;font-size:17px;padding:12px 16px;border:1px solid #cbd2d9;border-radius:10px;background:#fff;outline:none}}\
input[type=search]:focus{{border-color:#3e7bfa;box-shadow:0 0 0 3px rgba(62,123,250,.18)}}\
button{{font:inherit;font-size:16px;padding:0 20px;border:0;border-radius:10px;background:#2f6fed;color:#fff;cursor:pointer}}\
button:hover{{background:#245fd4}}\
section{{margin-top:40px}}\
h2{{font-size:14px;font-weight:600;text-transform:uppercase;letter-spacing:0.6px;color:#627d98;margin:0 0 12px}}\
ul{{list-style:none;margin:0;padding:0;display:grid;gap:8px}}\
li a{{display:block;padding:12px 14px;border-radius:10px;background:#fff;border:1px solid #e1e7ec;color:#243b53;text-decoration:none;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}}\
li a:hover{{border-color:#9fb3c8;background:#fbfdff}}\
.hint{{color:#627d98;font-size:15px;line-height:1.5}}\
</style></head><body><main>\
<h1>Dockie</h1>\
<form action=\"https://duckduckgo.com/\" method=\"get\">\
<input type=\"search\" name=\"q\" placeholder=\"Пошук у DuckDuckGo\" autocomplete=\"off\" autofocus>\
<button type=\"submit\">Знайти</button></form>\
<section><h2>Закладки</h2>{bookmarks_html}</section>\
</main></body></html>"
    );

    format!("{START_PREFIX};charset=utf-8,{}", percent_encode(&html))
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// Percent-encodes everything except ASCII letters, digits and `-_.~`.
fn percent_encode(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len() * 2);
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            other => {
                out.push('%');
                out.push(HEX[(other >> 4) as usize] as char);
                out.push(HEX[(other & 0x0f) as usize] as char);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_encodes_non_ascii_and_reserved_characters() {
        assert_eq!(percent_encode("a b&c"), "a%20b%26c");
        assert_eq!(percent_encode("привіт"), "%D0%BF%D1%80%D0%B8%D0%B2%D1%96%D1%82");
        assert_eq!(percent_encode("-_.~Az09"), "-_.~Az09");
    }

    #[test]
    fn start_url_contains_search_form_and_bookmarks() {
        let url = start_url(&[]);
        assert!(is_start_url(&url));
        let html = url.split_once(',').unwrap().1;
        let decoded = percent_decode(html);
        assert!(decoded.contains("name=\"q\""));
        assert!(decoded.contains("https://duckduckgo.com/"));
        assert!(decoded.contains("Закладок ще немає"));

        let bookmarks = vec![Bookmark {
            url: "https://example.com/?a=1&b=2".into(),
            title: "A & B <test>".into(),
            added_at: 1,
        }];
        let decoded = percent_decode(start_url(&bookmarks).split_once(',').unwrap().1);
        assert!(decoded.contains("href=\"https://example.com/?a=1&amp;b=2\""));
        assert!(decoded.contains(">A &amp; B &lt;test&gt;</a>"));
    }

    fn percent_decode(text: &str) -> String {
        let bytes = text.as_bytes();
        let mut out: Vec<u8> = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' && i + 2 < bytes.len() {
                if let Ok(value) = u8::from_str_radix(&text[i + 1..i + 3], 16) {
                    out.push(value);
                    i += 3;
                    continue;
                }
            }
            out.push(bytes[i]);
            i += 1;
        }
        String::from_utf8(out).unwrap()
    }
}
