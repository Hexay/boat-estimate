use crate::fmt;
use crate::model::{self, DAY_MS, HOUR_MS, Usage};
use crate::pricing::{self, Quote, SIZES, Size};
use crate::scan::{Kind, Timeline};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Active,
    Wall,
}

pub struct Settings {
    pub since_ms: i64,
    pub now_ms: i64,
    pub idle_min: u32,
    pub size: &'static Size,
}

/// Everything any output shows, computed once per settings change.
#[derive(Serialize)]
pub struct Estimate {
    pub size: &'static Size,
    pub idle_min: u32,
    /// Days of history the numbers cover; monthly figures are scaled from this.
    pub days_covered: f64,
    pub first_day: i64,
    pub projects: usize,
    pub sessions: usize,
    pub subagents: usize,
    pub active: Summary,
    pub wall: Summary,
    /// Sorted by active VM-hours, highest first.
    pub project_rows: Vec<ProjectRow>,
}

#[derive(Serialize)]
pub struct Summary {
    pub vm_hours: f64,
    pub starts: usize,
    pub peak_at_once: usize,
    /// Most starts in a trailing minute / hour / day.
    pub peak_starts: [usize; 3],
    /// VM cost of the covered period at each size, before plans.
    pub cost_by_size: Vec<SizeCost>,
    /// Monthly cost on each plan at the chosen size.
    pub quotes: Vec<Quote>,
    pub cheapest: Option<usize>,
    pub daily_hours: Vec<f64>,
    pub daily_starts: Vec<u32>,
}

#[derive(Serialize)]
pub struct SizeCost {
    pub size: &'static str,
    pub usd: f64,
}

#[derive(Serialize)]
pub struct ProjectRow {
    /// `dir` with the prefix shared by sibling projects removed.
    pub name: String,
    /// Directory name under the Claude projects dir.
    pub dir: String,
    pub sessions: usize,
    pub subagents: usize,
    pub active_hours: f64,
    pub wall_hours: f64,
    pub active_usd: f64,
    pub wall_usd: f64,
}

impl Estimate {
    pub fn summary(&self, mode: Mode) -> &Summary {
        match mode {
            Mode::Active => &self.active,
            Mode::Wall => &self.wall,
        }
    }
}

struct View<'a> {
    project: &'a str,
    kind: Kind,
    ts: &'a [i64],
}

pub fn compute(timelines: &[Timeline], s: &Settings) -> Estimate {
    let views: Vec<View> = timelines
        .iter()
        .filter_map(|t| {
            let lo = t.ts.partition_point(|&x| x < s.since_ms);
            let hi = t.ts.partition_point(|&x| x <= s.now_ms);
            (lo < hi).then(|| View { project: &t.project, kind: t.kind, ts: &t.ts[lo..hi] })
        })
        .collect();

    let earliest = views.iter().map(|v| v.ts[0]).min().unwrap_or(s.since_ms).max(s.since_ms);
    let days_covered = ((s.now_ms - earliest) as f64 / DAY_MS as f64).max(1.0);
    let first_day = earliest.div_euclid(DAY_MS);
    let days = (s.now_ms.div_euclid(DAY_MS) - first_day + 1) as usize;
    let idle_ms = i64::from(s.idle_min) * 60_000;
    let series = Series { first_day, days, month_scale: 30.0 / days_covered, size: s.size };

    let rows = project_rows(&views, idle_ms, s.size);
    Estimate {
        size: s.size,
        idle_min: s.idle_min,
        days_covered,
        first_day,
        projects: rows.len(),
        sessions: views.iter().filter(|v| v.kind == Kind::Session).count(),
        subagents: views.iter().filter(|v| v.kind == Kind::Subagent).count(),
        active: summarize(&model::active(views.iter().map(|v| v.ts), idle_ms), &series),
        wall: summarize(&model::wall(views.iter().map(|v| v.ts)), &series),
        project_rows: rows,
    }
}

struct Series {
    first_day: i64,
    days: usize,
    month_scale: f64,
    size: &'static Size,
}

fn summarize(u: &Usage, s: &Series) -> Summary {
    let quotes = pricing::quote_all(u, s.size, s.month_scale);
    let cheapest = pricing::cheapest(&quotes);
    Summary {
        vm_hours: u.vm_hours,
        starts: u.starts.len(),
        peak_at_once: u.peak_concurrency(),
        peak_starts: [u.peak_starts(60_000), u.peak_starts(HOUR_MS), u.peak_starts(DAY_MS)],
        cost_by_size: SIZES.iter().map(|z| SizeCost { size: z.name, usd: u.vm_hours * z.usd_per_hour }).collect(),
        cheapest,
        quotes,
        daily_hours: u.daily_hours(s.first_day, s.days),
        daily_starts: u.daily_starts(s.first_day, s.days),
    }
}

fn project_rows(views: &[View], idle_ms: i64, size: &Size) -> Vec<ProjectRow> {
    let mut groups: BTreeMap<&str, Vec<&View>> = BTreeMap::new();
    for v in views {
        groups.entry(v.project).or_default().push(v);
    }
    let names: Vec<&str> = groups.keys().copied().collect();
    let mut rows: Vec<ProjectRow> = groups
        .into_iter()
        .map(|(dir, vs)| {
            let name = fmt::short_project_name(dir, &names);
            let subagents = vs.iter().filter(|v| v.kind == Kind::Subagent).count();
            let active_hours = model::active(vs.iter().map(|v| v.ts), idle_ms).vm_hours;
            let wall_hours = model::wall(vs.iter().map(|v| v.ts)).vm_hours;
            ProjectRow {
                name,
                dir: dir.to_owned(),
                sessions: vs.len() - subagents,
                subagents,
                active_hours,
                wall_hours,
                active_usd: active_hours * size.usd_per_hour,
                wall_usd: wall_hours * size.usd_per_hour,
            }
        })
        .collect();
    rows.sort_by(|a, b| b.active_hours.total_cmp(&a.active_hours));
    rows
}
