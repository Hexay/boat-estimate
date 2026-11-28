# boat-estimate accuracy audit (2026-11-28)

Data: this devbox's `~/.claude/projects`, files modified in the last 14 days (1160 files, 4.65 GB, 1.51 M lines,
63 sessions + 1078 subagent timelines). Headline = active model, idle 5, `default` size, cheapest plan.
Scripts in `research/accuracy/` (see "Reproduce"). The Python port in `common.py` reproduces the binary exactly
(14d/idle 5: 1527.4 VM-h, 5416 starts, $220.72/mo), so all counterfactuals below come from the same model code.

**Bottom line:** the current headline is **$221/mo**. A model that matches how Claude Code actually runs (subagents
in the parent's process, VM kept up while a tool or background task is running) gives **~$56–70/mo** on the same
data. Treating each subagent as its own VM is by far the biggest error. The parser is fine.

## 1. Parser fidelity: memmem's first `"timestamp":"` vs `json.loads(line)["timestamp"]`

| status | lines | notes |
|---|---|---|
| equal | 1,120,298 | assistant, user, api-request, queue-operation, ... |
| **mismatch** | **0** | |
| no timestamp anywhere | 383,553 | api-request-blob, data-flow-records, last-prompt, ... (correctly skipped) |
| nested only (no top-level) | 1,346 | all `file-history-snapshot` (`snapshot.timestamp`); 84 are >5 min off the previous event, max 165 h |
| unparsable | 2 | truncated tail lines of live files |

Dropping the nested-only lines changes VM-h by <0.1 and starts by 0. **Recommendation:** none needed. Optionally
skip lines starting `{"type":"file-history-snapshot"`. Impact: $0.

## 2. Gap structure and idle sensitivity

Inter-event gaps (973 k): p50 0.2 s, p90 5.3 s, p99 146 s, p99.9 24 min.

| gap | count | share | total gap time |
|---|---|---|---|
| <1 min | 955,134 | 98.03% | 523 h |
| 1-5 min | 14,931 | 1.53% | 553 h |
| 5-15 min | 2,793 | 0.29% | 399 h |
| 15-60 min | 1,138 | 0.12% | 556 h |
| >1 h | 345 | 0.04% | 4,143 h |

Binary, `--days 14`, current model (VM-h for the 11.24 days covered):

| --idle | VM-h | starts | plan | start fees/mo | $/mo |
|---|---|---|---|---|---|
| 1 | 862 | 20,341 | $500 | 1,203 | 1,703 |
| 2 | 1,145 | 12,141 | $500 | 127 | 627 |
| **5** | **1,527** | **5,416** | $100 | 74 | **221** |
| 10 | 1,888 | 3,341 | $100 | 0 | 181 |
| 15 | 2,131 | 2,623 | $100 | 0 | 205 |
| 30 | 2,679 | 1,918 | $100 | 0 | 257 |
| 60 | 3,516 | 1,485 | $100 | 0 | 338 |

The curve bottoms out at idle 10 and blows up below 5, where start fees dominate. At idle 5, 5416 × 5 min = 451 h
(30% of VM-h) is idle tail added after the last event. **Recommendation:** set the `--idle` default to boat's
actual auto-stop delay (check docs.boat.dev). If that delay is under 5 min, the current model gets much more
expensive, and only fixes 3 and 4 below keep that from happening.

## 3. Busy vs human-wait gaps (>5 min)

The state after each line is tracked in file order: pending tool_use ids (matched to tool_result ids) and
`run_in_background` launches (closed by `<task-notification>`). Gotcha: Claude Code re-logs tool_use blocks after
their result, so ids that already have a result must not be reopened.

| timeline | state before gap | gaps | share | gap hours |
|---|---|---|---|---|
| session | waiting on human (turn ended) | 1,043 | 24.4% | 3,654 |
| session | background task running | 227 | 5.3% | 94 |
| session | AskUserQuestion / ExitPlanMode | 17 | 0.4% | 23 |
| subagent | background task running (192 + 1,888 confirmed by notification) | 2,152 | 50.3% | 796 |
| subagent | foreground tool running (Bash) | 251 | 5.9% | 39 |
| subagent | turn ended (later SendMessage / notification) | 530 | 12.4% | 465 |
| other (permission prompt, unresolved) | | 57 | 1.3% | 27 |

The counter undercounts busy time. Of the session gaps labeled "human", 743 end with a queued
`<task-notification>`: these are background Agent/Workflow completions, which carry no `run_in_background` flag. The
ending line is the more reliable signal. **A VM that was stopped can't produce a tool_result or task notification,
so a gap ending in either was busy.**

| scenario (14d, idle 5) | VM-h | starts | plan | fees/mo | $/mo |
|---|---|---|---|---|---|
| current | 1,528 | 5,418 | $100 | 74 | 221 |
| keep gaps open while a foreground tool runs | 1,546 | 5,165 | $100 | 49 | 198 |
| + while a background task (by counter) runs | 2,241 | 2,737 | $100 | 0 | 215 |
| **H end: gap ended by `"type":"tool_result"` or `<task-notification>`** | **2,576** | **1,836** | $100 | 0 | **247** |
| H prev: line before gap has `"type":"tool_use"` | 1,591 | 5,099 | $100 | 41 | 194 |

Detector vs counter truth: H prev has 94% precision but only 11% recall. It sees foreground tools only. H end has
89% recall. Its 1201 "false positives" are nearly all the background-Agent notifications the counter misses, so
they are real busy time. **Recommendation:** in `timestamps::for_each`, also memmem the current line for
`<task-notification>` and `"type":"tool_result"`, and store a "machine-resumed" bit with each timestamp. In
`model::active`, don't split before an event that has this bit. Cost is two extra memmem calls per line, and only
on lines that are kept. Impact on the current model alone: +$27/mo, with VM-h +69% and starts −66%. The two shifts
partly cancel in dollars, which hides how much the breakdown is off. Combined with fix 4 below, it gives the
recommended number.

## 4. Subagent model

| scenario (14d, idle 5) | VM-h | starts | plan | fees/mo | $/mo |
|---|---|---|---|---|---|
| A: each subagent is its own VM (current) | 1,528 | 5,418 | $100 | 74 | 221 |
| B: sessions only | 434 | 1,352 | $20 | 41 | 82 |
| **C: subagents folded into parent (union of intervals)** | **478** | **924** | **$20** | 7 | **53** |
| D: A + H end | 2,576 | 1,836 | $100 | 0 | 247 |
| **E: C + H end (recommended)** | **726** | **329** | **$20** | 0.4 | **70** |
| wall, current / folded | 6,176 / 4,094 | 1,141 / 64 | | | 593 / 393 |

Subagents account for **75% of starts, 45% of start fees and 72% of VM-h**. Folding them in adds only 44 VM-h on top
of the sessions' own time: subagents mostly run in parallel with each other, and inside the parent's active time.
All 1078 subagent files have a parent session in the window, so there are no orphans to handle. **Recommendation:**
key timelines by `(project, session id)`, where the session id is the dir above `subagents/`, and union
segments per key. The memory note says "each subagent = its own VM" was the user's decision, so confirm with them
before changing it. Impact: **$221 → $53** (−76%), or **$70** with fix 3.

## 5. Extrapolation stability

| --days | covered | binary $/mo (A) | starts | C folded | E folded+busy | E, denominator = full window |
|---|---|---|---|---|---|---|
| 1 | 1.00 | 500.00 ($500 plan) | 1,199 | 108 | 141 | 141 |
| 3 | 3.00 | 473.55 | 2,212 | 93 | 82 | 82 |
| 7 | 7.00 | 245.57 | 3,158 | 52 | 54 | 54 |
| 14 | 11.24 | 220.72 | 5,416 | 53 | 70 | 56 |
| 30 | 30.00 | 139.82 | 9,828 | (n/a, 14d extract) | | |

Daily active VM-h over 30 days averages 100 h/day with a standard deviation of 78, and 5 days had none. A 7-day
window extrapolates to anywhere between 1,646 and 4,328 VM-h/mo, and a 14-day window to 2,426–3,715. A 3.5×
spread across windows is expected with day-to-day variance like this.

There is also a bias. `days_covered = now − first event in window`, so a quiet stretch at the start of the window
shrinks the denominator. Here a weekend made 14 days count as 11.24, inflating the result ×1.245 ($221 vs $177
with a 14-day denominator). **Recommendation:** use the full `--days` as the denominator whenever any scanned file
has events before `since`. The range check already sees this: 146,886 lines were dropped as out of window. Fall
back to first-event only for genuinely new users. Keep 30 days as the default and print a "based on N active days"
caveat. Impact: −$44/mo on 14d, about $0 on 30d.

## 6. Other risks checked

| check | finding | impact |
|---|---|---|
| clock skew / out-of-order lines | 1,800 backward jumps >1 min in file order, 193 >1 h (mostly `attachment` lines with old times); sorting handles them | ~0 |
| resumed sessions spanning days | 53 timelines span >24 h; the active model splits them correctly; **wall is meaningless here** (it bills nights) | wall overstates ×2.7 |
| copied history (same uuid in several files) | 1,086 uuids across 26 subagent files (workflow forks); dropping the copies changes VM-h by −1.2 | ~0 |
| sidechain lines in session files | 0 | 0 |
| metadata-only events (queue-operation, system, attachment) | open 1,148 segments; counting only user/assistant lines: −5% VM-h, +3% starts | ±$12 |
| long background bash / Monitor / agents | the dominant busy-gap source (§3); invisible to the current scanner | in fix 3 |
| idle tail | 30% of current VM-h is the +idle tail; in E it is 27 h of 726 | depends on boat's stop delay |

## Recommendations, ranked by impact on the $221 headline

1. Fold subagents into the parent session's timeline (§4): **−$168** (to $53).
2. Don't split at gaps ended by a tool_result or task notification (§3): **+$17** on top of 1 (to $70); starts −64%.
3. Use the full window as the denominator when older history exists (§5): **−$14** on top of 1+2 (to $56); −$44 alone.
4. Match `--idle` to boat's real auto-stop delay (§2): ±$40–$1,500 under the current model; much smaller once 1+2 are in.
5. Drop the wall model, or label it "upper bound, bills idle nights" (§6).
6. Parser: no change needed (§1).

## Reproduce

Start with `extract.py OUT 14` (one pass, ~10 s). Then run `fidelity.py` (§1, §6), `gaps.py` (§2, §3) and
`subagents.py` (§4, §5) on OUT, `run_binary.sh BIN` for the binary sweeps, and `daily.py BIN` for §5 spread.
The `diag_*.py` scripts are the one-off checks behind the §3 gotcha.
