"""Q4 subagents as own VMs vs folded into the parent session; Q5 window stability of each model.
Usage: python3 -I subagents.py EXTRACT_DIR"""
import contextlib, io, os, sys
from collections import defaultdict

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # -I drops the script dir
with contextlib.redirect_stdout(io.StringIO()):
    import gaps as G
from common import DAY, PRICE_HEADER, fmt_price, month_scale, price, segments, union

files, lab, cls, IDLE, now = G.files, G.lab, G.cls, G.IDLE, G.now


def timeline_iv(fid, since, busy):
    ev = lab[fid]
    keep = [G.machine_end(n[2]) for n in ev[1:]] + [False] if busy else None
    lo = next((i for i, e in enumerate(ev) if e[0] >= since), len(ev))
    ts = [e[0] for e in ev[lo:]]
    return (segments(ts, IDLE, keep[lo:] if keep else None), ts) if ts else ([], [])


def run(name, since, fold=False, busy=False, sessions_only=False, wall=False, show=True, full_window=False):
    groups = defaultdict(list)
    for fid in lab:
        f = files[fid]
        if sessions_only and f.kind != "session":
            continue
        groups[(f.project, f.parent) if fold else fid].append(fid)
    iv, tls = [], []
    for fids in groups.values():
        part = []
        for fid in fids:
            seg, ts = timeline_iv(fid, since, busy)
            if ts:
                part += [(ts[0], ts[-1])] if wall else seg
                tls.append(ts)
        iv += union(part) if fold else part
    p = price(iv, 30 * DAY / (now - since) if full_window else month_scale(tls, since, now))
    if show:
        print(fmt_price(name, p))
    return p


since = now - 14 * DAY
print("## Q4 subagent model (14d, idle 5)\n" + PRICE_HEADER)
base = run("A each subagent own VM (current)", since)
sess = run("B sessions only (subagents dropped)", since, sessions_only=True)
fold = run("C subagents folded into parent (union)", since, fold=True)
busy = run("D current + busy gaps kept (H end)", since, busy=True)
rec = run("E folded + busy gaps kept", since, fold=True, busy=True)
run("wall, current", since, wall=True)
run("wall, folded", since, fold=True, wall=True)
n_sub = sum(1 for fid in lab if files[fid].kind == "subagent")
orphans = sum(1 for fid in lab if files[fid].kind == "subagent" and not any(
    files[x].kind == "session" and files[x].parent == files[fid].parent and files[x].project == files[fid].project for x in lab))
print(f"subagent timelines {n_sub}; with no parent session file in window: {orphans}")
print(f"subagent share of starts: {(base['starts'] - sess['starts']) / base['starts']:.1%}; "
      f"of start fees: {(base['fees'] - sess['fees']) / max(base['fees'], 1e-9):.1%}; of VM-h: {(base['vm_h'] - sess['vm_h']) / base['vm_h']:.1%}")

print("\n## Q5 monthly $ by window length (python port; days_covered = now - first event, min 1)")
print("| days | A current $/mo | A starts | C folded $/mo | E folded+busy $/mo | E plan | A, full-window denom | E, full-window denom |\n|---|---|---|---|---|---|---|---|")
for d in (1, 3, 7, 14):
    s = now - d * DAY
    a, c, e = run("", s, show=False), run("", s, fold=True, show=False), run("", s, fold=True, busy=True, show=False)
    af, ef = run("", s, show=False, full_window=True), run("", s, fold=True, busy=True, show=False, full_window=True)
    plan = f"${e['plan']:.0f}" if e["plan"] else "none"
    print(f"| {d} | {a['total']:.2f} | {a['starts']} | {c['total']:.2f} | {e['total']:.2f} | {plan} | {af['total']:.2f} | {ef['total']:.2f} |")
