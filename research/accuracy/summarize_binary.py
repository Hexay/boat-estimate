"""Tabulate boat-estimate --json runs (d<days>_i<idle>.json) from run_binary.sh."""
import json, os, re, sys


def row(e, mode):
    s = e[mode]
    q = s["quotes"][s["cheapest"]] if s["cheapest"] is not None else None
    plan = f"${q['plan']['usd']:.0f}" if q else "none"
    total = q["total_usd"] if q else float("nan")
    fees = q["starts"]["fees_usd"] if q else float("nan")
    return f"{s['vm_hours']:9.1f} {s['starts']:7d} {plan:>6} {fees:8.2f} {total:9.2f}"


d = sys.argv[1]
runs = []
for f in os.listdir(d):
    m = re.fullmatch(r"d(\d+)_i(\d+)\.json", f)
    if m:
        runs.append((int(m[1]), int(m[2]), json.load(open(os.path.join(d, f)))))
print(f"{'days':>4} {'idle':>4} {'cov':>5} {'sess':>5} {'subs':>5} | active: {'vm_h':>7} {'starts':>7} {'plan':>6} {'fees/mo':>8} {'$/mo':>9} | wall: {'vm_h':>7} {'starts':>7} {'plan':>6} {'fees/mo':>8} {'$/mo':>9}")
for days, idle, e in sorted(runs):
    print(f"{days:4d} {idle:4d} {e['days_covered']:5.2f} {e['sessions']:5d} {e['subagents']:5d} | {row(e, 'active')} | {row(e, 'wall')}")
