"""Write a deterministic fake ~/.claude/projects tree for demos and screenshots (no real project names).

python3 tools/fake_transcripts.py OUT_DIR [--days 30] [--seed 7] [--scale 1]
"""

import argparse
import json
import random
import shutil
from datetime import datetime, timedelta, timezone
from pathlib import Path

# (project dir, sessions per workday, subagents per session)
PROJECTS = [
    ("-home-dev-acme-api", 4.0, 3.0),
    ("-home-dev-acme-web", 3.0, 2.0),
    ("-home-dev-acme-infra", 1.2, 5.0),
    ("-home-dev-acme-mobile", 1.5, 1.0),
    ("-home-dev-docs-site", 0.8, 0.5),
    ("-home-dev-ml-pipeline", 1.0, 8.0),
    ("-home-dev-dotfiles", 0.3, 0.0),
]


def events(rng: random.Random, start: datetime, minutes: float) -> list[datetime]:
    """Bursty event times: quick tool loops with the odd long build or coffee break."""
    out, t, end = [], start, start + timedelta(minutes=minutes)
    while t < end:
        out.append(t)
        r = rng.random()
        gap = rng.uniform(2, 40) if r < 0.85 else rng.uniform(60, 400) if r < 0.97 else rng.uniform(600, 2400)
        t += timedelta(seconds=gap)
    return out


def write(path: Path, times: list[datetime], session: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w") as f:
        for i, t in enumerate(times):
            kind = "user" if i % 2 == 0 else "assistant"
            stamp = t.isoformat(timespec="milliseconds").replace("+00:00", "Z")
            f.write(json.dumps({"type": kind, "sessionId": session, "timestamp": stamp}, separators=(",", ":")) + "\n")


def main() -> None:
    p = argparse.ArgumentParser()
    p.add_argument("out", type=Path)
    p.add_argument("--days", type=int, default=30)
    p.add_argument("--seed", type=int, default=7)
    p.add_argument("--scale", type=float, default=1, help="multiply sessions per day (a team, not one dev)")
    a = p.parse_args()
    rng = random.Random(a.seed)
    shutil.rmtree(a.out, ignore_errors=True)
    today = datetime.now(timezone.utc).replace(hour=0, minute=0, second=0, microsecond=0)
    n = 0
    for day in range(a.days, -1, -1):
        date = today - timedelta(days=day)
        # Busier lately, quieter at weekends.
        load = (0.5 + 0.5 * (a.days - day) / a.days) * (0.25 if date.weekday() >= 5 else 1.0)
        for proj, per_day, subs in PROJECTS:
            for _ in range(int(rng.expovariate(1 / (per_day * load * a.scale)) + 0.5)):
                start = date + timedelta(hours=rng.uniform(8, 19))
                if start > datetime.now(timezone.utc):
                    continue
                sid = f"{rng.getrandbits(64):016x}"
                times = events(rng, start, rng.lognormvariate(3.3, 0.8))
                write(a.out / proj / f"{sid}.jsonl", times, sid)
                for k in range(int(rng.expovariate(1 / subs) + 0.5) if subs else 0):
                    at = rng.choice(times)
                    write(a.out / proj / sid / "subagents" / f"agent-{k}.jsonl",
                          events(rng, at, rng.lognormvariate(1.8, 0.7)), sid)
                n += 1
    print(f"{n} sessions under {a.out}")


if __name__ == "__main__":
    main()
