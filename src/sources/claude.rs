//! `<root>/<project>/<session>.jsonl` is a session; any `*.jsonl` under
//! `<root>/<project>/<session>/subagents/` (workflow agents included) is a subagent.
use super::{Agent, Found, Kind, Source, has_ext, walk};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub fn discover(root: &Path, found: &mut Found) -> io::Result<()> {
    for proj in fs::read_dir(root)? {
        let proj = proj?;
        if !proj.file_type()?.is_dir() {
            continue;
        }
        let project = proj.file_name().to_string_lossy().into_owned();
        let mut add = |path: PathBuf, kind: Kind, session: &str| {
            if found.recent(&path) {
                found.add(Source {
                    path,
                    project: project.clone(),
                    session: session.to_owned(),
                    kind,
                    agent: Agent::Claude,
                });
            }
        };
        for entry in fs::read_dir(proj.path())? {
            let entry = entry?;
            let path = entry.path();
            let ft = entry.file_type()?;
            let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            if ft.is_file() && has_ext(&path, "jsonl") {
                add(path, Kind::Session, &stem);
            } else if ft.is_dir() {
                let _ = walk(&path.join("subagents"), &mut |p| {
                    if has_ext(&p, "jsonl") {
                        add(p, Kind::Subagent, &stem);
                    }
                });
            }
        }
    }
    Ok(())
}
