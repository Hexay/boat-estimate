use crate::estimate::{Estimate, Mode, Subagents, Summary};
use crate::fmt::{count, hours, sparkline, thousands, truncate, usd};
use crate::pricing::{PRICES_CHECKED, SIZES};
use std::fmt::Display;

/// ANSI styling for the plain report; a no-op when color is off.
struct Paint(bool);

const BOLD: &str = "1";
const DIM: &str = "2";
const TEAL: &str = "38;2;45;212;191";
const SKY: &str = "38;2;56;189;248";
const AMBER: &str = "38;2;251;191;36";
const RED: &str = "38;2;248;113;113";

impl Paint {
    fn p(&self, s: impl Display, code: &str) -> String {
        if self.0 { format!("\x1b[{code}m{s}\x1b[0m") } else { s.to_string() }
    }
}

pub fn print(e: &Estimate, dirs: &str, color: bool, by_project: bool) {
    let c = Paint(color);
    println!(
        "{} {}",
        c.p(" ⛵ boat-estimate ", "1;38;2;15;23;42;48;2;45;212;191"),
        c.p(
            format!(
                "{} · {} · {} · {} · {}",
                e.agents_label(),
                count(e.days_covered.round() as usize, "day"),
                count(e.projects, "project"),
                count(e.sessions, "session"),
                count(e.subagents, "subagent")
            ),
            DIM
        )
    );
    println!();
    print_headline(&c, e);
    print_size_table(&c, e);
    for (label, mode) in [("active", Mode::Active), ("wall  ", Mode::Wall)] {
        let s = e.summary(mode);
        println!("{} {}  {}", c.p(label, DIM), c.p(sparkline(&s.daily_hours), SKY), c.p("VM-hours per day", DIM));
    }
    println!();
    for (label, mode) in [("active", Mode::Active), ("wall clock", Mode::Wall)] {
        print_plan(&c, label, e.summary(mode));
    }
    if by_project {
        print_projects(&c, e);
    }
    let vms = match e.subagent_vms {
        Subagents::Own => "Every session and subagent gets its own VM (--subagents shared: on the parent's VM)",
        Subagents::Shared => "Subagents run on their parent session's VM (--subagents own: a VM each)",
    };
    println!(
        "\n{}",
        c.p(
            format!(
                "active = VM stops after {} min without events (--idle); wall = first to last event.\n\
                 {vms}; each start/resume/fork is one boat start.\n\
                 Prices: docs.boat.dev/pricing, checked {PRICES_CHECKED}. Transcripts: {}",
                e.idle_min, dirs
            ),
            DIM
        )
    );
}

fn print_headline(c: &Paint, e: &Estimate) {
    let (a, w) = (&e.active, &e.wall);
    let total = |s: &Summary| s.cheapest.map(|i| usd(s.quotes[i].total_usd)).unwrap_or_else(|| "custom plan".into());
    println!(
        "  {} {}   {} {}",
        c.p(format!("{}/mo", total(a)), "1;38;2;74;222;128"),
        c.p(format!("active · {}", e.size.name), DIM),
        c.p(format!("{}/mo", total(w)), AMBER),
        c.p("if VMs never stop (wall clock)", DIM),
    );
    println!(
        "  {}\n",
        c.p(
            format!(
                "{} VM-hours · {} starts (peak {}/min · {}/hour · {}/day) · peak {} at once",
                hours(a.vm_hours),
                thousands(a.starts),
                a.peak_starts[0],
                a.peak_starts[1],
                a.peak_starts[2],
                a.peak_at_once
            ),
            DIM
        )
    );
}

fn print_size_table(c: &Paint, e: &Estimate) {
    print!("{:<12}{:>10}", c.p("VM time", BOLD), c.p("hours", BOLD));
    SIZES.iter().for_each(|s| print!("{:>11}", s.name));
    println!();
    for (label, s) in [("active", &e.active), ("wall clock", &e.wall)] {
        print!("{label:<12}{:>10}", hours(s.vm_hours));
        for sc in &s.cost_by_size {
            let cell = format!("{:>11}", usd(sc.usd));
            print!("{}", if sc.size == e.size.name { c.p(cell, TEAL) } else { cell });
        }
        println!();
    }
    println!();
}

fn print_plan(c: &Paint, label: &str, s: &Summary) {
    let Some(best) = s.cheapest.map(|i| &s.quotes[i]) else {
        let why = s.quotes.last().and_then(|q| q.blocker.as_deref()).unwrap_or("");
        println!("  {label:<11} {}", c.p(format!("beyond the $2000 plan ({why}): needs a custom plan"), RED));
        return;
    };
    let plan = best.plan.usd;
    let mut line = format!("{} → {}/mo", c.p(format!("${plan} plan"), TEAL), c.p(usd(best.total_usd), BOLD));
    if best.vm_usd > plan {
        line += &format!(
            "  VM {} = plan + {}",
            usd(best.vm_usd),
            c.p(format!("{} wallet", usd(best.vm_usd - plan)), AMBER)
        );
    } else {
        line += &format!("  VM {} inside plan", usd(best.vm_usd));
    }
    if best.starts.extra > 0 {
        line += &format!(" · {} extra starts {}", thousands(best.starts.extra), usd(best.starts.fees_usd));
    }
    if let Some(o) = s.quotes.iter().find(|o| o.plan.usd < plan) {
        let why = o
            .blocker
            .clone()
            .unwrap_or_else(|| format!("{} with {} extra starts", usd(o.total_usd), thousands(o.starts.extra)));
        line += &c.p(format!("   (${} plan: {why})", o.plan.usd), DIM);
    }
    println!("  {label:<11} {line}");
}

fn print_projects(c: &Paint, e: &Estimate) {
    println!(
        "\n{}",
        c.p(
            format!(
                "{:<34}{:>9}{:>10}{:>10}{:>10}{:>11}",
                "project", "sessions", "subagents", "active h", "wall h", e.size.name
            ),
            BOLD
        )
    );
    for r in &e.project_rows {
        println!(
            "{:<34}{:>9}{:>10}{:>10}{:>10}{}",
            truncate(&r.name, 33),
            r.sessions,
            r.subagents,
            hours(r.active_hours),
            hours(r.wall_hours),
            c.p(format!("{:>11}", usd(r.active_usd)), TEAL)
        );
    }
}
