use crate::timestamps::line_timestamp;
use rayon::prelude::*;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Session,
    Subagent,
}

/// One VM's worth of activity: a top-level session or a single subagent.
pub struct Timeline {
    pub project: String,
    pub kind: Kind,
    /// Sorted epoch-ms event times inside the window.
    pub ts: Vec<i64>,
}

struct Source {
    path: PathBuf,
    project: String,
    kind: Kind,
}

/// Reads every transcript under `root` with events in `[since_ms, until_ms]`.
///
/// Layout: `<root>/<project>/<session>.jsonl` is a session; any `*.jsonl` under
/// `<root>/<project>/<session>/subagents/` (workflow agents included) is a subagent.
pub fn load(root: &Path, since_ms: i64, until_ms: i64, project: Option<&str>) -> io::Result<Vec<Timeline>> {
    let sources = discover(root, since_ms, project)?;
    Ok(sources
        .into_par_iter()
        .filter_map(|s| {
            let ts = read_timestamps(&s.path, since_ms, until_ms).ok()?;
            (!ts.is_empty()).then_some(Timeline { project: s.project, kind: s.kind, ts })
        })
        .collect())
}

fn discover(root: &Path, since_ms: i64, project: Option<&str>) -> io::Result<Vec<Source>> {
    let since = UNIX_EPOCH + Duration::from_millis(since_ms.max(0) as u64);
    let mut out = Vec::new();
    for proj in fs::read_dir(root)? {
        let proj = proj?;
        let name = proj.file_name().to_string_lossy().into_owned();
        if !proj.file_type()?.is_dir() || project.is_some_and(|p| !name.contains(p)) {
            continue;
        }
        for entry in fs::read_dir(proj.path())? {
            let entry = entry?;
            let path = entry.path();
            let ft = entry.file_type()?;
            if ft.is_file() && is_jsonl(&path) {
                push_if_recent(&mut out, path, &name, Kind::Session, since);
            } else if ft.is_dir() {
                walk_jsonl(&path.join("subagents"), &mut |p| {
                    push_if_recent(&mut out, p, &name, Kind::Subagent, since)
                });
            }
        }
    }
    Ok(out)
}

fn walk_jsonl(dir: &Path, f: &mut impl FnMut(PathBuf)) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(ft) if ft.is_dir() => walk_jsonl(&path, f),
            Ok(ft) if ft.is_file() && is_jsonl(&path) => f(path),
            _ => {}
        }
    }
}

/// Transcripts are append-only, so a file last modified before the window has no events in it.
fn push_if_recent(out: &mut Vec<Source>, path: PathBuf, project: &str, kind: Kind, since: SystemTime) {
    let recent = fs::metadata(&path).and_then(|m| m.modified()).is_ok_and(|t| t >= since);
    if recent {
        out.push(Source { path, project: project.to_owned(), kind });
    }
}

fn is_jsonl(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "jsonl")
}

fn read_timestamps(path: &Path, since_ms: i64, until_ms: i64) -> io::Result<Vec<i64>> {
    let mut reader = BufReader::with_capacity(1 << 20, File::open(path)?);
    let mut line = Vec::new();
    let mut ts = Vec::new();
    while reader.read_until(b'\n', &mut line)? > 0 {
        if let Some(t) = line_timestamp(&line).filter(|t| (since_ms..=until_ms).contains(t)) {
            ts.push(t);
        }
        line.clear();
    }
    ts.sort_unstable();
    Ok(ts)
}
