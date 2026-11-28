use super::theme::{self, CHIP, FG};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

const EIGHTHS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
const LEFT_EIGHTHS: [char; 9] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉', '█'];

/// Column chart keeping the newest values that fit in `width`, each column widened to fill it.
/// Rows shade by height; columns above `limit` shade amber to red instead.
pub fn columns(values: &[f64], width: u16, height: u16, limit: Option<f64>) -> Vec<Line<'static>> {
    let width = usize::from(width);
    let col = (width / values.len().max(1)).max(1);
    let shown = &values[values.len().saturating_sub(width / col)..];
    let max = shown.iter().cloned().fold(0.0, f64::max);
    let h = usize::from(height);
    (0..h)
        .rev()
        .map(|row| {
            let spans: Vec<Span> = shown
                .iter()
                .map(|&v| {
                    let level = if max > 0.0 { (v / max * (h * 8) as f64).round() as usize } else { 0 };
                    let cell = EIGHTHS[level.saturating_sub(row * 8).min(8)];
                    let color = match limit {
                        Some(l) if v > l => theme::heat((v - l) / (max - l).max(1.0)),
                        _ => theme::gradient(row as f64 / h.max(1) as f64),
                    };
                    Span::styled(cell.to_string().repeat(col), Style::new().fg(color))
                })
                .collect();
            Line::from(spans)
        })
        .collect()
}

/// Horizontal bar `width` cells long, filled to `frac`, with eighth-cell resolution.
pub fn hbar(frac: f64, width: usize) -> String {
    let eighths = (frac.clamp(0.0, 1.0) * (width * 8) as f64).round() as usize;
    let mut s = "█".repeat(eighths / 8);
    if !eighths.is_multiple_of(8) {
        s.push(LEFT_EIGHTHS[eighths % 8]);
    }
    format!("{s:<width$}")
}

/// `label value` pair for the header, value on a chip background.
pub fn chip(label: &str, value: String, value_style: Style) -> [Span<'static>; 2] {
    [Span::styled(format!("  {label} "), theme::dim()), Span::styled(format!(" {value} "), value_style.bg(CHIP))]
}

pub fn key(k: &str, what: &str) -> [Span<'static>; 2] {
    [Span::styled(format!(" {k} "), theme::bold(theme::TEAL)), Span::styled(format!("{what} "), Style::new().fg(FG))]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hbar_fills_by_eighths() {
        assert_eq!(hbar(0.5, 4), "██  ");
        assert_eq!(hbar(1.0 / 16.0, 2), "▏ ");
    }

    #[test]
    fn columns_keep_newest() {
        let lines = columns(&[1.0, 2.0, 4.0], 2, 1, None);
        let text: String = lines[0].spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(text, "▄█");
    }
}
