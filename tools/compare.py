"""Headline estimate across windows and subagent modes, for checking model changes.

python3 tools/compare.py [--days 3 7 14 30] [-- extra boat-estimate flags]
"""

import argparse
import json
import subprocess
from pathlib import Path

BIN = Path(__file__).resolve().parent.parent / "target/release/boat-estimate"


def main() -> None:
    p = argparse.ArgumentParser()
    p.add_argument("--days", type=int, nargs="+", default=[3, 7, 14, 30])
    p.add_argument("extra", nargs=argparse.REMAINDER)
    a = p.parse_args()
    extra = [x for x in a.extra if x != "--"]
    print(f"{'subagents':<9} {'days':>4} {'covered':>7} {'VM-h':>7} {'starts':>7} {'plan':>6} {'$/mo':>8}")
    for mode in ["own", "shared"]:
        for d in a.days:
            out = subprocess.run([BIN, "--json", "--days", str(d), "--subagents", mode, *extra],
                                 check=True, capture_output=True, text=True).stdout
            e = json.loads(out)
            s = e["active"]
            q = s["quotes"][s["cheapest"]] if s["cheapest"] is not None else None
            plan, total = (f"${q['plan']['usd']:.0f}", f"${q['total_usd']:.0f}") if q else ("-", "-")
            print(f"{mode:<9} {d:>4} {e['days_covered']:>7.1f} {s['vm_hours']:>7.0f} {s['starts']:>7} {plan:>6} {total:>8}")


if __name__ == "__main__":
    main()
