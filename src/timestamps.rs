use memchr::memmem::Finder;
use memchr::{memchr, memrchr};

pub const TIMESTAMP: &[u8] = b"\"timestamp\":\"";
/// Gemini CLI's `{"$set":{"lastUpdated":…}}` lines, appended after tool calls.
pub const LAST_UPDATED: &[u8] = b"\"lastUpdated\":\"";

/// Lines that end a gap while the VM was still working: a returning tool result, or a subagent
/// handing back. A gap bounded by one of these is busy time, not an idle stop. See [`is_busy`].
pub const TOOL_RESULT: &[u8] = b"\"type\":\"tool_result\"";
pub const TASK_NOTIFICATION: &[u8] = b"<task-notification>";

/// True when `line` carries a busy marker ([`TOOL_RESULT`] or [`TASK_NOTIFICATION`]).
pub fn is_busy(line: &[u8], markers: &[Finder]) -> bool {
    markers.iter().any(|m| m.find(line).is_some())
}

/// Calls `f(time, busy)` for the epoch-ms time after the first `key` (a finder for e.g.
/// [`TIMESTAMP`]) on each line in `chunk` (whole lines only), without parsing the JSON or copying
/// lines; `busy` is `is_busy` over that whole line against `markers`.
///
/// Takes the first match on a line, then skips to the next newline. Text inside strings
/// is escaped (`\"`), so only structural keys match; the nested ones seen in practice
/// (`attachment.timestamp`) equal the top-level value. Callers range-check to drop anything stray.
pub fn for_each(chunk: &[u8], key: &Finder, markers: &[Finder], mut f: impl FnMut(i64, bool)) {
    let mut pos = 0;
    while let Some(i) = key.find(&chunk[pos..]) {
        let at = pos + i;
        let value = at + key.needle().len();
        let line_start = memrchr(b'\n', &chunk[pos..at]).map_or(pos, |j| pos + j + 1);
        let line_end = memchr(b'\n', &chunk[value..]).map(|n| value + n);
        if let Some(t) = parse_iso_ms(&chunk[value..]) {
            f(t, is_busy(&chunk[line_start..line_end.unwrap_or(chunk.len())], markers));
        }
        match line_end {
            Some(e) => pos = e + 1,
            None => return,
        }
    }
}

/// Parses `YYYY-MM-DDTHH:MM:SS[.mmm]Z` (UTC, as Claude Code writes it).
fn parse_iso_ms(s: &[u8]) -> Option<i64> {
    if s.len() < 20 || s[4] != b'-' || s[7] != b'-' || s[10] != b'T' {
        return None;
    }
    let num = |a: usize, b: usize| -> Option<i64> {
        s[a..b].iter().try_fold(0i64, |acc, &c| c.is_ascii_digit().then(|| acc * 10 + i64::from(c - b'0')))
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

    fn collect(chunk: &[u8]) -> Vec<i64> {
        let mut out = Vec::new();
        for_each(chunk, &Finder::new(TIMESTAMP), &[], |t, _| out.push(t));
        out
    }

    #[test]
    fn one_timestamp_per_line_and_escaped_text_ignored() {
        let chunk = concat!(
            r#"{"type":"user","message":{"content":"say \"timestamp\":\"x\""},"timestamp":"2026-11-07T16:17:09.873Z"}"#,
            "\n",
            r#"{"type":"mode"}"#,
            "\n",
            r#"{"type":"attachment","attachment":{"timestamp":"1970-01-01T00:00:01Z"},"timestamp":"1970-01-01T00:00:01Z"}"#,
            "\n",
        );
        assert_eq!(collect(chunk.as_bytes()), vec![1_794_068_229_873, 1_000]);
    }

    #[test]
    fn busy_marker_is_per_line_not_leaked_across_lines() {
        let markers = [Finder::new(TOOL_RESULT), Finder::new(TASK_NOTIFICATION)];
        let chunk = concat!(
            r#"{"type":"user","content":[{"type":"tool_result"}],"timestamp":"2026-01-01T00:00:01.000Z"}"#,
            "\n",
            r#"{"type":"assistant","timestamp":"2026-01-01T00:00:02.000Z"}"#,
            "\n",
        );
        let mut out = Vec::new();
        for_each(chunk.as_bytes(), &Finder::new(TIMESTAMP), &markers, |t, busy| out.push((t, busy)));
        assert_eq!(out, vec![(1_767_225_601_000, true), (1_767_225_602_000, false)]);
    }

    #[test]
    fn epoch_and_leap_day() {
        assert_eq!(parse_iso_ms(b"1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso_ms(b"2024-02-29T00:00:00.000Z"), Some(1_709_164_800_000));
        assert_eq!(parse_iso_ms(b"not-a-date-at-all!!!"), None);
    }
}
