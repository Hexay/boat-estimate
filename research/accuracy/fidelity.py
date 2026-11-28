"""Q1 parser fidelity + Q6 data-hygiene checks. Usage: python3 -I fidelity.py EXTRACT_DIR"""
import os, sys
from collections import Counter, defaultdict

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # -I drops the script dir
from common import DAY, HOUR, MIN, events, load, window

files = load(sys.argv[1])
since, now = window(files)

print("## Q1 memmem vs json.loads top-level timestamp (all lines, 14d files)")
st, by_type = Counter(), defaultdict(Counter)
nested_skew = []
for f in files.values():
    prev = None
    for r in f.rows:
        mm, top = r["mm"], r["top"]
        if r["type"] == "!bad":
            s = "unparsable"
        elif mm is None and top is None:
            s = "no timestamp"
        elif mm is None:
            s = "top only (memmem miss)"
        elif top is None:
            s = "nested only"
            if prev is not None:
                nested_skew.append(abs(mm - prev))
        else:
            s = "equal" if mm == top else "MISMATCH"
        st[s] += 1
        by_type[s][r["type"]] += 1
        if top is not None:
            prev = top
for s, n in st.most_common():
    print(f"| {s} | {n} | {dict(by_type[s].most_common(4))} |")
if nested_skew:
    ns = sorted(nested_skew)
    big = sum(x > 5 * MIN for x in ns)
    print(f"nested-only vs previous top-level ts: median {ns[len(ns)//2]/1000:.0f}s, >5min {big}/{len(ns)}, max {ns[-1]/HOUR:.1f}h")

print("\n## Q6 hygiene (events inside the 14d window the binary keeps)")
ev = {fid: events(f, since, now) for fid, f in files.items()}
total = sum(map(len, ev.values()))
print(f"events kept: {total}; files: {len(files)}")

back, back_big = 0, []
for f in files.values():
    last = None
    for r in ev[f.fid]:
        if last is not None and r["mm"] < last - MIN:
            back += 1
            back_big.append(last - r["mm"])
        last = r["mm"] if last is None else max(last, r["mm"])
print(f"backward jumps >1min in file order: {back}; >1h: {sum(x > HOUR for x in back_big)}; max {max(back_big, default=0)/HOUR:.1f}h")

out_of_window = sum(1 for f in files.values() for r in f.rows if r["mm"] is not None and not since <= r["mm"] <= now)
print(f"timestamped lines outside window in recent files (dropped by range check): {out_of_window}")

side_in_sessions = sum(r["side"] for f in files.values() if f.kind == "session" for r in ev[f.fid])
print(f"isSidechain lines in session files: {side_in_sessions}")

# Same uuid in several files: resumed/forked history copied with its original timestamps.
seen = defaultdict(set)
for f in files.values():
    for r in ev[f.fid]:
        if r["uuid"]:
            seen[r["uuid"]].add(f.fid)
dup = {u: fs for u, fs in seen.items() if len(fs) > 1}
kinds = Counter(tuple(sorted(files[x].kind for x in fs)) for fs in dup.values())
print(f"uuids present in >1 file: {len(dup)} of {len(seen)}; file-kind combos {dict(kinds.most_common(5))}")
dup_files = Counter(x for fs in dup.values() for x in fs)
print(f"files containing copied uuids: {len(dup_files)}")

# Line types that open a new active segment (first event after a >5 min gap).
opener, lone = Counter(), Counter()
for f in files.values():
    e = sorted(ev[f.fid], key=lambda r: r["mm"])
    for i in range(1, len(e)):
        if e[i]["mm"] - e[i - 1]["mm"] > 5 * MIN:
            opener[(e[i]["type"], e[i]["sub"])] += 1
            nxt = e[i + 1]["mm"] if i + 1 < len(e) else None
            if nxt is None or nxt - e[i]["mm"] > 5 * MIN:
                lone[(e[i]["type"], e[i]["sub"])] += 1
print(f"segment-opening line types: {opener.most_common(8)}")
print(f"single-event segments by type (each = a start + 5 min billed): {sum(lone.values())} {lone.most_common(6)}")

wall_long = Counter()
for f in files.values():
    if ev[f.fid]:
        span = ev[f.fid][-1]["mm"] - ev[f.fid][0]["mm"]
        wall_long[">24h" if span > DAY else ">4h" if span > 4 * HOUR else "<=4h"] += 1
print(f"timeline spans: {dict(wall_long)}")

back_types = Counter()
for f in files.values():
    last = None
    for r in ev[f.fid]:
        if last is not None and r["mm"] < last - HOUR:
            back_types[(r["type"], r["top"] is None)] += 1
        last = r["mm"] if last is None else max(last, r["mm"])
print(f"backward >1h by (type, nested-only): {back_types.most_common(5)}")

print("\n## Q6 impact on the active model (idle 5)")
from common import month_scale, price, segments


def run(name, pick):
    tls = [sorted(r["mm"] for r in ev[f.fid] if pick(f, r)) for f in files.values()]
    tls = [t for t in tls if t]
    iv = [x for t in tls for x in segments(t, 5 * MIN)]
    p = price(iv, month_scale(tls, since, now))
    print(f"| {name} | {p['vm_h']:.1f} | {p['starts']} | {p['total']:.2f} |")


print("| scenario | VM-h | starts | $/mo |\n|---|---|---|---|")
run("baseline (python port)", lambda f, r: True)
run("drop nested-only lines", lambda f, r: r["top"] is not None)
run("drop uuids copied into other subagent files (keep first file)", lambda f, r: not (r["uuid"] in dup and f.fid != min(dup[r["uuid"]])))
meta = {"queue-operation", "system", "attachment", "frame-link", "api-request"}
run("only user/assistant lines", lambda f, r: r["type"] in ("user", "assistant"))
