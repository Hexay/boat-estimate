#!/usr/bin/env bash
# Idle sweep (--days 14) and window sweep (--idle 5) of the release binary; JSON per run in $1.
set -euo pipefail
out=${1:?out dir}
bin=/srv/agents/work/boat/estimate/target/release/boat-estimate
mkdir -p "$out"
for idle in 1 2 5 10 15 30 60; do
  "$bin" --json --days 14 --idle "$idle" > "$out/d14_i$idle.json"
done
for days in 1 3 7 30; do
  "$bin" --json --days "$days" --idle 5 > "$out/d${days}_i5.json"
done
python3 -I "$(dirname "$0")/summarize_binary.py" "$out"
