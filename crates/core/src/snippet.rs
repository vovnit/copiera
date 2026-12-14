//! Snippet placeholder expansion.
//!
//! Supported placeholders (case-insensitive):
//! * `{{date}}` → `2026-12-13`, `{{time}}` → `15:04`, `{{datetime}}` → `2026-12-13 15:04`
//! * `{{date:%d/%m/%Y}}` — strftime subset: `%Y %y %m %d %H %M %S %%`
//! * `{{clipboard}}` — current clipboard text
//! * `{{cursor}}` — where the caret should land after pasting (removed from the output)
//!
//! Unknown placeholders are left untouched, so snippets that contain `{{` for other
//! reasons (templates, Handlebars) are safe.

use crate::clock::Millis;

#[derive(Debug, Clone, Default)]
pub struct ExpansionContext {
    pub now: Millis,
    /// Local UTC offset in minutes (e.g. +60 for Paris in winter). Supplied by the platform,
    /// which knows the user's time zone better than a Rust library could on every OS.
    pub utc_offset_minutes: i32,
    pub clipboard: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expansion {
    pub text: String,
    /// Caret position in UTF-16 code units (what AppKit, UIKit, Android and WinUI use).
    pub cursor_utf16: Option<u32>,
}

pub fn expand(body: &str, ctx: &ExpansionContext) -> Expansion {
    let mut out = String::with_capacity(body.len());
    let mut cursor = None;
    let mut rest = body;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let token = after[..end].trim();
        let (name, arg) = match token.split_once(':') {
            Some((n, a)) => (n.trim().to_ascii_lowercase(), Some(a)),
            None => (token.to_ascii_lowercase(), None),
        };
        let local = ctx.now + i64::from(ctx.utc_offset_minutes) * 60_000;
        match (name.as_str(), arg) {
            ("date", None) => out.push_str(&format_time(local, "%Y-%m-%d")),
            ("time", None) => out.push_str(&format_time(local, "%H:%M")),
            ("datetime", None) => out.push_str(&format_time(local, "%Y-%m-%d %H:%M")),
            ("date" | "time" | "datetime", Some(fmt)) => out.push_str(&format_time(local, fmt)),
            ("clipboard", None) => out.push_str(ctx.clipboard.as_deref().unwrap_or_default()),
            ("cursor", None) if cursor.is_none() => {
                cursor = Some(out.encode_utf16().count() as u32);
            }
            _ => out.push_str(&rest[start..start + 2 + end + 2]),
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    Expansion { text: out, cursor_utf16: cursor }
}

/// Formats local epoch milliseconds with a small strftime subset.
fn format_time(local_ms: Millis, fmt: &str) -> String {
    let secs = local_ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let (hh, mm, ss) = (sod / 3600, (sod % 3600) / 60, sod % 60);
    let mut out = String::new();
    let mut chars = fmt.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('Y') => out.push_str(&format!("{y:04}")),
            Some('y') => out.push_str(&format!("{:02}", y.rem_euclid(100))),
            Some('m') => out.push_str(&format!("{m:02}")),
            Some('d') => out.push_str(&format!("{d:02}")),
            Some('H') => out.push_str(&format!("{hh:02}")),
            Some('M') => out.push_str(&format!("{mm:02}")),
            Some('S') => out.push_str(&format!("{ss:02}")),
            Some('%') => out.push('%'),
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

/// Howard Hinnant's days-from-civil inverse; valid for the proleptic Gregorian calendar.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-12-13T14:05:09Z
    const NOW: Millis = 1_797_170_709_000;

    fn ctx() -> ExpansionContext {
        ExpansionContext { now: NOW, utc_offset_minutes: 60, clipboard: Some("CLIP".into()) }
    }

    #[test]
    fn dates_with_offset() {
        assert_eq!(expand("{{date}}", &ctx()).text, "2026-12-13");
        assert_eq!(expand("{{time}}", &ctx()).text, "15:05");
        assert_eq!(expand("{{ DATE:%d/%m/%Y }}", &ctx()).text, "13/12/2026");
        assert_eq!(expand("{{datetime:%y%m%d-%H%M%S}}", &ctx()).text, "261213-150509");
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
    }

    #[test]
    fn clipboard_cursor_and_unknown() {
        let e = expand("Привет {{clipboard}}, {{cursor}}!\n{{unknown}} {{ broken", &ctx());
        assert_eq!(e.text, "Привет CLIP, !\n{{unknown}} {{ broken");
        assert_eq!(e.cursor_utf16, Some(13));
        assert_eq!(expand("no placeholders", &ctx()).cursor_utf16, None);
    }
}
