//! Built-in start page ("Нова вкладка"): a local `data:` URL with the search
//! form, the container status badges, the saved images (bookmarks) and a note
//! about local-only storage. Styled in the dark Docker-inspired palette.

use dockie::bookmarks::Bookmark;

/// Prefix that marks a URL as the built-in start page.
pub const START_PREFIX: &str = "data:text/html";

pub fn is_start_url(url: &str) -> bool {
    url.starts_with(START_PREFIX)
}

/// Counts shown on the start page dashboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StartStatus {
    pub running: usize,
    pub paused: usize,
}

/// "1 контейнер працює", "2 контейнери працюють", "5 контейнерів працюють".
pub fn containers_label(running: usize) -> String {
    let last_two = running % 100;
    let last = running % 10;
    let one = last == 1 && last_two != 11;
    let few = (2..=4).contains(&last) && !(12..=14).contains(&last_two);
    let noun = if one {
        "контейнер"
    } else if few {
        "контейнери"
    } else {
        "контейнерів"
    };
    let verb = if one { "працює" } else { "працюють" };
    format!("{running} {noun} {verb}")
}

/// "1 на паузі", "3 на паузі" — "на паузі" works for any number.
pub fn paused_label(paused: usize) -> String {
    format!("{paused} на паузі")
}

/// Inner HTML of the "Образи" (Images) section: the heading with the count
/// badge and either the list of saved images or the empty-state hint. The same
/// markup is baked into the start page and pushed live into open dashboards
/// with `innerHTML` when the saved images change.
pub fn images_section_html(bookmarks: &[Bookmark]) -> String {
    let body = if bookmarks.is_empty() {
        "<div class=\"empty\"><span class=\"layer dim\"></span>\
         <p class=\"hint\">Образів ще немає. Натисніть <b>☆</b> в адресному рядку — \
         збережений образ з’явиться тут, і його можна буде запустити в новому контейнері.</p></div>"
            .to_string()
    } else {
        let mut list = String::from("<ul class=\"images-list\">");
        for bookmark in bookmarks {
            list.push_str(&format!(
                "<li><a href=\"{url}\" target=\"_blank\" rel=\"noopener\" title=\"{url}\">\
                 <span class=\"layer\"></span>\
                 <span class=\"img-text\"><span class=\"img-title\">{title}</span>\
                 <span class=\"img-url\">{url}</span></span></a></li>",
                url = escape_html(&bookmark.url),
                title = escape_html(&bookmark.title),
            ));
        }
        list.push_str("</ul>");
        list
    };
    format!(
        "<div class=\"sec-head\"><h2>Образи</h2><span class=\"count\">{}</span></div>{body}",
        bookmarks.len()
    )
}

