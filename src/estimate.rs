use crate::fmt;
use crate::model::{self, DAY_MS, HOUR_MS, Usage};
use crate::pricing::{self, Quote, SIZES, Size};
use crate::scan::{Agent, Kind, Timeline};
use serde::Serialize;
use std::borrow::Cow;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Active,
    Wall,
}

/// Whether a subagent bills as its own VM or runs on its parent session's.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Subagents {
    Own,
    Shared,
}

pub struct Settings {
    pub since_ms: i64,
    pub now_ms: i64,
    /// Earliest event in all history; monthly scaling uses the full window once history predates it.
    pub history_start_ms: Option<i64>,
    pub idle_min: u32,
    pub size: &'static Size,
    pub subagents: Subagents,
}

/// Everything any output shows, computed once per settings change.
#[derive(Serialize)]
pub struct Estimate {
    pub size: &'static Size,
    pub idle_min: u32,
    pub subagent_vms: Subagents,
    /// Days of history the numbers cover; monthly figures are scaled from this.
    pub days_covered: f64,
    pub first_day: i64,
    pub projects: usize,
    pub sessions: usize,
    pub subagents: usize,
    /// Agents with activity in the window, in `Agent::ALL` order.
    pub agents: Vec<Agent>,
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
    session: &'a str,
    kind: Kind,
    agent: Agent,
    ts: &'a [i64],
}

impl Estimate {
    /// "Claude Code + Codex"; "coding agent" before anything is found.
    pub fn agents_label(&self) -> String {
        if self.agents.is_empty() {
            return "coding agent".to_owned();
        }
        self.agents.iter().map(|a| a.label()).collect::<Vec<_>>().join(" + ")
    }
}

pub fn compute(timelines: &[Timeline], s: &Settings) -> Estimate {
    let views: Vec<View> = timelines
        .iter()
        .filter_map(|t| {
            let lo = t.ts.partition_point(|&x| x < s.since_ms);
            let hi = t.ts.partition_point(|&x| x <= s.now_ms);
            (lo < hi).then(|| View {
                project: &t.project,
                session: &t.session,
                kind: t.kind,
                agent: t.agent,
                ts: &t.ts[lo..hi],
            })
        })
        .collect();

    let start = s.history_start_ms.unwrap_or(s.since_ms).max(s.since_ms);
    let days_covered = ((s.now_ms - start) as f64 / DAY_MS as f64).max(1.0);
    let first_day = start.div_euclid(DAY_MS);
    let days = (s.now_ms.div_euclid(DAY_MS) - first_day + 1) as usize;
    let idle_ms = i64::from(s.idle_min) * 60_000;
    let series = Series { first_day, days, month_scale: 30.0 / days_covered, size: s.size };

    let vms = vms(&views, s.subagents);
    let rows = project_rows(&views, &vms, idle_ms, s.size);
    Estimate {
        size: s.size,
        idle_min: s.idle_min,
        subagent_vms: s.subagents,
        days_covered,
        first_day,
        projects: rows.len(),
        sessions: views.iter().filter(|v| v.kind == Kind::Session).count(),
        subagents: views.iter().filter(|v| v.kind == Kind::Subagent).count(),
        agents: Agent::ALL.into_iter().filter(|a| views.iter().any(|v| v.agent == *a)).collect(),
        active: summarize(&model::active(vms.iter().map(|v| &*v.ts), idle_ms), &series),
        wall: summarize(&model::wall(vms.iter().map(|v| &*v.ts)), &series),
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

/// One billed VM: a single timeline, or with shared subagents a session merged with its subagents.
struct Vm<'a> {
    project: &'a str,
    ts: Cow<'a, [i64]>,
}

fn vms<'a>(views: &[View<'a>], subagents: Subagents) -> Vec<Vm<'a>> {
    if subagents == Subagents::Own {
        return views.iter().map(|v| Vm { project: v.project, ts: Cow::Borrowed(v.ts) }).collect();
    }
    let mut sessions: BTreeMap<(Agent, &str, &str), Vec<i64>> = BTreeMap::new();
    for v in views {
        sessions.entry((v.agent, v.project, v.session)).or_default().extend_from_slice(v.ts);
    }
    sessions
        .into_iter()
        .map(|((_, project, _), mut ts)| {
            ts.sort_unstable();
            Vm { project, ts: Cow::Owned(ts) }
        })
        .collect()
}

fn project_rows(views: &[View], vms: &[Vm], idle_ms: i64, size: &Size) -> Vec<ProjectRow> {
    let mut groups: BTreeMap<&str, (usize, usize, Vec<&[i64]>)> = BTreeMap::new();
    for v in views {
        let g = groups.entry(v.project).or_default();
        if v.kind == Kind::Subagent { g.1 += 1 } else { g.0 += 1 }
    }
    for vm in vms {
        groups.entry(vm.project).or_default().2.push(&vm.ts);
    }
    let names: Vec<&str> = groups.keys().copied().collect();
    let mut rows: Vec<ProjectRow> = groups
        .into_iter()
        .map(|(dir, (sessions, subagents, ts))| {
            let active_hours = model::active(ts.iter().copied(), idle_ms).vm_hours;
            let wall_hours = model::wall(ts.iter().copied()).vm_hours;
            ProjectRow {
                name: fmt::short_project_name(dir, &names),
                dir: dir.to_owned(),
                sessions,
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
