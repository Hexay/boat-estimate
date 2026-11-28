"""One streaming pass over recent transcripts -> compact per-line TSV for the accuracy analyses.

Usage: python3 -I extract.py OUT_DIR [DAYS=14] [ROOT=~/.claude/projects]
Writes OUT_DIR/files.tsv and OUT_DIR/lines.tsv.gz; prints a short summary.
"""
import gzip, json, os, sys, time
from datetime import datetime
from multiprocessing import Pool

KEY = b'"timestamp":"'
SUB_TU = b'"type":"tool_use"'
SUB_TR = b'"type":"tool_result"'
SUB_STOP = b'"stop_reason":"tool_use"'
NOTIF = b"<task-notification>"


def iso_ms(s):
    try:
        return int(datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp() * 1000)
    except Exception:
        return None


def discover(root, since):
    out = []
    for proj in sorted(os.listdir(root)):
        pdir = os.path.join(root, proj)
        if not os.path.isdir(pdir):
            continue
        for name in os.listdir(pdir):
            p = os.path.join(pdir, name)
            if name.endswith(".jsonl") and os.path.isfile(p):
                out.append((p, proj, "session", name[:-6]))
            elif os.path.isdir(p):
                for dp, _, fs in os.walk(os.path.join(p, "subagents")):
                    out.extend((os.path.join(dp, f), proj, "subagent", name) for f in fs if f.endswith(".jsonl"))
    return [(p, proj, k, parent, os.path.getsize(p)) for p, proj, k, parent in out if os.path.getmtime(p) >= since]


def content_facts(o):
    """(tool_use ids, tool_result ids, tool names, bg starts, is human text prompt)."""
    m = o.get("message")
    if not isinstance(m, dict):
        return [], [], [], 0, False
    c = m.get("content")
    if isinstance(c, str):
        return [], [], [], 0, o.get("type") == "user"
    tu, tr, names, bg, text = [], [], [], 0, False
    for b in c if isinstance(c, list) else []:
        if not isinstance(b, dict):
            continue
        t = b.get("type")
        if t == "tool_use":
            tu.append(b.get("id", ""))
            names.append(b.get("name", "?"))
            inp = b.get("input") or {}
            if isinstance(inp, dict) and inp.get("run_in_background") is True:
                bg += 1
        elif t == "tool_result":
            tr.append(b.get("tool_use_id", ""))
        elif t == "text" and o.get("type") == "user":
            text = True
    return tu, tr, names, bg, text


def perm_source(o):
    """'config'/'hook' = auto-decided; 'user_*' = a human answered a permission prompt."""
    p = o.get("permissionDecision")
    return f"{p.get('decision', '')}:{p.get('source', '')}" if isinstance(p, dict) else ""


def scan(arg):
    fid, path = arg
    rows = []
    with open(path, "rb") as f:
        for ln, raw in enumerate(f):
            i = raw.find(KEY)
            mm = None
            if i >= 0:
                v = raw[i + len(KEY): i + len(KEY) + 40].split(b'"', 1)[0].decode("ascii", "replace")
                mm = iso_ms(v)
            try:
                o = json.loads(raw)
                ok = isinstance(o, dict)
            except Exception:
                ok = False
            if not ok:
                rows.append((fid, ln, mm, None, "!bad", "", 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, "", "", "", "", ""))
                continue
            top = o.get("timestamp")
            top = iso_ms(top) if isinstance(top, str) else None
            typ = o.get("type", "")
            sub = o.get("subtype", "") if typ == "system" else ""
            tu, tr, names, bg, text = content_facts(o)
            rows.append((
                fid, ln, mm, top, typ, sub,
                int(bool(o.get("isSidechain"))), len(tu), len(tr),
                raw.count(SUB_TU), raw.count(SUB_TR), int(SUB_STOP in raw),
                bg, raw.count(NOTIF), int(text), len(raw),
                ",".join(names), o.get("uuid", "") or "", perm_source(o), ",".join(tu), ",".join(tr),
            ))
    return fid, rows


def cell(x):
    return "" if x is None else str(x).replace("\t", " ").replace("\n", " ")


def main():
    out = sys.argv[1]
    days = float(sys.argv[2]) if len(sys.argv) > 2 else 14
    root = os.path.expanduser(sys.argv[3] if len(sys.argv) > 3 else "~/.claude/projects")
    os.makedirs(out, exist_ok=True)
    t0 = time.time()
    files = discover(root, time.time() - days * 86400)
    with open(os.path.join(out, "files.tsv"), "w") as fh:
        fh.write("fid\tpath\tproject\tkind\tparent\tsize\n")
        for fid, (p, proj, k, parent, size) in enumerate(files):
            fh.write(f"{fid}\t{p}\t{proj}\t{k}\t{parent}\t{size}\n")
    n = 0
    with gzip.open(os.path.join(out, "lines.tsv.gz"), "wt", compresslevel=3) as g, Pool(4) as pool:
        # big files first so the tail of the pool isn't one huge file
        order = sorted(range(len(files)), key=lambda i: -files[i][4])
        for fid, rows in pool.imap_unordered(scan, [(i, files[i][0]) for i in order], chunksize=1):
            for r in rows:
                g.write("\t".join(map(cell, r)) + "\n")
            n += len(rows)
    gb = sum(f[4] for f in files) / 1e9
    print(f"{len(files)} files, {gb:.2f} GB, {n} lines in {time.time() - t0:.0f}s")


if __name__ == "__main__":
    main()
