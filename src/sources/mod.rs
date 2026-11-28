//! Finds transcript files for each supported coding agent. Every file becomes one VM timeline.
mod claude;
mod codex;
mod gemini;

use crate::timestamps::{LAST_UPDATED, TIMESTAMP};
use serde::Serialize;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Claude,
    Codex,
    Gemini,
}

impl Agent {
    pub const ALL: [Agent; 3] = [Agent::Claude, Agent::Codex, Agent::Gemini];

    pub fn label(self) -> &'static str {
        match self {
            Agent::Claude => "Claude Code",
            Agent::Codex => "Codex",
            Agent::Gemini => "Gemini CLI",
        }
    }

    /// JSON keys whose first match on a line is an event time.
    pub fn keys(self) -> &'static [&'static [u8]] {
        match self {
            Agent::Claude | Agent::Codex => &[TIMESTAMP],
            Agent::Gemini => &[TIMESTAMP, LAST_UPDATED],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Session,
    Subagent,
}

pub struct Source {
    pub path: PathBuf,
    /// Working directory encoded the way Claude Code names project dirs, so one repo used from
    /// several agents is one project.
    pub project: String,
    /// Top-level session id; a subagent carries its parent's.
    pub session: String,
    pub kind: Kind,
    pub agent: Agent,
}

/// Where each agent keeps its transcripts; `None` skips that agent.
#[derive(Clone, Default)]
pub struct Roots {
    pub claude: Option<PathBuf>,
    pub codex: Option<PathBuf>,
    pub gemini: Option<PathBuf>,
}

impl Roots {
    /// Default locations for `agents`, with `claude_dir` overriding Claude's.
    pub fn new(agents: &[Agent], claude_dir: Option<PathBuf>) -> Self {
        let home = std::env::home_dir();
        let env_or_home = |var: &str, dir: &str| {
            std::env::var_os(var)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .or_else(|| home.as_ref().map(|h| h.join(dir)))
        };
        let want = |a| agents.contains(&a);
        Self {
            claude: want(Agent::Claude)
                .then(|| claude_dir.or_else(|| env_or_home("CLAUDE_CONFIG_DIR", ".claude").map(|c| c.join("projects"))))
                .flatten(),
            codex: want(Agent::Codex).then(|| env_or_home("CODEX_HOME", ".codex")).flatten(),
            // GEMINI_CLI_HOME replaces $HOME, not the .gemini dir.
            gemini: want(Agent::Gemini)
                .then(|| {
                    std::env::var_os("GEMINI_CLI_HOME").map(PathBuf::from).or(home.clone()).map(|h| h.join(".gemini"))
                })
                .flatten(),
        }
    }

    pub fn describe(&self) -> String {
        let dirs = [&self.claude, &self.codex, &self.gemini];
        dirs.iter().filter_map(|d| d.as_ref()).map(|d| d.display().to_string()).collect::<Vec<_>>().join(", ")
    }
}

pub struct Discovery {
    pub sources: Vec<Source>,
    /// Newest mtime among transcripts (any project) skipped as older than the window: proof that
    /// history reaches back past it.
    pub older_ms: Option<i64>,
}

/// All transcripts modified since `since_ms` whose project contains `project`. A missing agent
/// directory just means that agent isn't installed.
pub fn discover(roots: &Roots, since_ms: i64, project: Option<&str>) -> io::Result<Discovery> {
    let mut found = Found {
        since: UNIX_EPOCH + Duration::from_millis(since_ms.max(0) as u64),
        project,
        out: Discovery { sources: Vec::new(), older_ms: None },
    };
    let results = [
        roots.claude.as_deref().map(|r| claude::discover(r, &mut found)),
        roots.codex.as_deref().map(|r| codex::discover(r, &mut found)),
        roots.gemini.as_deref().map(|r| gemini::discover(r, &mut found)),
    ];
    for result in results.into_iter().flatten() {
        match result {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(found.out)
}

struct Found<'a> {
    since: SystemTime,
    project: Option<&'a str>,
    out: Discovery,
}

impl Found<'_> {
    /// Whether `path` was modified inside the window. Transcripts are append-only, so an older file
    /// has no events in it; it's only noted as earlier history.
    fn recent(&mut self, path: &Path) -> bool {
        let Ok(mtime) = fs::metadata(path).and_then(|m| m.modified()) else { return false };
        if mtime >= self.since {
            return true;
        }
        let ms = mtime.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        self.out.older_ms = self.out.older_ms.max(Some(ms));
        false
    }

    fn add(&mut self, source: Source) {
        if self.project.is_none_or(|p| source.project.contains(p)) {
            self.out.sources.push(source);
        }
    }
}

/// Claude Code's project dir naming: every non-alphanumeric character becomes `-`.
pub fn encode_project(cwd: &str) -> String {
    cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

pub fn is_zstd(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "zst")
}

/// Reads `path`, decompressing `.zst` files.
pub fn open(path: &Path) -> io::Result<Box<dyn Read + Send>> {
    let file = File::open(path)?;
    if is_zstd(path) {
        let decoder = ruzstd::decoding::StreamingDecoder::new(file).map_err(io::Error::other)?;
        Ok(Box::new(decoder))
    } else {
        Ok(Box::new(file))
    }
}

/// The first line of `path`, up to 4 MiB.
fn first_line(path: &Path) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    BufReader::new(open(path)?.take(4 << 20)).read_until(b'\n', &mut line)?;
    Ok(line)
}

/// Calls `f` for every file under `dir`, recursively.
fn walk(dir: &Path, f: &mut impl FnMut(PathBuf)) -> io::Result<()> {
    for entry in fs::read_dir(dir)?.flatten() {
        match entry.file_type() {
            Ok(ft) if ft.is_dir() => {
                let _ = walk(&entry.path(), f);
            }
            Ok(ft) if ft.is_file() => f(entry.path()),
            _ => {}
        }
    }
    Ok(())
}

fn has_ext(path: &Path, ext: &str) -> bool {
    path.extension().is_some_and(|e| e == ext)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_like_claude_code() {
        assert_eq!(encode_project("/srv/agents/work/boat"), "-srv-agents-work-boat");
        assert_eq!(encode_project("C:\\Users\\me\\my.app"), "C--Users-me-my-app");
    }
}
