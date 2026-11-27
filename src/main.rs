mod model;
mod pricing;
mod report;
mod scan;
mod timestamps;

use clap::Parser;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

/// Estimate what your Claude Code sessions and subagents would cost on boat.dev VMs.
#[derive(Parser)]
#[command(name = "boat-estimate", version)]
struct Args {
    /// Days of history to include
    #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(u32).range(1..))]
    days: u32,
    /// Only projects whose directory name contains this text
    #[arg(long)]
    project: Option<String>,
    /// VM size used for the plan recommendation
    #[arg(long, default_value = "default", value_parser = ["small", "default", "large", "xlarge"])]
    size: String,
    /// Minutes without events before a VM counts as stopped (active estimate)
    #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u32).range(1..))]
    idle: u32,
    /// Claude projects directory [default: $CLAUDE_CONFIG_DIR/projects or ~/.claude/projects]
    #[arg(long)]
    dir: Option<PathBuf>,
    /// Break VM time down per project
    #[arg(long)]
    by_project: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let Some(root) = args.dir.clone().or_else(default_projects_dir) else {
        eprintln!("boat-estimate: can't find your home directory; pass --dir");
        return ExitCode::FAILURE;
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let since = now - i64::from(args.days) * 24 * model::HOUR_MS;

    let timelines = match scan::load(&root, since, now, args.project.as_deref()) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("boat-estimate: can't read {}: {e}", root.display());
            return ExitCode::FAILURE;
        }
    };
    if timelines.is_empty() {
        println!("No Claude Code activity in the last {} days under {}.", args.days, root.display());
        return ExitCode::SUCCESS;
    }

    let active = model::active(&timelines, i64::from(args.idle) * 60_000);
    let wall = model::wall(&timelines);
    let report = report::Report {
        root: &root,
        days: args.days,
        idle_min: args.idle,
        size: pricing::size(&args.size),
        timelines: &timelines,
        active: &active,
        wall: &wall,
    };
    report::print(&report, args.by_project);
    ExitCode::SUCCESS
}

fn default_projects_dir() -> Option<PathBuf> {
    let config = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".claude")))?;
    Some(config.join("projects"))
}
