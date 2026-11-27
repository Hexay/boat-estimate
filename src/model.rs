use crate::scan::Timeline;

pub const HOUR_MS: i64 = 3_600_000;

/// VM runtime implied by a set of timelines under one model.
pub struct Usage {
    pub vm_hours: f64,
    /// Running intervals `[start, end)` in epoch ms, one VM each.
    pub intervals: Vec<(i64, i64)>,
    /// Sorted epoch-ms times of every create/fork/resume.
    pub starts: Vec<i64>,
}

impl Usage {
    fn from_intervals(intervals: Vec<(i64, i64)>) -> Self {
        let ms: i64 = intervals.iter().map(|(s, e)| e - s).sum();
        let mut starts: Vec<i64> = intervals.iter().map(|i| i.0).collect();
        starts.sort_unstable();
        Usage { vm_hours: ms as f64 / HOUR_MS as f64, intervals, starts }
    }

    pub fn peak_concurrency(&self) -> usize {
        let mut edges: Vec<(i64, i32)> = self.intervals.iter().flat_map(|&(s, e)| [(s, 1), (e, -1)]).collect();
        // (t, -1) sorts before (t, 1): a VM stopping at t frees its slot for one starting at t.
        edges.sort_unstable();
        let (mut now, mut peak) = (0i32, 0i32);
        for (_, d) in edges {
            now += d;
            peak = peak.max(now);
        }
        peak as usize
    }

    /// Most starts in any trailing window of `window_ms`, the way boat counts start limits.
    pub fn peak_starts(&self, window_ms: i64) -> usize {
        let mut lo = 0;
        let mut peak = 0;
        for (hi, &t) in self.starts.iter().enumerate() {
            while self.starts[lo] <= t - window_ms {
                lo += 1;
            }
            peak = peak.max(hi - lo + 1);
        }
        peak
    }
}

/// The VM runs while events arrive and stops `idle_ms` after the last one; the next event resumes it.
pub fn active<'a>(timelines: impl IntoIterator<Item = &'a Timeline>, idle_ms: i64) -> Usage {
    let mut intervals = Vec::new();
    for tl in timelines {
        let mut seg_start = tl.ts[0];
        let mut last = seg_start;
        for &t in &tl.ts[1..] {
            if t - last > idle_ms {
                intervals.push((seg_start, last + idle_ms));
                seg_start = t;
            }
            last = t;
        }
        intervals.push((seg_start, last + idle_ms));
    }
    Usage::from_intervals(intervals)
}

/// The VM runs from a timeline's first event to its last, idle or not.
pub fn wall<'a>(timelines: impl IntoIterator<Item = &'a Timeline>) -> Usage {
    Usage::from_intervals(timelines.into_iter().map(|tl| (tl.ts[0], *tl.ts.last().unwrap())).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::Kind;

    const MIN: i64 = 60_000;

    fn tl(mins: &[i64]) -> Timeline {
        Timeline { project: "p".into(), kind: Kind::Session, ts: mins.iter().map(|m| m * MIN).collect() }
    }

    #[test]
    fn active_splits_on_idle_and_counts_resumes() {
        let u = active([&tl(&[0, 1, 3, 240, 242])], 5 * MIN);
        assert_eq!(u.starts, vec![0, 240 * MIN]);
        assert!((u.vm_hours - (8.0 + 7.0) / 60.0).abs() < 1e-9);
    }

    #[test]
    fn wall_is_first_to_last() {
        let u = wall([&tl(&[0, 1, 3, 240, 242])]);
        assert_eq!(u.starts.len(), 1);
        assert!((u.vm_hours - 242.0 / 60.0).abs() < 1e-9);
    }

    #[test]
    fn concurrency_and_start_windows() {
        let (a, b, c) = (tl(&[0, 10]), tl(&[5, 20]), tl(&[10, 30]));
        let u = wall([&a, &b, &c]);
        assert_eq!(u.peak_concurrency(), 2);
        assert_eq!(u.peak_starts(6 * MIN), 2);
        assert_eq!(u.peak_starts(HOUR_MS), 3);
    }
}
