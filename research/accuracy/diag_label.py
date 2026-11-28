"""Files whose id-tracked pending set is non-empty at EOF, with the stuck ids. Usage: diag_label.py EXTRACT_DIR"""
import os, sys
from collections import Counter

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # -I drops the script dir
from common import load

files = load(sys.argv[1])
stuck_files, stuck = 0, Counter()
for f in files.values():
    uses, results = {}, set()
    for r in f.rows:
        if r["ntu"]:
            uses.update(zip(r["tu_ids"].split(","), r["names"].split(",")))
        if r["ntr"]:
            results.update(r["tr_ids"].split(","))
    left = {i: n for i, n in uses.items() if i not in results}
    if left:
        stuck_files += 1
        stuck.update(left.values())
        if stuck_files <= 3:
            print(f.path, list(left.items())[:3])
print(f"files with unresolved tool_use ids: {stuck_files}/{len(files)}; by tool {stuck.most_common(8)}")
