"""Q2 gap distribution, Q3 tool-busy vs human-wait gaps and cheap per-line detectors.
Usage: python3 -I gaps.py EXTRACT_DIR"""
import os, sys
from collections import Counter

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # -I drops the script dir
from common import HOUR, MIN, PRICE_HEADER, events, fmt_price, load, month_scale, pct, price, segments, window

HUMAN_TOOLS = {"AskUserQuestion", "ExitPlanMode"}
IDLE = 5 * MIN


def label(f, since, now):
    """Events in timestamp order, each with the state *after* it (computed in file order)."""
    pending, done, bg, out = {}, set(), 0, []  # pending: tool_use id -> tool name
    for r in f.rows:
        if r["ntu"]:
            # tool_use blocks get re-logged after their result; don't reopen those
            pending.update((i, n) for i, n in zip(r["tu_ids"].split(","), r["names"].split(",")) if i not in done)
        for i in r["tr_ids"].split(",") if r["ntr"] else ():
            pending.pop(i, None)
            done.add(i)
        bg = max(0, bg + r["bg"] - r["notif"])
        if r["mm"] is None or not since <= r["mm"] <= now:
            continue
        names = set(pending.values())
        if pending:
            st = "tool:human" if HUMAN_TOOLS & names else "tool"
        elif bg:
            st = "bg"
        else:
            st = "human"
        out.append((r["mm"], st, r, ",".join(sorted(names))))
    out.sort(key=lambda x: x[0])
    return out


def gap_class(prev, nxt):
    """Refines the pre-gap state with the line that ends the gap."""
    st = prev[1]
    if st == "tool" and nxt[2]["perm"].split(":")[-1].startswith("user"):
        return "tool:permission-prompt"
    if st == "tool":
        return "tool:run" if nxt[2]["ntr"] else "tool:unresolved"
    if st == "bg":
        return "bg:notified" if nxt[2]["notif"] else "bg:other"
    return st


def machine_end(r):
    """Scanner-cheap: the line ending the gap is a tool result or task notification, so no human resumed it."""
    return r["str"] > 0 or r["notif"] > 0


BUSY = {"tool:run", "tool:unresolved", "bg:notified", "bg:other"}


files = load(sys.argv[1])
since, now = window(files)
lab = {fid: label(f, since, now) for fid, f in files.items()}
lab = {k: v for k, v in lab.items() if v}
cls = {fid: [gap_class(ev[i], ev[i + 1]) for i in range(len(ev) - 1)] + ["end"] for fid, ev in lab.items()}

gaps, big, big_h = [], Counter(), Counter()
tool_names, prev_types = Counter(), Counter()
for fid, ev in lab.items():
    for i in range(1, len(ev)):
        g = ev[i][0] - ev[i - 1][0]
        gaps.append(g)
        if g > IDLE:
            st = cls[fid][i - 1]
            big[(files[fid].kind, st)] += 1
            big_h[(files[fid].kind, st)] += g / HOUR
            if st == "tool:run":
                tool_names[ev[i - 1][3]] += 1
                prev_types[(ev[i - 1][2]["type"], ev[i - 1][2]["stu"] > 0)] += 1

print("## Q2 inter-event gaps")
p = pct(gaps, [50, 75, 90, 95, 99, 99.9])
print(f"n={len(gaps)}; p50/75/90/95/99/99.9 = " + " / ".join(f"{x/1000:.1f}s" for x in p))
bins = [(0, MIN, "<1m"), (MIN, 5 * MIN, "1-5m"), (5 * MIN, 15 * MIN, "5-15m"), (15 * MIN, HOUR, "15-60m"), (HOUR, 1e18, ">1h")]
print("| bin | gaps | share | gap time (h) |\n|---|---|---|---|")
for lo, hi, name in bins:
    sel = [g for g in gaps if lo < g <= hi] if lo else [g for g in gaps if g <= hi]
    print(f"| {name} | {len(sel)} | {len(sel)/len(gaps):.2%} | {sum(sel)/HOUR:.0f} |")

print("\n## Q3 state before each >5min gap")
tot = sum(big.values())
print("| timeline | state | gaps | share | gap hours |\n|---|---|---|---|---|")
for k, n in sorted(big.items()):
    print(f"| {k[0]} | {k[1]} | {n} | {n/tot:.1%} | {big_h[k]:.0f} |")
print(f"tool:run gaps by pending tool: {tool_names.most_common(10)}")
print(f"tool:run gaps by preceding line (type, has \"type\":\"tool_use\"): {prev_types.most_common(6)}")


def model(name, keep, only=None):
    """keep(cls, prev_row, next_row) True = this >idle gap doesn't stop the VM."""
    iv, tls = [], []
    for fid, ev in lab.items():
        if only and files[fid].kind != only:
            continue
        ts = [e[0] for e in ev]
        tls.append(ts)
        nxt = ev[1:] + ev[-1:]
        iv += segments(ts, IDLE, [keep(c, e[2], n[2]) for c, e, n in zip(cls[fid], ev, nxt)])
    pr = price(iv, month_scale(tls, since, now))
    print(fmt_price(name, pr))
    return pr


print("\n## Q3 counterfactual: busy gaps count as active\n" + PRICE_HEADER)
model("baseline", lambda c, p, n: False)
model("tool:run open", lambda c, p, n: c == "tool:run")
model("tool:run + bg:notified open", lambda c, p, n: c in ("tool:run", "bg:notified"))
model("all busy open (tool + any bg)", lambda c, p, n: c in BUSY)
model("H prev: \"type\":\"tool_use\" on line before gap", lambda c, p, n: p["stu"] > 0)
model("H end: \"type\":\"tool_result\" or <task-notification> ends gap", lambda c, p, n: machine_end(n))
model("H prev or H end", lambda c, p, n: p["stu"] > 0 or machine_end(n))

print("\n## Detector agreement on >5min gaps (truth = tool:run or bg)")
for name, h in [("H prev", lambda p, n: p["stu"] > 0), ("H end", lambda p, n: machine_end(n)),
                ("H prev or H end", lambda p, n: p["stu"] > 0 or machine_end(n))]:
    c = Counter()
    for fid, ev in lab.items():
        for i in range(1, len(ev)):
            if ev[i][0] - ev[i - 1][0] > IDLE:
                c[(cls[fid][i - 1] in BUSY, bool(h(ev[i - 1][2], ev[i][2])))] += 1
    tp, fp, fn = c[(True, True)], c[(False, True)], c[(True, False)]
    if name == "H end":
        why = Counter()
        for fid, ev in lab.items():
            for i in range(1, len(ev)):
                if ev[i][0] - ev[i - 1][0] > IDLE and cls[fid][i - 1] not in BUSY and machine_end(ev[i][2]):
                    why[(files[fid].kind, cls[fid][i - 1], "notif" if ev[i][2]["notif"] else "tool_result", ev[i][2]["type"])] += 1
        print(f"H end vs counter disagreements: {why.most_common(6)}")
    print(f"| {name} | TP {tp} | FP {fp} | FN {fn} | precision {tp/max(tp+fp,1):.1%} | recall {tp/max(tp+fn,1):.1%} |")
