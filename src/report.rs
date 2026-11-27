use crate::model::{self, HOUR_MS, Usage};
use crate::pricing::{self, PRICES_CHECKED, Quote, SIZES, Size};
use crate::scan::{Kind, Timeline};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub struct Report<'a> {
    pub root: &'a Path,
    pub days: u32,
    pub idle_min: u32,
    pub size: &'static Size,
    pub timelines: &'a [Timeline],
    pub active: &'a Usage,
    pub wall: &'a Usage,
}

pub fn print(r: &Report, by_project: bool) {
    print_header(r);
    print_size_table(r);
    print_limits(r);
    print_plans(r);
    if by_project {
        print_projects(r);
    }
    println!(
        "\nactive = VM stops after {} min without events (--idle); wall = first to last event.\n\
         Every session and subagent gets its own VM; each start/resume/fork is one boat start.\n\
         Prices: docs.boat.dev/pricing, checked {PRICES_CHECKED}. Transcripts: {}",
        r.idle_min,
        r.root.display()
    );
}

fn print_header(r: &Report) {
    let projects: BTreeSet<&str> = r.timelines.iter().map(|t| t.project.as_str()).collect();
    let count = |k: Kind| r.timelines.iter().filter(|t| t.kind == k).count();
    println!(
        "boat-estimate · last {} days · {} projects · {} sessions · {} subagents\n",
        r.days,
        projects.len(),
        thousands(count(Kind::Session)),
        thousands(count(Kind::Subagent)),
    );
}

fn print_size_table(r: &Report) {
    print!("{:<12}{:>10}", "VM time", "hours");
    SIZES.iter().for_each(|s| print!("{:>11}", s.name));
    println!();
    for (label, u) in [("active", r.active), ("wall clock", r.wall)] {
        print!("{label:<12}{:>10.1}", u.vm_hours);
        SIZES.iter().for_each(|s| print!("{:>11}", usd(u.vm_hours * s.usd_per_hour)));
        println!();
    }
    println!();
}

fn print_limits(r: &Report) {
    let a = r.active;
    println!(
        "starts      active {} (peak {}/min · {}/hour · {}/day) · wall {}",
        thousands(a.starts.len()),
        a.peak_starts(60_000),
        a.peak_starts(HOUR_MS),
        a.peak_starts(24 * HOUR_MS),
        thousands(r.wall.starts.len()),
    );
    println!(
        "at once     active peak {} · wall peak {}   ($20 plan: 12/min · 60/hour · 200/day, 100 at once)\n",
        a.peak_concurrency(),
        r.wall.peak_concurrency(),
    );
}

fn print_plans(r: &Report) {
    let scale = 30.0 / f64::from(r.days);
    println!("cheapest boat plan per month ({} · {}):", r.size.name, r.size.spec);
    for (label, u) in [("active", r.active), ("wall clock", r.wall)] {
        let quotes = pricing::quote_all(u, r.size, scale);
        match pricing::cheapest(&quotes) {
            Some(q) => println!("  {label:<11} {}", describe(q, &quotes)),
            None => println!(
                "  {label:<11} beyond the $2000 plan ({}): needs a custom plan",
                quotes.last().and_then(|q| q.blocker.as_deref()).unwrap_or("")
            ),
        }
    }
}

fn describe(q: &Quote, all: &[Quote]) -> String {
    let plan = q.plan.usd;
    let mut s = format!("${plan} plan → {}/mo   VM {}", usd(q.total_usd), usd(q.vm_usd));
    if q.vm_usd > plan {
        s += &format!(" = plan + {} from wallet", usd(q.vm_usd - plan));
    } else {
        s += " inside plan";
    }
    if q.starts.extra > 0 {
        s += &format!(" · {} extra starts {}", thousands(q.starts.extra), usd(q.starts.fees_usd));
    }
    if let Some(o) = all.iter().find(|o| o.plan.usd < plan) {
        let why = match &o.blocker {
            Some(b) => b.clone(),
            None => format!("{} with {} extra starts", usd(o.total_usd), thousands(o.starts.extra)),
        };
        s += &format!("   (${} plan: {why})", o.plan.usd);
    }
    s
}

fn print_projects(r: &Report) {
    let mut groups: BTreeMap<&str, Vec<&Timeline>> = BTreeMap::new();
    for t in r.timelines {
        groups.entry(&t.project).or_default().push(t);
    }
    let mut rows: Vec<(&str, usize, usize, f64, f64)> = groups
        .into_iter()
        .map(|(name, tls)| {
            let subs = tls.iter().filter(|t| t.kind == Kind::Subagent).count();
            let act = model::active(tls.iter().copied(), i64::from(r.idle_min) * 60_000).vm_hours;
            (name, tls.len() - subs, subs, act, model::wall(tls.iter().copied()).vm_hours)
        })
        .collect();
    rows.sort_by(|a, b| b.3.total_cmp(&a.3));
    println!("\n{:<44}{:>9}{:>10}{:>10}{:>10}{:>11}", "project", "sessions", "subagents", "active h", "wall h", r.size.name);
    for (name, sessions, subs, act, wall) in rows {
        println!(
            "{:<44}{sessions:>9}{subs:>10}{act:>10.1}{wall:>10.1}{:>11}",
            truncate(name, 43),
            usd(act * r.size.usd_per_hour)
        );
    }
}

fn usd(v: f64) -> String {
    let cents = (v * 100.0).round() as u64;
    format!("${}.{:02}", thousands((cents / 100) as usize), cents % 100)
}

fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn truncate(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i - 1]),
        None => s.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_money_and_counts() {
        assert_eq!(usd(1234.567), "$1,234.57");
        assert_eq!(usd(0.004), "$0.00");
        assert_eq!(thousands(1_200_000), "1,200,000");
        assert_eq!(thousands(999), "999");
    }
}
