//! Per-file scan cache so reruns only read transcript bytes appended since the last run.
//!
//! Each entry remembers how far a file was parsed (`offset`, always at a line boundary) and a hash
//! of the bytes just before it; if those bytes still match, the file was appended to and only the
//! tail is scanned. Anything else (shrunk, rewritten) falls back to a full scan.
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

// v2: timestamps now pack a busy bit in the low bit (see model::pack); v1's raw ms would misread.
const MAGIC: &[u8; 8] = b"boatest2";
/// Bytes before `offset` hashed to detect a rewritten file.
pub const CHECK_LEN: u64 = 64;

#[derive(Clone)]
pub struct Entry {
    pub len: u64,
    pub mtime_ns: u64,
    pub offset: u64,
    pub check: u64,
    /// Sorted event times from complete lines in `..offset`.
    pub ts: Vec<i64>,
}

#[derive(Default)]
pub struct Cache {
    path: Option<PathBuf>,
    entries: HashMap<PathBuf, Entry>,
    dirty: bool,
}

impl Cache {
    pub fn disabled() -> Self {
        Self::default()
    }

    /// Opens the cache at the platform cache dir; a missing or corrupt file is an empty cache.
    pub fn open_default() -> Self {
        let Some(path) = default_path() else {
            return Self::disabled();
        };
        let entries = File::open(&path).ok().and_then(|f| decode(BufReader::new(f)).ok()).unwrap_or_default();
        Self { path: Some(path), entries, dirty: false }
    }

    pub fn get(&self, path: &Path) -> Option<&Entry> {
        self.entries.get(path)
    }

    pub fn insert(&mut self, path: PathBuf, entry: Entry) {
        if self.path.is_some() {
            self.entries.insert(path, entry);
            self.dirty = true;
        }
    }

    #[cfg(test)]
    pub fn force_insert(&mut self, path: PathBuf, entry: Entry) {
        self.entries.insert(path, entry);
    }

    /// Writes the cache if anything changed, dropping entries for deleted files.
    pub fn save(&mut self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if !self.dirty {
            return Ok(());
        }
        self.entries.retain(|p, _| p.exists());
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        // Unique per writer: the dashboard can run two loads at once.
        static WRITES: AtomicU64 = AtomicU64::new(0);
        let tmp = path.with_extension(format!("{}-{}.tmp", std::process::id(), WRITES.fetch_add(1, Ordering::Relaxed)));
        let mut w = BufWriter::new(File::create(&tmp)?);
        encode(&mut w, &self.entries)?;
        w.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        fs::rename(&tmp, path)?;
        self.dirty = false;
        Ok(())
    }
}

pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn default_path() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::home_dir().map(|h| h.join("Library/Caches"))
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::home_dir().map(|h| h.join(".cache")))
    }?;
    Some(base.join("boat-estimate").join("scan.bin"))
}

fn encode(w: &mut impl Write, entries: &HashMap<PathBuf, Entry>) -> io::Result<()> {
    w.write_all(MAGIC)?;
    put(w, entries.len() as u64)?;
    for (path, e) in entries {
        let p = path.to_string_lossy();
        put(w, p.len() as u64)?;
        w.write_all(p.as_bytes())?;
        for v in [e.len, e.mtime_ns, e.offset, e.check, e.ts.len() as u64] {
            put(w, v)?;
        }
        // Sorted, so deltas are small and non-negative.
        let mut prev = 0;
        for &t in &e.ts {
            put(w, (t - prev) as u64)?;
            prev = t;
        }
    }
    Ok(())
}

fn decode(mut r: impl Read) -> io::Result<HashMap<PathBuf, Entry>> {
    let mut magic = [0; 8];
    r.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let n = get(&mut r)?;
    let mut out = HashMap::with_capacity(n.min(1 << 20) as usize);
    for _ in 0..n {
        let mut p = vec![0; get(&mut r)?.min(1 << 16) as usize];
        r.read_exact(&mut p)?;
        let path = PathBuf::from(String::from_utf8(p).map_err(|_| io::ErrorKind::InvalidData)?);
        let [len, mtime_ns, offset, check, count] = [(); 5].map(|_| get(&mut r));
        let count = count?;
        let mut ts = Vec::with_capacity(count.min(1 << 24) as usize);
        let mut prev = 0i64;
        for _ in 0..count {
            prev += get(&mut r)? as i64;
            ts.push(prev);
        }
        out.insert(path, Entry { len: len?, mtime_ns: mtime_ns?, offset: offset?, check: check?, ts });
    }
    Ok(out)
}

/// LEB128 varint.
fn put(w: &mut impl Write, mut v: u64) -> io::Result<()> {
    let mut buf = [0u8; 10];
    let mut i = 0;
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        buf[i] = byte | if v == 0 { 0 } else { 0x80 };
        i += 1;
        if v == 0 {
            return w.write_all(&buf[..i]);
        }
    }
}

fn get(r: &mut impl Read) -> io::Result<u64> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let mut b = [0u8];
        r.read_exact(&mut b)?;
        v |= u64::from(b[0] & 0x7f) << shift;
        if b[0] & 0x80 == 0 {
            return Ok(v);
        }
    }
    Err(io::ErrorKind::InvalidData.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let mut m = HashMap::new();
        let ts = vec![1_700_000_000_000, 1_700_000_000_500, 1_700_000_900_000];
        m.insert(PathBuf::from("/a/b.jsonl"), Entry { len: 9, mtime_ns: u64::MAX, offset: 7, check: 42, ts });
        let mut bytes = Vec::new();
        encode(&mut bytes, &m).unwrap();
        let back = decode(&bytes[..]).unwrap();
        let e = &back[Path::new("/a/b.jsonl")];
        assert_eq!((e.len, e.mtime_ns, e.offset, e.check), (9, u64::MAX, 7, 42));
        assert_eq!(e.ts, m[Path::new("/a/b.jsonl")].ts);
        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
    }
}
