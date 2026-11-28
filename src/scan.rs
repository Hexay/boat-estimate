use crate::cache::{CHECK_LEN, Cache, Entry, fnv1a};
use crate::sources::{self, Source};
pub use crate::sources::{Agent, Kind, Roots};
use crate::timestamps;
use memchr::memmem::Finder;
use memchr::memrchr;
use rayon::prelude::*;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::time::UNIX_EPOCH;

/// One VM's worth of activity: a top-level session or a single subagent.
pub struct Timeline {
    pub project: String,
    /// Top-level session id; a subagent carries its parent's.
    pub session: String,
    pub kind: Kind,
    pub agent: Agent,
    /// Sorted epoch-ms event times inside the window.
    pub ts: Vec<i64>,
}

pub struct Loaded {
    pub timelines: Vec<Timeline>,
    /// Earliest event seen anywhere, inside the window or not; `None` with no history at all.
    pub history_start_ms: Option<i64>,
}

/// Reads every transcript under `roots` with events in `[since_ms, until_ms]`, through the scan
/// cache when `cached`.
pub fn load(roots: &Roots, since_ms: i64, until_ms: i64, project: Option<&str>, cached: bool) -> io::Result<Loaded> {
    let found = sources::discover(roots, since_ms, project)?;
    let mut cache = if cached { Cache::open_default() } else { Cache::disabled() };
    let read: Vec<_> = found
        .sources
        .into_par_iter()
        .filter_map(|s| {
            let (ts, first, entry) = read_cached(&s, &cache, since_ms, until_ms).ok()?;
            let timeline = Timeline { project: s.project, session: s.session, kind: s.kind, agent: s.agent, ts };
            Some((timeline, first, entry.map(|e| (s.path, e))))
        })
        .collect();
    let mut loaded = Loaded { timelines: Vec::with_capacity(read.len()), history_start_ms: found.older_ms };
    for (timeline, first, entry) in read {
        if let Some((path, e)) = entry {
            cache.insert(path, e);
        }
        loaded.history_start_ms = match (loaded.history_start_ms, first) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        if !timeline.ts.is_empty() {
            loaded.timelines.push(timeline);
        }
    }
    // A cache that can't be written only costs speed next run.
    let _ = cache.save();
    Ok(loaded)
}

/// Sorted event times of `src` inside `[since_ms, until_ms]`, its first event time overall, and an
/// updated cache entry when the file changed since it was cached.
fn read_cached(
    src: &Source,
    cache: &Cache,
    since_ms: i64,
    until_ms: i64,
) -> io::Result<(Vec<i64>, Option<i64>, Option<Entry>)> {
    let window = |ts: &[i64]| {
        let lo = ts.partition_point(|&t| t < since_ms);
        let hi = ts.partition_point(|&t| t <= until_ms);
        ts[lo..hi].to_vec()
    };
    let path = src.path.as_path();
    let meta = fs::metadata(path)?;
    let mtime_ns = meta.modified()?.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let len = meta.len();
    let cached = cache.get(path);
    if let Some(e) = cached.filter(|e| e.len == len && e.mtime_ns == mtime_ns) {
        return Ok((window(&e.ts), e.ts.first().copied(), None));
    }
    let resumed = match cached.filter(|e| e.offset <= len) {
        Some(e) => scan_from(src, e.offset, Some(e.check))?.map(|s| (e.ts.as_slice(), s)),
        None => None,
    };
    let (prefix, scanned) = match resumed {
        Some(r) => r,
        None => (&[][..], scan_from(src, 0, None)?.expect("unchecked scan always returns")),
    };
    let mut ts = [prefix, &scanned.ts].concat();
    ts.sort_unstable();
    let mut all = [&ts[..], &scanned.partial].concat();
    all.sort_unstable();
    let entry = Entry { len, mtime_ns, offset: scanned.end, check: scanned.check, ts };
    Ok((window(&all), all.first().copied(), Some(entry)))
}

struct Scanned {
    /// Times from complete lines in `offset..end`.
    ts: Vec<i64>,
    /// Times from a trailing line with no newline yet; not cached since it may still be written.
    partial: Vec<i64>,
    end: u64,
    check: u64,
}

/// Scans complete lines from `offset`; `None` if the bytes before `offset` no longer hash to `check`
/// (the file was rewritten, not appended to).
fn scan_from(src: &Source, offset: u64, check: Option<u64>) -> io::Result<Option<Scanned>> {
    if sources::is_zstd(&src.path) {
        // Compressed rollouts are final; `u64::MAX` keeps them from ever resuming mid-stream.
        let mut s = scan_lines(&mut sources::open(&src.path)?, src.agent)?;
        (s.end, s.check) = (u64::MAX, 0);
        return Ok(Some(s));
    }
    let mut file = File::open(&src.path)?;
    if check.is_some_and(|want| checksum(&mut file, offset).ok() != Some(want)) {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(offset))?;
    let mut s = scan_lines(&mut file, src.agent)?;
    s.end += offset;
    s.check = checksum(&mut file, s.end)?;
    Ok(Some(s))
}

