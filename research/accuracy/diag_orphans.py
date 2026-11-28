"""tool_use ids that never get a tool_result in the same file. Usage: python3 -I diag_orphans.py FILE.jsonl..."""
import json, sys
from collections import Counter

orph_names, total, orph, resolved_elsewhere = Counter(), 0, 0, 0
for path in sys.argv[1:]:
    uses, results, sample = {}, set(), {}
    for raw in open(path, "rb"):
        try:
            o = json.loads(raw)
        except Exception:
            continue
        c = (o.get("message") or {}).get("content") if isinstance(o.get("message"), dict) else None
        for b in c if isinstance(c, list) else []:
            if not isinstance(b, dict):
                continue
            if b.get("type") == "tool_use":
                uses.setdefault(b.get("id"), (b.get("name"), o.get("type"), o.get("message", {}).get("stop_reason"), o.get("requestId", "")[:12]))
            elif b.get("type") == "tool_result":
                results.add(b.get("tool_use_id"))
    total += len(uses)
    for i, meta in uses.items():
        if i not in results:
            orph += 1
            orph_names[meta[0]] += 1
            sample.setdefault(meta[0], i)
    if sample:
        print(path.rsplit("/", 1)[-1], dict(list(sample.items())[:3]))
print(f"tool_use ids {total}, without tool_result in file {orph}: {orph_names.most_common(8)}")
