mod estimate;
mod fmt;
mod model;
mod pricing;
mod report;
mod scan;
mod timestamps;
mod tui;

use clap::Parser;
use std::io::{self, IsTerminal};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

/// Estimate what your Claude Code sessions and subagents would cost on boat.dev VMs.
///
/// Opens an interactive dashboard in a terminal; prints a report when piped or with --plain.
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
    /// Print the report instead of opening the dashboard
    #[arg(long)]
    plain: bool,
    /// Print the full estimate as JSON
    #[arg(long, conflicts_with = "plain")]
    json: bool,
    /// Break VM time down per project (report only)
    #[arg(long)]
    by_project: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let Some(root) = args.dir.clone().or_else(default_projects_dir) else {
        eprintln!("boat-estimate: can't find your home directory; pass --dir");
        return ExitCode::FAILURE;
    };
    let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);

    if !args.plain && !args.json && interactive_terminal() {
        let app = tui::App::new(tui::Options {
            root,
            project: args.project,
            days: args.days,
            idle_min: args.idle,
            size: pricing::size(&args.size).name,
            now_ms,
        });
        return match tui::run(app) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("boat-estimate: {e}");
                ExitCode::FAILURE
            }
        };
    }

    let since_ms = now_ms - i64::from(args.days) * model::DAY_MS;
    let timelines = match scan::load(&root, since_ms, now_ms, args.project.as_deref()) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("boat-estimate: can't read {}: {e}", root.display());
            return ExitCode::FAILURE;
        }
    };
    let settings = estimate::Settings { since_ms, now_ms, idle_min: args.idle, size: pricing::size(&args.size) };
    let est = estimate::compute(&timelines, &settings);
    if args.json {
        return match serde_json::to_writer_pretty(io::stdout().lock(), &est) {
            Ok(()) => {
                println!();
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("boat-estimate: {e}");
                ExitCode::FAILURE
            }
        };
    }
    if timelines.is_empty() {
        println!("No Claude Code activity in the last {} days under {}.", args.days, root.display());
        return ExitCode::SUCCESS;
    }
    report::print(&est, &root, ansi_color(), args.by_project);
    ExitCode::SUCCESS
}

/// Keys come from the controlling terminal, not stdin, so `curl … | sh` still works.
#[cfg(unix)]
fn interactive_terminal() -> bool {
    io::stdout().is_terminal() && std::fs::File::open("/dev/tty").is_ok()
}

#[cfg(windows)]
fn interactive_terminal() -> bool {
    io::stdout().is_terminal()
}

fn ansi_color() -> bool {
    let tty = io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    // Also switches legacy Windows consoles into VT mode.
    #[cfg(windows)]
    let tty = tty && ratatui::crossterm::ansi_support::supports_ansi();
    tty
}

fn default_projects_dir() -> Option<PathBuf> {
    let config = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|h| h.join(".claude")))?;
    Some(config.join("projects"))
}
