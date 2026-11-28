//! `<root>/tmp/<slug>/chats/session-*.jsonl` is a session and `chats/<parentSessionId>/*.jsonl` a
//! subagent; `<root>/tmp/<slug>/.project_root` holds the project path. Legacy whole-file `.json`
//! chats are skipped.
use super::{Agent, Found, Kind, Source, encode_project, first_line, has_ext};
use serde::Deserialize;
use std::fs;
use std::io;
use std::path::Path;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Meta {
    session_id: String,
}

pub fn discover(root: &Path, found: &mut Found) -> io::Result<()> {
    for slug in fs::read_dir(root.join("tmp"))?.flatten() {
        let dir = slug.path();
        let project = fs::read_to_string(dir.join(".project_root"))
            .map(|p| encode_project(p.trim()))
            .unwrap_or_else(|_| slug.file_name().to_string_lossy().into_owned());
        let Ok(chats) = fs::read_dir(dir.join("chats")) else { continue };
        for entry in chats.flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(ft) if ft.is_file() && has_ext(&path, "jsonl") && found.recent(&path) => {
                    // Subagent dirs are named by the full session id; session file names hold only 8 chars.
                    let session = first_line(&path)
                        .ok()
                        .and_then(|l| serde_json::from_slice::<Meta>(&l).ok())
                        .map_or_else(|| path.to_string_lossy().into_owned(), |m| m.session_id);
                    found.add(Source {
                        path,
                        project: project.clone(),
                        session,
                        kind: Kind::Session,
                        agent: Agent::Gemini,
                    });
                }
                Ok(ft) if ft.is_dir() => {
                    let session = entry.file_name().to_string_lossy().into_owned();
                    for child in fs::read_dir(&path).into_iter().flatten().flatten() {
                        let p = child.path();
                        if has_ext(&p, "jsonl") && found.recent(&p) {
                            let source = Source {
                                path: p,
                                project: project.clone(),
                                session: session.clone(),
                                kind: Kind::Subagent,
                                agent: Agent::Gemini,
                            };
                            found.add(source);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}