/// Builds the `data:text/html;charset=utf-8,...` URL of the start page.
pub fn start_url(bookmarks: &[Bookmark], status: &StartStatus, data_dir: &str) -> String {
    let images_section = images_section_html(bookmarks);

    let paused_style = if status.paused > 0 { "inline-flex" } else { "none" };

    let html = format!(
        "<!doctype html>\
<html lang=\"uk\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
<title>Нова вкладка</title>\
<style>\
:root{{--bg:#0f172a;--surface:#1e293b;--surface2:#273549;--border:#334155;--cyan:#0db7ed;--blue:#1d63ed;\
--green:#22c55e;--amber:#f59e0b;--gray:#64748b;--text:#f8fafc;--muted:#94a3b8}}\
*{{box-sizing:border-box}}\
html,body{{min-height:100%}}\
body{{margin:0;font-family:\"Segoe UI\",system-ui,-apple-system,sans-serif;color:var(--text);\
background:radial-gradient(1100px 520px at 50% -8%,#1a2a4a 0%,rgba(15,23,42,0) 62%),var(--bg);\
display:flex;flex-direction:column}}\
main{{width:100%;max-width:780px;margin:0 auto;padding:8vh 24px 36px;flex:1}}\
.brand{{display:flex;flex-direction:column;align-items:center;gap:14px;margin-bottom:26px}}\
.logo{{display:grid;grid-template-columns:repeat(3,15px);grid-auto-rows:12px;gap:4px;justify-content:center;\
padding:12px 15px 7px;border-radius:12px;background:linear-gradient(180deg,rgba(13,183,237,.16),rgba(29,99,237,.09));\
border:1px solid rgba(13,183,237,.35)}}\
.logo i{{border-radius:3px;background:linear-gradient(180deg,#38bdf8,#0db7ed)}}\
.logo b{{grid-column:1 / span 3;height:5px;border-radius:3px;background:linear-gradient(90deg,#0db7ed,#1d63ed)}}\
h1{{font-size:36px;font-weight:700;letter-spacing:-0.6px;margin:0;text-align:center;color:var(--text)}}\
.subtitle{{margin:4px 0 0;color:var(--muted);font-size:14px;text-align:center}}\
form.search{{display:flex;gap:10px;max-width:660px;margin:0 auto}}\
input[type=search]{{flex:1;min-width:0;font:inherit;font-size:17px;padding:14px 18px;border-radius:12px;\
border:1px solid var(--border);background:var(--surface);color:var(--text);outline:none;\
box-shadow:0 10px 30px rgba(0,0,0,.25)}}\
input[type=search]::placeholder{{color:var(--gray)}}\
input[type=search]:focus{{border-color:var(--cyan);box-shadow:0 0 0 3px rgba(13,183,237,.22),0 10px 30px rgba(0,0,0,.3)}}\
button{{font:inherit;font-weight:600;font-size:16px;padding:0 24px;border:0;border-radius:12px;cursor:pointer;\
color:#06121f;background:linear-gradient(180deg,#22c1f0,#0db7ed);box-shadow:0 10px 24px rgba(13,183,237,.25)}}\
button:hover{{background:linear-gradient(180deg,#38bdf8,#1d63ed);color:#f8fafc}}\
.status-row{{display:flex;flex-wrap:wrap;gap:10px;justify-content:center;margin-top:18px}}\
.badge{{display:inline-flex;align-items:center;gap:8px;padding:7px 13px;border-radius:999px;\
background:rgba(30,41,59,.85);border:1px solid var(--border);color:var(--muted);font-size:13px}}\
.badge b{{color:var(--text);font-weight:600}}\
#c-paused{{color:var(--amber)}}\
.dot{{width:8px;height:8px;border-radius:50%;flex:none}}\
.dot.green{{background:var(--green);box-shadow:0 0 0 3px rgba(34,197,94,.18)}}\
.dot.amber{{background:var(--amber);box-shadow:0 0 0 3px rgba(245,158,11,.18)}}\
.dot.cyan{{background:var(--cyan);box-shadow:0 0 0 3px rgba(13,183,237,.18)}}\
section.images{{margin-top:40px}}\
.sec-head{{display:flex;align-items:center;gap:10px;margin:0 0 12px}}\
h2{{font-size:13px;font-weight:700;letter-spacing:1.2px;text-transform:uppercase;color:var(--muted);margin:0}}\
.count{{font-size:12px;color:var(--cyan);background:rgba(13,183,237,.12);border:1px solid rgba(13,183,237,.3);\
padding:2px 9px;border-radius:999px}}\
ul.images-list{{list-style:none;margin:0;padding:0;display:grid;gap:8px}}\
ul.images-list a{{display:flex;align-items:center;gap:12px;padding:11px 14px;border-radius:10px;\
background:var(--surface);border:1px solid var(--border);color:var(--text);text-decoration:none}}\
ul.images-list a:hover{{border-color:var(--cyan);background:var(--surface2)}}\
.layer{{width:26px;height:26px;flex:none;border-radius:7px;display:flex;align-items:center;justify-content:center;\
background:linear-gradient(135deg,rgba(13,183,237,.25),rgba(29,99,237,.25));border:1px solid rgba(13,183,237,.4)}}\
.layer::before{{content:\"\";width:9px;height:9px;border-radius:2px;background:var(--cyan)}}\
.layer.dim{{opacity:.6}}\
.img-text{{min-width:0;display:flex;flex-direction:column;gap:2px}}\
.img-title{{font-size:15px;font-weight:600;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}}\
.img-url{{font-size:12.5px;color:var(--muted);overflow:hidden;text-overflow:ellipsis;white-space:nowrap}}\
.empty{{display:flex;align-items:center;gap:14px;padding:16px;border-radius:10px;border:1px dashed var(--border);\
background:rgba(30,41,59,.45);color:var(--muted);font-size:14.5px;line-height:1.5}}\
.hint{{margin:0}}\
.hint b{{color:var(--text)}}\
footer.local{{margin-top:34px;padding-top:16px;border-top:1px solid rgba(51,65,85,.6);display:flex;flex-wrap:wrap;\
align-items:center;gap:8px 22px;font-size:12.5px;color:var(--muted)}}\
.local-item{{display:inline-flex;align-items:center;gap:8px;flex-wrap:wrap}}\
code{{font-family:Consolas,\"Cascadia Mono\",monospace;font-size:12px;color:#cbd5e1;background:var(--surface);\
border:1px solid var(--border);padding:2px 6px;border-radius:6px}}\
.kbd{{font-family:Consolas,monospace;font-size:11.5px;color:var(--text);background:var(--surface);\
border:1px solid var(--border);border-bottom-width:2px;padding:1px 6px;border-radius:5px}}\
</style></head><body><main>\
<header class=\"brand\">\
<div class=\"logo\" aria-hidden=\"true\"><i></i><i></i><i></i><i></i><i></i><b></b></div>\
<div><h1>Dockie</h1><p class=\"subtitle\">контейнери для вебу · локально</p></div>\
</header>\
<form class=\"search\" action=\"https://duckduckgo.com/\" method=\"get\">\
<input type=\"search\" name=\"q\" placeholder=\"Пошук у DuckDuckGo\" autocomplete=\"off\" autofocus>\
<button type=\"submit\">Знайти</button></form>\
<div class=\"status-row\">\
<span class=\"badge\" title=\"Скільки вкладок-контейнерів зараз працює\"><span class=\"dot green\"></span><b id=\"c-count\">{running_label}</b></span>\
<span class=\"badge\" id=\"c-paused-wrap\" style=\"display:{paused_style}\" title=\"Контейнери на паузі не отримують ввід і не малюються\"><span class=\"dot amber\"></span><span id=\"c-paused\">{paused_text}</span></span>\
<span class=\"badge\" title=\"Dockie не має акаунтів, телеметрії чи серверних сервісів і не звертається до мережі, доки ви самі не відкриєте сайт\"><span class=\"dot cyan\"></span>local · offline-ready</span>\
</div>\
<section class=\"images\" id=\"c-images\">{images_section}</section>\
<footer class=\"local\">\
<span class=\"local-item\"><span class=\"dot cyan\"></span><span>Дані зберігаються лише локально: <code>{data_dir}</code></span></span>\
<span>теку даних відкриває команда <code>volume</code> у палітрі <span class=\"kbd\">Ctrl+K</span></span>\
</footer>\
</main></body></html>",
        running_label = escape_html(&containers_label(status.running)),
        paused_text = escape_html(&paused_label(status.paused)),
        data_dir = escape_html(data_dir),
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
            },
            other => {
                out.push('%');
                out.push(HEX[(other >> 4) as usize] as char);
                out.push(HEX[(other & 0x0f) as usize] as char);
            },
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
    fn container_labels_follow_ukrainian_plural_rules() {
        assert_eq!(containers_label(1), "1 контейнер працює");
        assert_eq!(containers_label(2), "2 контейнери працюють");
        assert_eq!(containers_label(4), "4 контейнери працюють");
        assert_eq!(containers_label(5), "5 контейнерів працюють");
        assert_eq!(containers_label(11), "11 контейнерів працюють");
        assert_eq!(containers_label(12), "12 контейнерів працюють");
        assert_eq!(containers_label(21), "21 контейнер працює");
        assert_eq!(containers_label(22), "22 контейнери працюють");
        assert_eq!(paused_label(1), "1 на паузі");
    }

    #[test]
    fn start_url_contains_search_status_and_images() {
        let status = StartStatus { running: 1, paused: 0 };
        let url = start_url(&[], &status, r"C:\Users\Test\AppData\Roaming\Dockie");
        assert!(is_start_url(&url));
        let html = url.split_once(',').unwrap().1;
        let decoded = percent_decode(html);
        assert!(decoded.contains("name=\"q\""));
        assert!(decoded.contains("https://duckduckgo.com/"));
        assert!(decoded.contains("1 контейнер працює"));
        assert!(decoded.contains("local · offline-ready"));
        assert!(decoded.contains("Образів ще немає"));
        assert!(decoded.contains("Образи"));
        assert!(decoded.contains(r"C:\Users\Test\AppData\Roaming\Dockie"));
        assert!(decoded.contains("volume"));
        // Dark Docker palette instead of the old white page.
        assert!(decoded.contains("#0f172a"));
        assert!(decoded.contains("#0db7ed"));
        assert!(!decoded.contains("#f4f6f8"));
        // Paused badge is hidden while nothing is paused.
        assert!(decoded.contains("id=\"c-paused-wrap\" style=\"display:none\""));

        let bookmarks = vec![Bookmark {
            url: "https://example.com/?a=1&b=2".into(),
            title: "A & B <test>".into(),
            added_at: 1,
        }];
        let paused = StartStatus { running: 2, paused: 1 };
        let decoded = percent_decode(
            start_url(&bookmarks, &paused, r"C:\Data").split_once(',').unwrap().1,
        );
        assert!(decoded.contains("href=\"https://example.com/?a=1&amp;b=2\" target=\"_blank\""));
        assert!(decoded.contains(">A &amp; B &lt;test&gt;</span>"));
        assert!(decoded.contains("2 контейнери працюють"));
        assert!(decoded.contains("id=\"c-paused-wrap\" style=\"display:inline-flex\""));
        assert!(decoded.contains("1 на паузі"));
    }

    #[test]
    fn start_url_parses_as_url_even_with_bookmarks() {
        let bookmarks = vec![Bookmark {
            url: "https://example.com/?a=1&b=2".into(),
            title: "Привіт «світ» & <test>".into(),
            added_at: 1,
        }];
        let status = StartStatus { running: 3, paused: 1 };
        let start = start_url(&bookmarks, &status, r"C:\Users\Тест\AppData\Roaming\Dockie");
        let parsed = url::Url::parse(&start).expect("start page URL must parse");
        assert!(is_start_url(parsed.as_str()));
    }

    #[test]
    fn images_section_html_switches_between_empty_state_and_list() {
        let empty = images_section_html(&[]);
        assert!(empty.contains("<span class=\"count\">0</span>"));
        assert!(empty.contains("Образів ще немає"));
        assert!(!empty.contains("images-list"));

        let bookmarks = vec![
            Bookmark {
                url: "https://a.example/".into(),
                title: "Перший".into(),
                added_at: 1,
            },
            Bookmark {
                url: "https://b.example/".into(),
                title: "Другий".into(),
                added_at: 2,
            },
        ];
        let list = images_section_html(&bookmarks);
        assert!(list.contains("<span class=\"count\">2</span>"));
        assert!(list.contains("href=\"https://a.example/\""));
        assert!(list.contains(">Перший</span>"));
        assert!(list.contains("href=\"https://b.example/\""));
        assert!(!list.contains("Образів ще немає"));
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
