"""Q5 detail from binary JSON: plan blockers per window and daily VM-h / starts spread (d30_i5.json).
Usage: python3 -I daily.py BIN_JSON_DIR"""
import json, os, statistics, sys

d = sys.argv[1]
for name in ("d1_i5", "d3_i5", "d7_i5", "d14_i5", "d30_i5"):
    e = json.load(open(os.path.join(d, name + ".json")))
    a = e["active"]
    blockers = [(q["plan"]["usd"], q["blocker"]) for q in a["quotes"] if q["blocker"]]
    print(f"{name}: covered {e['days_covered']:.2f}d peak_at_once {a['peak_at_once']} peak_starts min/h/day {a['peak_starts']} blockers {blockers}")

e = json.load(open(os.path.join(d, "d30_i5.json")))
h, s = e["active"]["daily_hours"], e["active"]["daily_starts"]
print("daily active VM-h:", " ".join(f"{x:.0f}" for x in h))
print("daily starts:", " ".join(map(str, s)))
act = [x for x in h if x > 0]
print(f"days with activity {len(act)}/{len(h)}; mean {statistics.mean(h):.1f} h/day, stdev {statistics.pstdev(h):.1f}")
for w in (1, 3, 7, 14):
    tails = [sum(h[len(h) - k - w: len(h) - k]) / w * 30 for k in range(0, len(h) - w + 1)]
    print(f"trailing {w}d windows -> monthly VM-h range {min(tails):.0f}..{max(tails):.0f} (30d avg {sum(h):.0f})")
