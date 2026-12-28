//! Calendar helpers without external crates: civil dates from Unix timestamps,
//! ISO-8601 UTC formatting/parsing (for `history.txt`) and local date/time
//! parts for the history page.

/// Converts seconds since the Unix epoch to `(year, month, day, hour, minute, second)` in UTC.
pub fn civil_from_unix(secs: u64) -> (i32, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    (
        year,
        month,
        day,
        (rem / 3_600) as u32,
        ((rem % 3_600) / 60) as u32,
        (rem % 60) as u32,
    )
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Inverse of [`civil_from_unix`] for years from 1970 on. Returns `None` for
/// out-of-range fields (month 13, February 30, hour 24, ...).
pub fn unix_from_civil(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
) -> Option<u64> {
    if year < 1970 || !(1..=12).contains(&month) {
        return None;
    }
    if day == 0 || day > days_in_month(year, month) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    if days < 0 {
        return None;
    }
    Some(days as u64 * 86_400 + hour as u64 * 3_600 + minute as u64 * 60 + second as u64)
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    // Howard Hinnant's algorithm (days since 1970-01-01).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = if month <= 2 { year + 1 } else { year };
    (year as i32, month, day)
}

fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let year = year as i64 - if month <= 2 { 1 } else { 0 };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = (year - era * 400) as u64;
    let mp = if month > 2 {
        month as u64 - 3
    } else {
        month as u64 + 9
    };
    let doy = (153 * mp + 2) / 5 + day as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// Formats a Unix timestamp as `YYYY-MM-DDTHH:MM:SSZ` (UTC).
pub fn format_iso_utc(secs: u64) -> String {
    let (year, month, day, hour, minute, second) = civil_from_unix(secs);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Parses the strict `YYYY-MM-DDTHH:MM:SSZ` form produced by [`format_iso_utc`].
pub fn parse_iso_utc(text: &str) -> Option<u64> {
    let bytes = text.as_bytes();
    if bytes.len() != 20 {
        return None;
    }
    if bytes[4] != b'-' || bytes[7] != b'-' || bytes[10] != b'T' || bytes[13] != b':' || bytes[16] != b':' || bytes[19] != b'Z' {
        return None;
    }
    let number = |range: core::ops::Range<usize>| -> Option<u32> {
        let part = &text[range];
        if !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        part.parse().ok()
    };
    let year = number(0..4)? as i32;
    let month = number(5..7)?;
    let day = number(8..10)?;
    let hour = number(11..13)?;
    let minute = number(14..16)?;
    let second = number(17..19)?;
    unix_from_civil(year, month, day, hour, minute, second)
}

/// Local date and time parts `(year, month, day, hour, minute)`.
#[cfg(target_os = "windows")]
pub fn local_parts(secs: u64) -> (i32, u32, u32, u32, u32) {
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    unsafe extern "system" {
        fn SystemTimeToTzSpecificLocalTime(
            time_zone: *const core::ffi::c_void,
            universal_time: *const SystemTime,
            local_time: *mut SystemTime,
        ) -> i32;
    }
    let (year, month, day, hour, minute, second) = civil_from_unix(secs);
    let utc = SystemTime {
        year: year as u16,
        month: month as u16,
        day_of_week: 0,
        day: day as u16,
        hour: hour as u16,
        minute: minute as u16,
        second: second as u16,
        milliseconds: 0,
    };
    let mut local = SystemTime::default();
    let ok = unsafe { SystemTimeToTzSpecificLocalTime(core::ptr::null(), &utc, &mut local) };
    if ok != 0 {
        (
            local.year as i32,
            local.month as u32,
            local.day as u32,
            local.hour as u32,
            local.minute as u32,
        )
    } else {
        (year, month, day, hour, minute)
    }
}

/// Local date and time parts `(year, month, day, hour, minute)`; UTC fallback.
#[cfg(not(target_os = "windows"))]
pub fn local_parts(secs: u64) -> (i32, u32, u32, u32, u32) {
    let (year, month, day, hour, minute, _second) = civil_from_unix(secs);
    (year, month, day, hour, minute)
}

/// Ukrainian genitive month name used in dates like «28 грудня 2026».
pub fn month_name_uk(month: u32) -> &'static str {
    match month {
        1 => "січня",
        2 => "лютого",
        3 => "березня",
        4 => "квітня",
        5 => "травня",
        6 => "червня",
        7 => "липня",
        8 => "серпня",
        9 => "вересня",
        10 => "жовтня",
        11 => "листопада",
        12 => "грудня",
        _ => "",
    }
}

/// "28 грудня 2026".
pub fn date_label_uk(year: i32, month: u32, day: u32) -> String {
    format!("{day} {} {year}", month_name_uk(month))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_known_utc_timestamps() {
        assert_eq!(format_iso_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_iso_utc(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(format_iso_utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(format_iso_utc(1_798_464_340), "2026-12-28T13:25:40Z");
    }

    #[test]
    fn civil_and_unix_roundtrip() {
        for secs in [0, 1, 86_399, 86_400, 951_782_400, 1_700_000_000, 1_900_000_000] {
            let (y, m, d, hh, mm, ss) = civil_from_unix(secs);
            assert_eq!(unix_from_civil(y, m, d, hh, mm, ss), Some(secs));
            assert_eq!(parse_iso_utc(&format_iso_utc(secs)), Some(secs));
        }
    }

    #[test]
    fn rejects_invalid_dates_and_garbage() {
        assert_eq!(unix_from_civil(2023, 13, 1, 0, 0, 0), None);
        assert_eq!(unix_from_civil(2023, 2, 29, 0, 0, 0), None);
        assert_eq!(unix_from_civil(2024, 2, 30, 0, 0, 0), None);
        assert_eq!(unix_from_civil(2024, 2, 29, 24, 0, 0), None);
        assert_eq!(unix_from_civil(1969, 12, 31, 23, 59, 59), None);
        assert_eq!(parse_iso_utc("not a date"), None);
        assert_eq!(parse_iso_utc("2023-11-14T22:13:20"), None);
        assert_eq!(parse_iso_utc("2023-11-14 22:13:20Z"), None);
        assert_eq!(parse_iso_utc("2023-13-01T00:00:00Z"), None);
        assert_eq!(parse_iso_utc("2023-02-29T00:00:00Z"), None);
        assert_eq!(parse_iso_utc(""), None);
    }

    #[test]
    fn local_parts_are_close_to_utc() {
        let secs = 1_700_000_000;
        let (ly, lm, ld, lh, lmin) = local_parts(secs);
        assert!((1..=12).contains(&lm));
        assert!(lh < 24 && lmin < 60);
        let (uy, um, ud, _, _, _) = civil_from_unix(secs);
        let local_days = days_from_civil(ly, lm, ld);
        let utc_days = days_from_civil(uy, um, ud);
        assert!((local_days - utc_days).abs() <= 1);
    }

    #[test]
    fn ukrainian_month_and_date_labels() {
        assert_eq!(month_name_uk(1), "січня");
        assert_eq!(month_name_uk(12), "грудня");
        assert_eq!(month_name_uk(0), "");
        assert_eq!(month_name_uk(13), "");
        assert_eq!(date_label_uk(2026, 12, 28), "28 грудня 2026");
    }
}
