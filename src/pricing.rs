//! boat.dev list prices and plan limits, from docs.boat.dev/pricing and docs.boat.dev/limits
//! (checked 2026-11-27). Update `PRICES_CHECKED` with any change here.

use crate::model::Usage;
use serde::Serialize;
use std::collections::VecDeque;

pub const PRICES_CHECKED: &str = "2026-11-27";

#[derive(Serialize)]
pub struct Size {
    pub name: &'static str,
    pub spec: &'static str,
    pub usd_per_hour: f64,
    pub min_plan_usd: f64,
}

pub const SIZES: [Size; 4] = [
    Size { name: "small", spec: "2 vCPU · 4 GB", usd_per_hour: 0.018, min_plan_usd: 20.0 },
    Size { name: "default", spec: "4 vCPU · 8 GB", usd_per_hour: 0.036, min_plan_usd: 20.0 },
    Size { name: "large", spec: "8 vCPU · 16 GB", usd_per_hour: 0.072, min_plan_usd: 20.0 },
    Size { name: "xlarge", spec: "16 vCPU · 32 GB", usd_per_hour: 0.200, min_plan_usd: 100.0 },
];

pub fn size(name: &str) -> &'static Size {
    SIZES.iter().find(|s| s.name == name).expect("size validated by clap")
}

#[derive(Serialize)]
pub struct Plan {
    /// Monthly price; it all comes back as VM time at list rates.
    pub usd: f64,
    pub at_once: usize,
    /// Included starts per trailing minute / hour / day.
    pub included_starts: [f64; 3],
}

pub const PLANS: [Plan; 4] = [
    Plan { usd: 20.0, at_once: 100, included_starts: [12.0, 60.0, 200.0] },
    Plan { usd: 100.0, at_once: 300, included_starts: [30.0, 210.0, 840.0] },
    Plan { usd: 500.0, at_once: 1_000, included_starts: [65.0, 420.0, 1_680.0] },
    Plan { usd: 2_000.0, at_once: 2_000, included_starts: [90.0, 600.0, 2_400.0] },
];

const START_WINDOWS_MS: [i64; 3] = [60_000, 3_600_000, 86_400_000];
/// Max multiple of included starts allowed per window; past it a start fails.
const START_CEILING: [f64; 3] = [3.0, 6.0, 6.0];
/// (up to this multiple of included, price per start)
const START_BRACKETS: [(f64, f64); 3] = [(1.5, 0.03), (2.0, 0.05), (6.0, 0.07)];

#[derive(Default, Serialize)]
pub struct StartBill {
    pub extra: usize,
    pub fees_usd: f64,
    pub rejected: usize,
}

/// Prices each start by the worst of its trailing minute/hour/day counts. Rejected starts don't
/// count toward later windows (boat doesn't count a `rate_limited` start).
pub fn bill_starts(starts: &[i64], plan: &Plan) -> StartBill {
    let mut windows: [VecDeque<i64>; 3] = Default::default();
    let mut bill = StartBill::default();
    for &t in starts {
        let mut ratio = [0.0; 3];
        for (k, w) in windows.iter_mut().enumerate() {
            while w.front().is_some_and(|&f| f <= t - START_WINDOWS_MS[k]) {
                w.pop_front();
            }
            ratio[k] = (w.len() + 1) as f64 / plan.included_starts[k];
        }
        if (0..3).any(|k| ratio[k] > START_CEILING[k]) {
            bill.rejected += 1;
            continue;
        }
        windows.iter_mut().for_each(|w| w.push_back(t));
        let worst = ratio.into_iter().fold(0.0, f64::max);
        if worst > 1.0 {
            bill.extra += 1;
            bill.fees_usd += START_BRACKETS.iter().find(|(cap, _)| worst <= *cap).map_or(0.0, |b| b.1);
        }
    }
    bill
}

#[derive(Serialize)]
pub struct Quote {
    pub plan: &'static Plan,
    pub vm_usd: f64,
    pub starts: StartBill,
    pub total_usd: f64,
    /// Why this plan can't run the workload, if it can't.
    pub blocker: Option<String>,
}

/// Monthly cost of `usage` on every plan. `month_scale` turns the scanned window into 30 days.
pub fn quote_all(usage: &Usage, size: &Size, month_scale: f64) -> Vec<Quote> {
    let vm_usd = usage.vm_hours * size.usd_per_hour * month_scale;
    let peak = usage.peak_concurrency();
    PLANS
        .iter()
        .map(|plan| {
            let mut starts = bill_starts(&usage.starts, plan);
            starts.fees_usd *= month_scale;
            let blocker = if plan.usd < size.min_plan_usd {
                Some(format!("{} needs the ${} plan", size.name, size.min_plan_usd))
            } else if peak > plan.at_once {
                Some(format!("{peak} VMs at once, plan allows {}", plan.at_once))
            } else if starts.rejected > 0 {
                Some(format!("{} starts over the start limit", starts.rejected))
            } else {
                None
            };
            let total_usd = plan.usd + (vm_usd - plan.usd).max(0.0) + starts.fees_usd;
            Quote { plan, vm_usd, starts, total_usd, blocker }
        })
        .collect()
}

/// Index of the cheapest plan that can run the workload; ties go to the smaller plan.
pub fn cheapest(quotes: &[Quote]) -> Option<usize> {
    (0..quotes.len())
        .filter(|&i| quotes[i].blocker.is_none())
        .min_by(|&a, &b| quotes[a].total_usd.total_cmp(&quotes[b].total_usd))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_brackets_on_20_plan() {
        let day = 86_400_000 / 1_000;
        let starts: Vec<i64> = (0..450).map(|i| i * day).collect();
        let bill = bill_starts(&starts, &PLANS[0]);
        assert_eq!(bill.extra, 250);
        assert!((bill.fees_usd - (100.0 * 0.03 + 100.0 * 0.05 + 50.0 * 0.07)).abs() < 1e-9);
        assert_eq!(bill.rejected, 0);
    }

    #[test]
    fn minute_ceiling_is_3x() {
        let bill = bill_starts(&vec![0; 40], &PLANS[0]);
        assert_eq!(bill.rejected, 4);
    }
}
