"""Breaks down 'tool:unresolved' gaps (tool pending, gap not ended by a tool_result).
Usage: python3 -I diag_unresolved.py EXTRACT_DIR"""
import contextlib, io, os, sys
from collections import Counter

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # -I drops the script dir
with contextlib.redirect_stdout(io.StringIO()):
    import gaps as G

end, names, prev = Counter(), Counter(), Counter()
for fid, ev in G.lab.items():
    for i in range(1, len(ev)):
        if ev[i][0] - ev[i - 1][0] > G.IDLE and G.cls[fid][i - 1] == "tool:unresolved":
            n, p = ev[i][2], ev[i - 1][2]
            end[(G.files[fid].kind, n["type"], n["sub"], "text" if n["text"] else "", "notif" if n["notif"] else "")] += 1
            names[(G.files[fid].kind, ev[i - 1][3])] += 1
            prev[(p["type"], p["sub"])] += 1
print("ending line:", end.most_common(10))
print("pending tool:", names.most_common(10))
print("prev line:", prev.most_common(6))
