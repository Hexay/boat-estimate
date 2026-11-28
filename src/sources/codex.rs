//! `$CODEX_HOME/{sessions,archived_sessions}/**/rollout-*.jsonl[.zst]`, one file per thread.
//! Spawned subagents get their own rollout, marked by `source.subagent` in the first line's
//! `session_meta` payload. Rollouts idle for a week are zstd-compressed in place.
use super::{Agent, Found, Kind, Source, encode_project, first_line, is_zstd, walk};
use serde::Deserialize;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
struct Meta {
    payload: Payload,
}

#[derive(Deserialize)]
struct Payload {
    /// The root thread's id, also on subagent rollouts.
    session_id: Option<String>,
    id: Option<String>,
    cwd: Option<String>,
    source: Option<serde_json::Value>,
}

pub fn discover(root: &Path, found: &mut Found) -> io::Result<()> {
    let mut files = Vec::new();
    let mut any_dir = false;
    for dir in ["sessions", "archived_sessions"] {
        any_dir |= walk(&root.join(dir), &mut |p| files.push(p)).is_ok();
    }
    if !any_dir {
        return Err(io::ErrorKind::NotFound.into());
    }
    for path in files {
        if !is_rollout(&path) || (is_zstd(&path) && plain_sibling(&path).exists()) || !found.recent(&path) {
            continue;
        }
        let Some(meta) = first_line(&path).ok().and_then(|l| serde_json::from_slice::<Meta>(&l).ok()) else {
            continue;
        };
        let p = meta.payload;
        let project = encode_project(p.cwd.as_deref().unwrap_or("codex"));
        let subagent = p.source.as_ref().is_some_and(|s| s.get("subagent").is_some());
        let session = p.session_id.or(p.id).unwrap_or_else(|| path.to_string_lossy().into_owned());
        let kind = if subagent { Kind::Subagent } else { Kind::Session };
        found.add(Source { path, project, session, kind, agent: Agent::Codex });
    }
    Ok(())
}

fn is_rollout(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    name.starts_with("rollout-") && (name.ends_with(".jsonl") || name.ends_with(".jsonl.zst"))
}

/// Codex prefers an uncompressed copy when both exist.
fn plain_sibling(zst: &Path) -> PathBuf {
    zst.with_extension("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_meta() {
        let line = br#"{"timestamp":"2026-11-20T14:03:11.482Z","type":"session_meta","payload":{"cwd":"/w/app","source":{"subagent":{"thread_spawn":{"depth":1}}}}}"#;
        let m: Meta = serde_json::from_slice(line).unwrap();
        assert_eq!(m.payload.cwd.as_deref(), Some("/w/app"));
        assert!(m.payload.source.unwrap().get("subagent").is_some());
        assert!(is_rollout(Path::new("/x/rollout-2026-11-20T14-03-11-abc.jsonl.zst")));
        assert_eq!(plain_sibling(Path::new("/x/r.jsonl.zst")), Path::new("/x/r.jsonl"));
    }
}
