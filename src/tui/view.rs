use super::App;
use super::theme::{self, AMBER, CHIP, DIM, FG, GREEN, INK, RED, SKY, TEAL};
use super::widgets::{chip, columns, hbar, key};
use crate::estimate::{Mode, ProjectRow, Subagents, Summary};
use crate::fmt::{count, hours, thousands, truncate, usd, usd_short};
use crate::pricing::PLANS;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph, Row, Table};

const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const WIDE: u16 = 100;

pub fn draw(f: &mut Frame, app: &App) {
    let area = f.area();
    let wide = area.width >= WIDE;
    let mid_h = if wide { 12 } else { 19 };
    let [header, hero, mid, bottom, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(6),
        Constraint::Length(mid_h),
        Constraint::Min(5),
        Constraint::Length(1),
    ])
    .areas(area);
    let [charts, plans] = if wide {
        Layout::horizontal([Constraint::Fill(3), Constraint::Fill(2)]).areas(mid)
    } else {
        Layout::vertical([Constraint::Length(12), Constraint::Length(7)]).areas(mid)
    };

    let s = app.est.summary(app.mode);
    f.render_widget(header_line(app), header);
    f.render_widget(hero_panel(app, s), hero);
    draw_charts(f, charts, app, s);
    f.render_widget(plans_panel(s), plans);
    draw_projects(f, bottom, app);
    f.render_widget(footer_line(), footer);
}

fn panel(title: &str) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(CHIP))
        .title(Span::styled(format!(" {title} "), theme::bold(TEAL)))
}

fn header_line(app: &App) -> Paragraph<'static> {
    let size = &crate::pricing::SIZES[app.size];
    let period = app.periods[app.period].map_or("all time".to_owned(), |d| crate::fmt::count(d as usize, "day"));
    let (mode, mode_color) = match app.mode {
        Mode::Active => ("ACTIVE", GREEN),
        Mode::Wall => ("WALL CLOCK", AMBER),
    };
    let mut spans = vec![Span::styled(" ⛵ boat-estimate ", theme::bold(INK).bg(TEAL))];
    spans.extend(chip("period", period, theme::bold(FG)));
    spans.extend(chip("size", format!("{} · {}", size.name, size.spec), theme::bold(FG)));
    spans.extend(chip("idle", format!("{} min", app.idle_steps[app.idle]), theme::bold(FG)));
    spans.extend(chip("model", mode.to_owned(), theme::bold(mode_color)));
    let subagents = if app.subagents == Subagents::Own { "own VM" } else { "parent's VM" };
    spans.extend(chip("subagents", subagents.to_owned(), theme::bold(FG)));
    if let Some((since, _)) = &app.loading {
        let what = if *since == 0 {
            "all time".to_owned()
        } else {
            crate::fmt::count(((app.opts.now_ms - since) / crate::model::DAY_MS) as usize, "day")
        };
        spans.push(Span::styled(
            format!("  {} reading {what} of transcripts…", SPINNER[app.tick % SPINNER.len()]),
            Style::new().fg(AMBER),
        ));
    }
    Paragraph::new(Line::from(spans))
}

fn hero_panel(app: &App, s: &Summary) -> Paragraph<'static> {
    let e = &app.est;
    let block = panel(&format!("what your {} sessions would cost on boat", e.agents_label()));
    if let Some(err) = &app.error {
        return Paragraph::new(Span::styled(err.clone(), Style::new().fg(RED))).block(block);
    }
    if e.sessions + e.subagents == 0 {
        let msg =
            if app.loading.is_some() { "reading your transcripts…" } else { "no agent activity in this period" };
        return Paragraph::new(Span::styled(format!("  {msg}"), theme::dim())).block(block);
    }
    let other = e.summary(if app.mode == Mode::Active { Mode::Wall } else { Mode::Active });
    let other_label = if app.mode == Mode::Active { "if VMs never stop" } else { "if VMs stop when idle" };
    let mut lines = Vec::new();
    match s.cheapest.map(|i| &s.quotes[i]) {
        Some(q) => {
            lines.push(Line::from(vec![
                Span::styled(format!("  {}", usd(q.total_usd)), theme::bold(GREEN).add_modifier(Modifier::UNDERLINED)),
                Span::styled(" / month", theme::bold(FG)),
                Span::styled(format!("   on the ${} plan", q.plan.usd), Style::new().fg(FG)),
                Span::styled(
                    format!(
                        "      {other_label}: {}/mo",
                        other.cheapest.map_or("custom".into(), |i| usd(other.quotes[i].total_usd))
                    ),
                    theme::dim(),
                ),
            ]));
            let mut parts = vec![
                Span::styled("  plan ", theme::dim()),
                Span::styled(usd(q.plan.usd), Style::new().fg(TEAL)),
                Span::styled("  +  wallet ", theme::dim()),
                Span::styled(usd((q.vm_usd - q.plan.usd).max(0.0)), Style::new().fg(AMBER)),
                Span::styled("  +  extra starts ", theme::dim()),
                Span::styled(
                    format!("{} ({})", usd(q.starts.fees_usd), thousands(q.starts.extra)),
                    Style::new().fg(SKY),
                ),
            ];
            if q.vm_usd < q.plan.usd {
                parts.push(Span::styled(format!("   VM time {} fits inside the plan", usd(q.vm_usd)), theme::dim()));
            }
            lines.push(Line::from(parts));
        }
        None => lines.push(Line::from(Span::styled("  beyond the $2000 plan: needs a custom plan", theme::bold(RED)))),
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        format!(
            "  {} VM-hours · {} · peak {} at once · {} · {} · {}",
            hours(s.vm_hours),
            count(s.starts, "start"),
            s.peak_at_once,
            count(e.sessions, "session"),
            count(e.subagents, "subagent"),
            count(e.projects, "project"),
        ),
        theme::dim(),
    )));
    Paragraph::new(lines).block(block)
}

