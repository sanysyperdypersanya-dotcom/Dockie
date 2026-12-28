//! Copies cookies between Servo's in-memory cookie jar and `cookies.json`.

use std::path::Path;

use cookie::{Cookie, SameSite};
use servo::{CookieSource, Servo, StorageType};
use dockie::cookies::{effective_expiry, CookieRecord, CookieStore, SiteCookies};
use url::Url;

fn same_site_name(same_site: Option<SameSite>) -> &'static str {
    match same_site {
        Some(SameSite::Strict) => "Strict",
        Some(SameSite::Lax) => "Lax",
        Some(SameSite::None) => "None",
        None => "",
    }
}

/// Reads the cookies the engine currently holds and stores them in
/// `cookies.json` inside `data_dir`. Expired cookies are skipped.
pub fn save(servo: &Servo, data_dir: &Path, now: i64) {
    let mut store = CookieStore::default();
    let sites = servo
        .site_data_manager()
        .site_data(StorageType::Cookies);
    for site in sites {
        let site_name = site.name();
        let Ok(url) = Url::parse(&format!("https://{site_name}/")) else {
            continue;
        };
        let cookies = servo
            .site_data_manager()
            .cookies_for_url(url, CookieSource::HTTP);
        let mut records = Vec::new();
        for cookie in cookies {
            let expires = effective_expiry(
                now,
                cookie.expires_datetime().map(|dt| dt.unix_timestamp()),
                cookie.max_age().map(|d| d.whole_seconds()),
            );
            if expires.is_some_and(|when| when <= now) {
                continue;
            }
            records.push(CookieRecord {
                name: cookie.name().to_string(),
                value: cookie.value().to_string(),
                domain: cookie.domain().unwrap_or("").to_string(),
                path: cookie.path().unwrap_or("/").to_string(),
                secure: cookie.secure().unwrap_or(false),
                http_only: cookie.http_only().unwrap_or(false),
                same_site: same_site_name(cookie.same_site()).to_string(),
                expires,
            });
        }
        if !records.is_empty() {
            store.sites.push(SiteCookies {
                site: site_name,
                cookies: records,
            });
        }
    }

    let path = data_dir.join("cookies.json");
    if let Err(error) = store.save_to(&path) {
        log::warn!("could not save cookies: {error}");
    }
}

/// Gives previously saved cookies back to the engine.
pub fn restore(servo: &Servo, data_dir: &Path, now: i64) {
    let path = data_dir.join("cookies.json");
    let mut store = CookieStore::load_from(&path);
    store.prune_expired(now);
    let mut restored = 0usize;
    for site in &store.sites {
        let Ok(url) = Url::parse(&format!("https://{}/", site.site)) else {
            continue;
        };
        for record in &site.cookies {
            let path = if record.path.is_empty() {
                "/".to_string()
            } else {
                record.path.clone()
            };
            let mut builder = Cookie::build((record.name.clone(), record.value.clone()))
                .path(path)
                .secure(record.secure)
                .http_only(record.http_only);
            if !record.domain.is_empty() {
                builder = builder.domain(record.domain.clone());
            }
            match record.same_site.as_str() {
                "Strict" => builder = builder.same_site(SameSite::Strict),
                "Lax" => builder = builder.same_site(SameSite::Lax),
                "None" => builder = builder.same_site(SameSite::None),
                _ => {},
            }
            if let Some(expires) = record.expires {
                if let Ok(datetime) = cookie::time::OffsetDateTime::from_unix_timestamp(expires) {
                    builder = builder.expires(datetime);
                }
            }
            servo
                .site_data_manager()
                .set_cookie_for_url(url.clone(), builder.build(), None);
            restored += 1;
        }
    }
    log::info!("restored {restored} cookies");
}