/// Reads in large blocks and scans each block's complete lines in place, carrying a partial line
/// into the next block and doubling the buffer when one line outgrows it. `end` is relative.
fn scan_lines(r: &mut impl Read, agent: Agent) -> io::Result<Scanned> {
    let finders: Vec<_> = agent.keys().iter().map(Finder::new).collect();
    let markers = [Finder::new(timestamps::TOOL_RESULT), Finder::new(timestamps::TASK_NOTIFICATION)];
    let scan = |chunk: &[u8], out: &mut Vec<i64>| {
        for key in &finders {
            timestamps::for_each(chunk, key, &markers, |t, busy| out.push(crate::model::pack(t, busy)));
        }
    };
    let mut buf = vec![0u8; 1 << 20];
    let mut filled = 0;
    let mut s = Scanned { ts: Vec::new(), partial: Vec::new(), end: 0, check: 0 };
    loop {
        let n = r.read(&mut buf[filled..])?;
        filled += n;
        if n == 0 {
            scan(&buf[..filled], &mut s.partial);
            return Ok(s);
        }
        let complete = match memrchr(b'\n', &buf[..filled]) {
            Some(i) => i + 1,
            None if filled == buf.len() => {
                buf.resize(buf.len() * 2, 0);
                continue;
            }
            None => continue,
        };
        scan(&buf[..complete], &mut s.ts);
        buf.copy_within(complete..filled, 0);
        filled -= complete;
        s.end += complete as u64;
    }
}

fn checksum(file: &mut File, offset: u64) -> io::Result<u64> {
    let start = offset.saturating_sub(CHECK_LEN);
    let mut bytes = vec![0u8; (offset - start) as usize];
    file.seek(SeekFrom::Start(start))?;
    file.read_exact(&mut bytes)?;
    Ok(fnv1a(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;

    fn line(sec: u32) -> String {
        format!("{{\"type\":\"user\",\"timestamp\":\"2026-01-01T00:00:{sec:02}.000Z\"}}\n")
    }

    fn source(path: PathBuf, agent: Agent) -> Source {
        Source { path, project: "p".into(), session: "s".into(), kind: Kind::Session, agent }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("boat-estimate-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn resumes_appended_and_rescans_rewritten() {
        let dir = temp_dir("scan");
        let src = source(dir.join("s.jsonl"), Agent::Claude);
        let mut cache = Cache::disabled();
        let read = |cache: &Cache| read_cached(&src, cache, 0, i64::MAX).unwrap();

        fs::write(&src.path, line(1) + &line(2) + "{\"timestamp\":\"2026-01-01T00:00:03.000Z\"").unwrap();
        let (ts, _, e) = read(&cache);
        assert_eq!(ts.len(), 3, "partial trailing line still counts");
        let e = e.unwrap();
        assert_eq!(e.ts.len(), 2, "but isn't cached");
        cache.force_insert(src.path.clone(), e);

        let mut f = fs::OpenOptions::new().append(true).open(&src.path).unwrap();
        f.write_all(b"}\n").unwrap();
        f.write_all(line(4).as_bytes()).unwrap();
        drop(f);
        let (ts, _, e) = read(&cache);
        assert_eq!(ts.len(), 4);
        cache.force_insert(src.path.clone(), e.unwrap());

        fs::write(&src.path, line(9)).unwrap();
        let (ts, _, _) = read(&cache);
        assert_eq!(ts.len(), 1, "rewritten file is rescanned, not appended to the old times");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn gemini_counts_last_updated_lines() {
        let dir = temp_dir("gemini");
        let src = source(dir.join("session.jsonl"), Agent::Gemini);
        fs::write(&src.path, line(1) + "{\"$set\":{\"lastUpdated\":\"2026-01-01T00:09:00.000Z\"}}\n").unwrap();
        let (ts, _, _) = read_cached(&src, &Cache::disabled(), 0, i64::MAX).unwrap();
        assert_eq!(ts.len(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_zstd_rollouts() {
        // `printf '{"timestamp":"2026-01-01T00:00:01.000Z"}\n' | zstd`
        const FRAME: &[u8] = &[
            0x28, 0xb5, 0x2f, 0xfd, 0x04, 0x58, 0x49, 0x01, 0x00, 0x7b, 0x22, 0x74, 0x69, 0x6d, 0x65, 0x73, 0x74, 0x61,
            0x6d, 0x70, 0x22, 0x3a, 0x22, 0x32, 0x30, 0x32, 0x36, 0x2d, 0x30, 0x31, 0x2d, 0x30, 0x31, 0x54, 0x30, 0x30,
            0x3a, 0x30, 0x30, 0x3a, 0x30, 0x31, 0x2e, 0x30, 0x30, 0x30, 0x5a, 0x22, 0x7d, 0x0a, 0x9f, 0xc4, 0xcd, 0xb4,
        ];
        let dir = temp_dir("zstd");
        let src = source(dir.join("rollout-x.jsonl.zst"), Agent::Codex);
        fs::write(&src.path, FRAME).unwrap();
        let (ts, _, e) = read_cached(&src, &Cache::disabled(), 0, i64::MAX).unwrap();
        assert_eq!(ts, vec![1_767_225_601_000]);
        assert_eq!(e.unwrap().offset, u64::MAX);
        fs::remove_dir_all(&dir).unwrap();
    }
}