fn draw_charts(f: &mut Frame, area: Rect, app: &App, s: &Summary) {
    let [top, bottom] = Layout::vertical([Constraint::Fill(1), Constraint::Fill(1)]).areas(area);
    let plan = s.cheapest.map_or(&PLANS[0], |i| s.quotes[i].plan);
    let starts: Vec<f64> = s.daily_starts.iter().map(|&n| f64::from(n)).collect();
    let max_h = s.daily_hours.iter().cloned().fold(0.0, f64::max);
    let max_s = starts.iter().cloned().fold(0.0, f64::max);
    let charts = [
        (top, format!("VM-hours per day · max {}", hours(max_h)), &s.daily_hours, None),
        (
            bottom,
            format!("starts per day · max {} · ${} plan includes {}", max_s, plan.usd, plan.included_starts[2]),
            &starts,
            Some(plan.included_starts[2]),
        ),
    ];
    for (rect, title, values, limit) in charts {
        let block = panel(&title);
        let inner = block.inner(rect);
        f.render_widget(block, rect);
        if app.est.sessions + app.est.subagents > 0 {
            f.render_widget(Paragraph::new(columns(values, inner.width, inner.height, limit)), inner);
        }
    }
}

fn plans_panel(s: &Summary) -> Table<'static> {
    let rows = s.quotes.iter().enumerate().map(|(i, q)| {
        let best = s.cheapest == Some(i);
        let (note, note_style) = match (&q.blocker, best) {
            (Some(b), _) => (format!("✗ {b}"), Style::new().fg(RED)),
            (None, true) => ("✔ cheapest".to_owned(), theme::bold(GREEN)),
            (None, false) if q.starts.extra > 0 => {
                (format!("{} extra starts", thousands(q.starts.extra)), theme::dim())
            }
            (None, false) => (String::new(), theme::dim()),
        };
        let style = if best {
            theme::bold(GREEN)
        } else if q.blocker.is_some() {
            theme::dim()
        } else {
            Style::new().fg(FG)
        };
        Row::new(vec![
            Span::styled(if best { "▸" } else { " " }, theme::bold(GREEN)),
            Span::styled(format!("${}", q.plan.usd), style),
            Span::styled(format!("{}/mo", usd_short(q.total_usd)), style),
            Span::styled(note, note_style),
        ])
    });
    Table::new(rows, [Constraint::Length(1), Constraint::Length(6), Constraint::Length(12), Constraint::Fill(1)])
        .header(Row::new(["", "plan", "you'd pay", ""]).style(theme::dim()))
        .block(panel("plans"))
}

fn draw_projects(f: &mut Frame, area: Rect, app: &App) {
    let mut rows: Vec<&ProjectRow> = app.est.project_rows.iter().collect();
    let pick = |r: &ProjectRow| {
        if app.mode == Mode::Active { (r.active_hours, r.active_usd) } else { (r.wall_hours, r.wall_usd) }
    };
    rows.sort_by(|a, b| pick(b).0.total_cmp(&pick(a).0));
    let max = rows.first().map_or(0.0, |r| pick(r).0);
    let visible = usize::from(area.height.saturating_sub(3));
    let start = app.scroll.min(rows.len().saturating_sub(visible));
    let bar_w = usize::from(area.width / 4).clamp(8, 30);
    let body = rows.iter().enumerate().skip(start).take(visible).map(|(i, r)| {
        let (h, cost) = pick(r);
        let frac = if max > 0.0 { h / max } else { 0.0 };
        Row::new(vec![
            Span::styled(truncate(&r.name, 28), Style::new().fg(FG)),
            Span::styled(
                hbar(frac, bar_w),
                Style::new().fg(theme::gradient(1.0 - i as f64 / rows.len().max(1) as f64)),
            ),
            Span::styled(format!("{:>7}", hours(h)), Style::new().fg(FG)),
            Span::styled(format!("{:>10}", usd(cost)), Style::new().fg(TEAL)),
            Span::styled(format!("{:>5}", r.sessions), theme::dim()),
            Span::styled(format!("{:>6}", thousands(r.subagents)), theme::dim()),
        ])
    });
    let title = format!(
        "projects · {} of {} · VM cost at {} (not plan)",
        (start + 1).min(rows.len()),
        rows.len(),
        app.est.size.name
    );
    let widths = [
        Constraint::Length(29),
        Constraint::Length(bar_w as u16 + 1),
        Constraint::Length(8),
        Constraint::Length(11),
        Constraint::Length(6),
        Constraint::Length(7),
    ];
    let table = Table::new(body, widths)
        .header(Row::new(["project", "", "  VM-h", "      cost", " sess", "  subs"]).style(Style::new().fg(DIM)))
        .block(panel(&title));
    f.render_widget(table, area);
}

fn footer_line() -> Paragraph<'static> {
    let mut spans = Vec::new();
    for (k, what) in [
        ("←→", "period"),
        ("s", "size"),
        ("+/-", "idle"),
        ("a", "active/wall"),
        ("v", "subagent VMs"),
        ("↑↓", "scroll"),
        ("q", "quit"),
    ] {
        spans.extend(key(k, what));
    }
    Paragraph::new(Line::from(spans))
}
