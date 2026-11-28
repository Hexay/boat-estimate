"""Loader for extract.py output plus Python ports of src/model.rs active/wall and src/pricing.rs."""
import gzip, os
from collections import deque

MIN = 60_000
HOUR = 60 * MIN
DAY = 24 * HOUR
USD_PER_HOUR = 0.036  # default size
PLANS = [(20.0, 100, (12, 60, 200)), (100.0, 300, (30, 210, 840)), (500.0, 1000, (65, 420, 1680)), (2000.0, 2000, (90, 600, 2400))]
WINDOWS = (MIN, HOUR, DAY)
CEIL = (3.0, 6.0, 6.0)
BRACKETS = ((1.5, 0.03), (2.0, 0.05), (6.0, 0.07))

COLS = ("fid", "ln", "mm", "top", "type", "sub", "side", "ntu", "ntr", "stu", "str", "stop", "bg", "notif", "text", "size", "names", "uuid", "perm", "tu_ids", "tr_ids")
INT = {"fid", "ln", "mm", "top", "side", "ntu", "ntr", "stu", "str", "stop", "bg", "notif", "text", "size"}


class File:
    __slots__ = ("fid", "path", "project", "kind", "parent", "rows")

    def __init__(self, fid, path, project, kind, parent):
        self.fid, self.path, self.project, self.kind, self.parent, self.rows = fid, path, project, kind, parent, []


def load(d):
    files = {}
    with open(os.path.join(d, "files.tsv")) as fh:
        next(fh)
        for line in fh:
            fid, path, proj, kind, parent, _ = line.rstrip("\n").split("\t")
            files[int(fid)] = File(int(fid), path, proj, kind, parent)
    with gzip.open(os.path.join(d, "lines.tsv.gz"), "rt") as g:
        for line in g:
            v = line.rstrip("\n").split("\t")
            r = {c: (int(x) if x else None) if c in INT else x for c, x in zip(COLS, v)}
            files[r["fid"]].rows.append(r)
    for f in files.values():
        f.rows.sort(key=lambda r: r["ln"])
    return files


def window(files):
    """(since, now): now = latest memmem timestamp seen, since = now - 14 days."""
    now = max(r["mm"] for f in files.values() for r in f.rows if r["mm"] is not None and r["mm"] < 2e12)
    return now - 14 * DAY, now


def events(f, since, now):
    """Rows the binary would keep, in file order: memmem timestamp inside the window."""
    return [r for r in f.rows if r["mm"] is not None and since <= r["mm"] <= now]


def segments(ts, idle, keep_open=None):
    """Active-model intervals for a sorted timeline. keep_open[i] True = gap after ts[i] never splits."""
    out, start, last = [], ts[0], ts[0]
    for i in range(1, len(ts)):
        t = ts[i]
        if t - last > idle and not (keep_open and keep_open[i - 1]):
            out.append((start, last + idle))
            start = t
        last = t
    out.append((start, last + idle))
    return out


def union(intervals):
    out = []
    for s, e in sorted(intervals):
        if out and s <= out[-1][1]:
            out[-1][1] = max(out[-1][1], e)
        else:
            out.append([s, e])
    return [tuple(x) for x in out]


def bill_starts(starts, inc):
    w = [deque(), deque(), deque()]
    extra = fees = rejected = 0
    for t in starts:
        ratio = []
        for k in range(3):
            while w[k] and w[k][0] <= t - WINDOWS[k]:
                w[k].popleft()
            ratio.append((len(w[k]) + 1) / inc[k])
        if any(ratio[k] > CEIL[k] for k in range(3)):
            rejected += 1
            continue
        for q in w:
            q.append(t)
        worst = max(ratio)
        if worst > 1:
            extra += 1
            fees += next((p for cap, p in BRACKETS if worst <= cap), 0.0)
    return extra, fees, rejected


def peak(intervals):
    edges = sorted([(s, 1) for s, _ in intervals] + [(e, -1) for _, e in intervals])
    now = best = 0
    for _, d in edges:
        now += d
        best = max(best, now)
    return best


def price(intervals, month_scale):
    """dict(vm_h, starts, plan, fees, total) for the cheapest unblocked plan, monthly, default size."""
    vm_h = sum(e - s for s, e in intervals) / HOUR
    starts = sorted(s for s, _ in intervals)
    vm_usd = vm_h * USD_PER_HOUR * month_scale
    pk = peak(intervals)
    best = None
    for usd, at_once, inc in PLANS:
        _, fees, rej = bill_starts(starts, inc)
        if pk > at_once or rej:
            continue
        total = usd + max(vm_usd - usd, 0) + fees * month_scale
        if best is None or total < best["total"]:
            best = dict(plan=usd, fees=fees * month_scale, total=total)
    return dict(vm_h=vm_h, starts=len(starts), **(best or dict(plan=None, fees=float("nan"), total=float("nan"))))


def month_scale(timelines, since, now):
    earliest = max(min(t[0] for t in timelines), since)
    return 30.0 / max((now - earliest) / DAY, 1.0)


def pct(xs, ps):
    xs = sorted(xs)
    return [xs[min(len(xs) - 1, int(p / 100 * len(xs)))] for p in ps]


def fmt_price(name, p):
    plan = f"${p['plan']:.0f}" if p["plan"] else "none"
    return f"| {name} | {p['vm_h']:.1f} | {p['starts']} | {plan} | {p['fees']:.2f} | {p['total']:.2f} |"


PRICE_HEADER = "| scenario | VM-h (14d) | starts | plan | start fees/mo | $/mo |\n|---|---|---|---|---|---|"
