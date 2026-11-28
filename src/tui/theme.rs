use ratatui::style::{Color, Modifier, Style};

pub const TEAL: Color = Color::Rgb(45, 212, 191);
pub const SKY: Color = Color::Rgb(56, 189, 248);
pub const BLUE: Color = Color::Rgb(59, 130, 246);
pub const GREEN: Color = Color::Rgb(74, 222, 128);
pub const AMBER: Color = Color::Rgb(251, 191, 36);
pub const RED: Color = Color::Rgb(248, 113, 113);
pub const FG: Color = Color::Rgb(226, 232, 240);
pub const DIM: Color = Color::Rgb(100, 116, 139);
pub const CHIP: Color = Color::Rgb(30, 41, 59);
pub const INK: Color = Color::Rgb(15, 23, 42);

pub fn dim() -> Style {
    Style::new().fg(DIM)
}

pub fn bold(c: Color) -> Style {
    Style::new().fg(c).add_modifier(Modifier::BOLD)
}

/// BLUE at 0.0 through SKY to TEAL at 1.0.
pub fn gradient(t: f64) -> Color {
    let t = t.clamp(0.0, 1.0);
    let (a, b, u) = if t < 0.5 { (BLUE, SKY, t * 2.0) } else { (SKY, TEAL, t * 2.0 - 1.0) };
    lerp(a, b, u)
}

/// AMBER at 0.0 to RED at 1.0, for usage past an included limit.
pub fn heat(t: f64) -> Color {
    lerp(AMBER, RED, t.clamp(0.0, 1.0))
}

fn lerp(a: Color, b: Color, u: f64) -> Color {
    let (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) = (a, b) else {
        return a;
    };
    let mix = |x: u8, y: u8| (f64::from(x) + (f64::from(y) - f64::from(x)) * u).round() as u8;
    Color::Rgb(mix(r1, r2), mix(g1, g2), mix(b1, b2))
}
