use memchr::memmem::Finder;
use std::sync::LazyLock;

static KEY: LazyLock<Finder<'static>> = LazyLock::new(|| Finder::new(b"\"timestamp\":\""));

/// Epoch milliseconds of a transcript line's `timestamp`, without parsing the JSON.
///
/// Takes the first `"timestamp":"` on the line. Text inside strings is escaped (`\"`), so only
/// structural keys match; the nested ones seen in practice (`attachment.timestamp`) equal the
/// top-level value. Callers range-check the result to drop anything stray.
pub fn line_timestamp(line: &[u8]) -> Option<i64> {
    let start = KEY.find(line)? + KEY.needle().len();
    parse_iso_ms(line.get(start..)?)
}

/// Parses `YYYY-MM-DDTHH:MM:SS[.mmm]Z` (UTC, as Claude Code writes it).
fn parse_iso_ms(s: &[u8]) -> Option<i64> {
    if s.len() < 20 || s[4] != b'-' || s[7] != b'-' || s[10] != b'T' {
        return None;
    }
    let num = |a: usize, b: usize| -> Option<i64> {
        s[a..b].iter().try_fold(0i64, |acc, &c| {
            c.is_ascii_digit().then(|| acc * 10 + i64::from(c - b'0'))
        })
    };
    let days = days_from_civil(num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let secs = ((days * 24 + num(11, 13)?) * 60 + num(14, 16)?) * 60 + num(17, 19)?;
    let millis = if s[19] == b'.' && s.len() >= 23 { num(20, 23)? } else { 0 };
    Some(secs * 1000 + millis)
}

/// Days since 1970-01-01 (Howard Hinnant's civil-from-days inverse).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_top_level_timestamp() {
        let line = br#"{"type":"user","message":{"content":"say \"timestamp\":\"x\""},"timestamp":"2026-11-07T16:17:09.873Z"}"#;
        assert_eq!(line_timestamp(line), Some(1_794_068_229_873));
    }

    #[test]
    fn epoch_and_leap_day() {
        assert_eq!(parse_iso_ms(b"1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso_ms(b"2024-02-29T00:00:00.000Z"), Some(1_709_164_800_000));
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(line_timestamp(br#"{"type":"mode"}"#), None);
        assert_eq!(parse_iso_ms(b"not-a-date-at-all!!!"), None);
    }
}
