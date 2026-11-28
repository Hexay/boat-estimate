pub const HOUR_MS: i64 = 3_600_000;
pub const DAY_MS: i64 = 24 * HOUR_MS;

/// Event times carry a "busy" flag ([`timestamps::is_busy`]) in their low bit: the line ending this
/// event's gap was a returning tool result or subagent, so the gap was work, not an idle stop. The
/// flag costs the event up to 1 ms of precision, which is noise against a monthly dollar estimate.
const BUSY_BIT: i64 = 1;
pub fn pack(t: i64, busy: bool) -> i64 {
    (t & !BUSY_BIT) | i64::from(busy)
}
fn time(packed: i64) -> i64 {
    packed & !BUSY_BIT
}
fn busy(packed: i64) -> bool {
    packed & BUSY_BIT != 0
}

/// VM runtime implied by a set of timelines under one model.
pub struct Usage {
    pub vm_hours: f64,
    /// Running intervals `[start, end)` in epoch ms, one VM each.
    pub intervals: Vec<(i64, i64)>,
    /// Sorted epoch-ms times of every create/fork/resume.
    pub starts: Vec<i64>,
}

/// A resume this soon after its stop usually takes back the kept machine, which boat doesn't count as
/// a start (docs.boat.dev/limits, /snapshots/stop#resume-within-10-minutes).
pub const KEPT_MACHINE_MS: i64 = 10 * 60_000;

impl Usage {
    fn new(intervals: Vec<(i64, i64)>, mut starts: Vec<i64>) -> Self {
        let ms: i64 = intervals.iter().map(|(s, e)| e - s).sum();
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

    /// VM-hours per UTC day for `days` days from `first_day` (days since epoch).
    pub fn daily_hours(&self, first_day: i64, days: usize) -> Vec<f64> {
        let mut out = vec![0.0; days];
        for &(s, e) in &self.intervals {
            let mut t = s.max(first_day * DAY_MS);
            while t < e {
                let day = t.div_euclid(DAY_MS);
                let Some(slot) = out.get_mut((day - first_day) as usize) else {
                    break;
                };
                let next = e.min((day + 1) * DAY_MS);
                *slot += (next - t) as f64 / HOUR_MS as f64;
                t = next;
            }
        }
        out
    }

    pub fn daily_starts(&self, first_day: i64, days: usize) -> Vec<u32> {
        let mut out = vec![0; days];
        for &t in &self.starts {
            if let Some(slot) = usize::try_from(t.div_euclid(DAY_MS) - first_day).ok().and_then(|i| out.get_mut(i)) {
                *slot += 1;
            }
        }
        out
    }
}

/// The VM runs while events arrive and stops `idle_ms` after the last one; the next event resumes it.
/// A gap past `idle_ms` does not stop the VM when the event ending it is busy (a tool or subagent was
/// running through the gap), so those events are packed with the busy bit set. See [`pack`].
/// A resume within [`KEPT_MACHINE_MS`] of the stop is not a start.
pub fn active<'a>(timelines: impl IntoIterator<Item = &'a [i64]>, idle_ms: i64) -> Usage {
    let mut intervals = Vec::new();
    let mut starts = Vec::new();
    for ts in timelines {
        let mut seg_start = time(ts[0]);
        let mut last = seg_start;
        starts.push(seg_start);
        for &packed in &ts[1..] {
            let t = time(packed);
            if t - last > idle_ms && !busy(packed) {
                let stop = last + idle_ms;
                intervals.push((seg_start, stop));
                if t - stop > KEPT_MACHINE_MS {
                    starts.push(t);
                }
                seg_start = t;
            }
            last = t;
        }
        intervals.push((seg_start, last + idle_ms));
    }
    Usage::new(intervals, starts)
}

/// The VM runs from a timeline's first event to its last, idle or not.
pub fn wall<'a>(timelines: impl IntoIterator<Item = &'a [i64]>) -> Usage {
    let intervals: Vec<_> = timelines.into_iter().map(|ts| (time(ts[0]), time(ts[ts.len() - 1]))).collect();
    let starts = intervals.iter().map(|i| i.0).collect();
    Usage::new(intervals, starts)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60_000;

    fn ts(mins: &[i64]) -> Vec<i64> {
        mins.iter().map(|m| m * MIN).collect()
    }

    #[test]
    fn active_splits_on_idle_and_counts_resumes() {
        let u = active([ts(&[0, 1, 3, 240, 242]).as_slice()], 5 * MIN);
        assert_eq!(u.starts, vec![0, 240 * MIN]);
        assert!((u.vm_hours - (8.0 + 7.0) / 60.0).abs() < 1e-9);
    }

    #[test]
    fn quick_resume_takes_back_the_kept_machine() {
        // Stops at 8 and 25; the resume at 17 (9 min later) is kept, the one at 36 (11 min) is a start.
        let u = active([ts(&[0, 3, 17, 20, 36]).as_slice()], 5 * MIN);
        assert_eq!(u.starts, vec![0, 36 * MIN]);
        assert_eq!(u.intervals.len(), 3, "the stopped gaps are still unbilled");
    }

    #[test]
    fn busy_event_does_not_split_the_gap() {
        // Same times, but the event ending the long gap is busy: one VM, no resume, no idle tail.
        let marked = vec![pack(0, false), pack(MIN, false), pack(240 * MIN, true), pack(242 * MIN, false)];
        let u = active([marked.as_slice()], 5 * MIN);
        assert_eq!(u.starts, vec![0], "a busy gap keeps one VM running");
        assert!((u.vm_hours - (242.0 + 5.0) / 60.0).abs() < 1e-9);
    }

    #[test]
    fn wall_is_first_to_last() {
        let u = wall([ts(&[0, 1, 3, 240, 242]).as_slice()]);
        assert_eq!(u.starts.len(), 1);
        assert!((u.vm_hours - 242.0 / 60.0).abs() < 1e-9);
    }

    #[test]
    fn concurrency_and_start_windows() {
        let (a, b, c) = (ts(&[0, 10]), ts(&[5, 20]), ts(&[10, 30]));
        let u = wall([a.as_slice(), &b, &c]);
        assert_eq!(u.peak_concurrency(), 2);
        assert_eq!(u.peak_starts(6 * MIN), 2);
        assert_eq!(u.peak_starts(HOUR_MS), 3);
    }

    #[test]
    fn daily_series_split_across_midnight() {
        let u = wall([[DAY_MS - HOUR_MS, DAY_MS + 2 * HOUR_MS].as_slice()]);
        assert_eq!(u.daily_hours(0, 2), vec![1.0, 2.0]);
        assert_eq!(u.daily_starts(0, 2), vec![1, 0]);
    }
}
