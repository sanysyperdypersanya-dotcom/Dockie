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

/// "1 вкладка працює", "2 вкладки працюють", "5 вкладок працюють".
pub fn containers_label(running: usize) -> String {
    let last_two = running % 100;
    let last = running % 10;
    let one = last == 1 && last_two != 11;
    let few = (2..=4).contains(&last) && !(12..=14).contains(&last_two);
    let noun = if one {
        "вкладка"
    } else if few {
        "вкладки"
    } else {
        "вкладок"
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
        "<div class=\"empty\"><strong>Збережених сторінок ще немає</strong>\
         <span>Додайте сторінку зірочкою в адресному рядку — вона з’явиться тут</span></div>"
            .to_string()
    } else {
        let mut list = String::from("<ul class=\"images-list\">");
        for bookmark in bookmarks {
            list.push_str(&format!(
                "<li><a href=\"{url}\" target=\"_blank\" rel=\"noopener\" title=\"{url}\">\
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

/// JSON string literal of a search template, safe to embed inside a `<script>`
/// block (`<` becomes `\u003c`, so a template can never close the script tag).
pub fn search_template_js(search_url: &str) -> String {
    serde_json::to_string(search_url)
        .unwrap_or_else(|_| "\"\"".to_string())
        .replace('<', "\\u003c")
}

/// The inline script that turns the start page search form into a redirect to
/// `window.__dockieSearchTemplate` (updated live when the engine changes).
fn search_script(search_url: &str) -> String {
    let literal = search_template_js(search_url);
    format!(
        "<script>window.__dockieSearchTemplate = {literal};\
(function(){{var form=document.getElementById('c-search');if(!form){{return;}}\
form.addEventListener('submit',function(event){{event.preventDefault();\
var input=form.querySelector('input[name=q]');\
var query=input?input.value.trim():'';if(!query){{return;}}\
var template=window.__dockieSearchTemplate||'https://duckduckgo.com/?q={{query}}';\
location.href=String(template).replace('{{query}}',encodeURIComponent(query));}});}})();</script>"
    )
}

/// Builds the `data:text/html;charset=utf-8,...` URL of the start page.
/// `search_url` is the configured search template (`{query}` placeholder).
pub fn start_url(
    bookmarks: &[Bookmark],
    _status: &StartStatus,
    data_dir: &str,
    search_url: &str,
) -> String {
    let images_section = images_section_html(bookmarks);
    let script = search_script(search_url);

    let html = format!(
        "<!doctype html>\
<html lang=\"uk\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
<title>Нова вкладка</title>\
<style>\
:root{{--bg:#0b1a2b;--surface:#102338;--surface2:#17304a;--border:#223f5a;--border2:#34556f;\
--accent:#0db7ed;--text:#e8f1f8;--secondary:#9fb3c8;--muted:#7f9ab3;\
--mono:Consolas,\"Cascadia Mono\",monospace}}\
*{{box-sizing:border-box}}\
html,body{{min-height:100%}}\
body{{margin:0;font-family:\"Segoe UI\",system-ui,-apple-system,sans-serif;color:var(--text);\
background:var(--bg);font-size:14px;line-height:1.5}}\
.brand{{max-width:1040px;margin:0 auto;padding:48px 48px 0;display:flex;\
justify-content:center;text-align:center}}\
.wordmark{{font-size:20px;font-weight:600;color:var(--text)}}\
main{{max-width:1040px;margin:0 auto;padding:24px 48px 28px;min-height:calc(100vh - 96px);\
display:flex;flex-direction:column}}\
.launch{{max-width:680px;margin:0 auto;text-align:center}}\
h1{{font-size:32px;font-weight:500;line-height:1.15;margin:0 0 20px;color:var(--text);text-align:center}}\
form.search{{display:flex;gap:8px;margin:0 auto;max-width:660px}}\
input[type=search]{{flex:1;min-width:0;font:inherit;font-size:15px;height:48px;padding:0 16px;border-radius:10px;\
border:1px solid var(--border);background:var(--surface);color:var(--text);outline:none;text-align:center}}\
input[type=search]::placeholder{{color:var(--muted)}}\
input[type=search]:focus{{border-color:var(--accent)}}\
button{{font:inherit;font-size:15px;font-weight:500;height:48px;padding:0 20px;border:1px solid transparent;\
border-radius:10px;cursor:pointer;color:#04121f;background:var(--accent)}}\
button:hover{{background:#3cc6f2}}\
section.images{{margin:48px auto 0;width:100%;max-width:860px}}\
.sec-head{{display:flex;align-items:baseline;gap:12px;margin:0 0 12px}}\
h2{{font-size:14px;font-weight:500;margin:0;color:var(--text)}}\
.count{{font-family:var(--mono);font-size:12px;color:var(--muted)}}\
ul.images-list{{list-style:none;margin:0;padding:0;display:grid;gap:4px;counter-reset:image}}\
ul.images-list a{{display:flex;align-items:center;gap:16px;min-height:56px;padding:10px 16px;border-radius:10px;\
background:var(--surface);border:1px solid var(--border);color:var(--text);text-decoration:none}}\
ul.images-list a:hover{{background:var(--surface2);border-color:var(--border2)}}\
ul.images-list a::before{{counter-increment:image;content:counter(image,decimal-leading-zero);\
font-family:var(--mono);font-size:12px;color:var(--muted);min-width:22px}}\
.img-text{{min-width:0;display:flex;flex-direction:column;gap:2px}}\
.img-title{{font-size:14px;font-weight:500;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}}\
.img-url{{font-family:var(--mono);font-size:12px;color:var(--muted);overflow:hidden;text-overflow:ellipsis;\
white-space:nowrap}}\
.empty{{padding:20px 24px;border-radius:12px;border:1px solid var(--border);background:var(--surface);\
color:var(--secondary);font-size:14px;line-height:1.55;text-align:left}}\
.empty strong{{display:block;color:var(--text);font-weight:500;margin-bottom:2px}}\
footer.local{{margin-top:auto;padding-top:16px;border-top:1px solid var(--border);display:flex;flex-wrap:wrap;\
align-items:center;justify-content:space-between;gap:8px 24px;font-size:12px;color:var(--muted)}}\
code{{font-family:var(--mono);font-size:12px;color:var(--secondary)}}\
.kbd{{font-family:var(--mono);font-size:11px;color:var(--secondary);background:var(--surface);\
border:1px solid var(--border);border-radius:4px;padding:1px 6px}}\
</style></head><body>\
<header class=\"brand\"><span class=\"wordmark\">Dockie</span></header>\
<main>\
<section class=\"launch\">\
<h1>Нова вкладка</h1>\
<form class=\"search\" id=\"c-search\" action=\"#\" method=\"get\">\
<input type=\"search\" name=\"q\" placeholder=\"Пошук або адреса\" autocomplete=\"off\" autofocus>\
<button type=\"submit\">Знайти</button></form>\
</section>\
<section class=\"images\" id=\"c-images\">{images_section}</section>\
<footer class=\"local\">\
<span>Дані зберігаються лише локально: <code>{data_dir}</code></span>\
<span>Команда <code>volume</code> у палітрі <span class=\"kbd\">Ctrl+K</span></span>\
</footer>\
</main>__SEARCH_SCRIPT__</body></html>",
        data_dir = escape_html(data_dir),
    );
    let html = html.replace("__SEARCH_SCRIPT__", &script);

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
        assert_eq!(containers_label(1), "1 вкладка працює");
        assert_eq!(containers_label(2), "2 вкладки працюють");
        assert_eq!(containers_label(4), "4 вкладки працюють");
        assert_eq!(containers_label(5), "5 вкладок працюють");
        assert_eq!(containers_label(11), "11 вкладок працюють");
        assert_eq!(containers_label(12), "12 вкладок працюють");
        assert_eq!(containers_label(21), "21 вкладка працює");
        assert_eq!(containers_label(22), "22 вкладки працюють");
        assert_eq!(paused_label(1), "1 на паузі");
    }

    #[test]
    fn start_url_contains_search_status_and_images() {
        let status = StartStatus { running: 1, paused: 0 };
        let default_search = "https://duckduckgo.com/?q={query}";
        let url = start_url(
            &[],
            &status,
            r"C:\Users\Test\AppData\Roaming\Dockie",
            default_search,
        );
        assert!(is_start_url(&url));
        let html = url.split_once(',').unwrap().1;
        let decoded = percent_decode(html);
        assert!(decoded.contains("id=\"c-search\""));
        assert!(decoded.contains("name=\"q\""));
        assert!(decoded.contains(&format!(
            "window.__dockieSearchTemplate = \"{default_search}\""
        )));
        assert!(decoded.contains("addEventListener('submit'"));
        assert!(decoded.contains("encodeURIComponent(query)"));
        assert!(!decoded.contains("action=\"https://duckduckgo.com/\""));
        assert!(!decoded.contains("1 вкладка працює"));
        assert!(!decoded.contains("status-row"));
        assert!(!decoded.contains("tagline"));
        assert!(decoded.contains("Збережених сторінок ще немає"));
        assert!(decoded.contains("Образи"));
        assert!(decoded.contains(r"C:\Users\Test\AppData\Roaming\Dockie"));
        assert!(decoded.contains("volume"));
        // Docker-blue palette without gradients or glow.
        assert!(decoded.contains("#0b1a2b"));
        assert!(decoded.contains("#0db7ed"));
        assert!(!decoded.contains("#161513"));
        assert!(!decoded.contains("radial-gradient"));
        assert!(!decoded.contains("linear-gradient"));
        assert!(decoded.contains("text-align:center"));

        let bookmarks = vec![Bookmark {
            url: "https://example.com/?a=1&b=2".into(),
            title: "A & B <test>".into(),
            added_at: 1,
        }];
        let paused = StartStatus { running: 2, paused: 1 };
        let decoded = percent_decode(
            start_url(&bookmarks, &paused, r"C:\Data", default_search)
                .split_once(',')
                .unwrap()
                .1,
        );
        assert!(decoded.contains("href=\"https://example.com/?a=1&amp;b=2\" target=\"_blank\""));
        assert!(decoded.contains(">A &amp; B &lt;test&gt;</span>"));
        assert!(!decoded.contains("2 вкладки працюють"));
        assert!(!decoded.contains("1 на паузі"));
    }

    #[test]
    fn start_url_embeds_configured_search_engine_safely() {
        let status = StartStatus { running: 1, paused: 0 };
        let template = "https://example.org/find?q={query}&x=</script>";
        let decoded = percent_decode(
            start_url(&[], &status, r"C:\Data", template)
                .split_once(',')
                .unwrap()
                .1,
        );
        // The raw `</script>` from the template must be escaped inside the JS literal.
        assert_eq!(decoded.matches("</script>").count(), 1);
        assert!(decoded.contains("x=\\u003c/script>"));
        assert!(decoded.contains("https://example.org/find?q={query}"));
        assert!(decoded.contains("window.__dockieSearchTemplate = "));
    }

    #[test]
    fn start_url_parses_as_url_even_with_bookmarks() {
        let bookmarks = vec![Bookmark {
            url: "https://example.com/?a=1&b=2".into(),
            title: "Привіт «світ» & <test>".into(),
            added_at: 1,
        }];
        let status = StartStatus { running: 3, paused: 1 };
        let start = start_url(
            &bookmarks,
            &status,
            r"C:\Users\Тест\AppData\Roaming\Dockie",
            "https://duckduckgo.com/?q={query}",
        );
        let parsed = url::Url::parse(&start).expect("start page URL must parse");
        assert!(is_start_url(parsed.as_str()));
    }

    #[test]
    fn images_section_html_switches_between_empty_state_and_list() {
        let empty = images_section_html(&[]);
        assert!(empty.contains("<span class=\"count\">0</span>"));
        assert!(empty.contains("Збережених сторінок ще немає"));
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
        assert!(!list.contains("Збережених сторінок ще немає"));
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
