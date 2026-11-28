pub fn usd(v: f64) -> String {
    let cents = (v * 100.0).round() as u64;
    format!("${}.{:02}", thousands((cents / 100) as usize), cents % 100)
}

/// Whole dollars above $1,000, cents below.
pub fn usd_short(v: f64) -> String {
    if v >= 1000.0 { format!("${}", thousands(v.round() as usize)) } else { usd(v) }
}

/// "1 day", "3,009 sessions".
pub fn count(n: usize, noun: &str) -> String {
    if n == 1 { format!("1 {noun}") } else { format!("{} {noun}s", thousands(n)) }
}

pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn hours(h: f64) -> String {
    if h >= 100.0 { thousands(h.round() as usize) } else { format!("{h:.1}") }
}

pub fn truncate(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) if max > 0 => {
            let cut = s[..i].char_indices().last().map_or(0, |(j, _)| j);
            format!("{}…", &s[..cut])
        }
        _ => s.to_owned(),
    }
}

const SPARK: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

pub fn sparkline(values: &[f64]) -> String {
    let max = values.iter().cloned().fold(0.0, f64::max);
    values
        .iter()
        .map(|&v| if max <= 0.0 || v <= 0.0 { ' ' } else { SPARK[((v / max) * 7.0).round() as usize] })
        .collect()
}

/// Claude stores projects as their path with `/` turned into `-` (`-srv-agents-work-boat`).
/// Drops the longest `-`-ended prefix that 3+ other projects share, so siblings read as `boat`.
pub fn short_project_name(name: &str, all: &[&str]) -> String {
    let cuts = name.match_indices('-').map(|(i, _)| i + 1).filter(|&i| i < name.len());
    cuts.rev()
        .find(|&i| all.iter().filter(|o| **o != name && o.starts_with(&name[..i])).count() >= 3)
        .map_or_else(|| name.trim_start_matches('-').to_owned(), |i| name[i..].to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_and_counts() {
        assert_eq!(usd(1234.567), "$1,234.57");
        assert_eq!(usd(0.004), "$0.00");
        assert_eq!(usd_short(3366.55), "$3,367");
        assert_eq!(thousands(1_200_000), "1,200,000");
        assert_eq!(thousands(999), "999");
    }

    #[test]
    fn truncates_on_char_boundary() {
        assert_eq!(truncate("bluemap-reverse", 8), "bluemap…");
        assert_eq!(truncate("short", 8), "short");
    }

    #[test]
    fn shortens_sibling_projects() {
        let all = [
            "-srv-agents-work-boat",
            "-srv-agents-work-bluemap-reverse",
            "-srv-agents-work-acacia",
            "-srv-agents-work-chips",
            "-home-agent",
        ];
        assert_eq!(short_project_name(all[0], &all), "boat");
        assert_eq!(short_project_name(all[1], &all), "bluemap-reverse");
        assert_eq!(short_project_name(all[4], &all), "home-agent");
    }
}
