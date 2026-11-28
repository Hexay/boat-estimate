# boat-estimate

Reads your coding-agent transcripts (Claude Code, Codex CLI, Gemini CLI) and estimates what running those
sessions and subagents on [boat](https://boat.dev) VMs would cost per month.

![dashboard](docs/demo.gif)

```sh
npx boat-estimate
npx boat-estimate --by-project --size large
```

Without Node:

```sh
curl -fsSL https://boat.dev/estimate.sh | sh
curl -fsSL https://boat.dev/estimate.sh | sh -s -- --by-project --size large
```

Windows (PowerShell; the TLS line is for Windows PowerShell 5.1, which may default to TLS 1.0):

```powershell
[Net.ServicePointManager]::SecurityProtocol = 'Tls12'; irm https://boat.dev/estimate.ps1 | iex
& ([scriptblock]::Create((irm https://boat.dev/estimate.ps1))) --by-project
```

| Flag | Default | |
|---|---|---|
| `--days N` | 30 | history window; costs are scaled to 30 days |
| `--size` | `default` | size used for the plan pick (the table shows all sizes) |
| `--idle MIN` | 5 | gap after which a VM counts as stopped (active estimate) |
| `--subagents` | `shared` | `shared`: subagents run on their parent session's VM; `own`: each is its own VM |
| `--agents` | `claude,codex,gemini` | which agents' transcripts to read |
| `--project TEXT` | all | only projects whose (encoded) path contains TEXT |
| `--dir PATH` | `$CLAUDE_CONFIG_DIR/projects` or `~/.claude/projects` | Claude Code projects dir |
| `--plain` | off | print the report instead of the dashboard (automatic when piped) |
| `--json` | off | full estimate as JSON |
| `--by-project` | off | per-project breakdown (report) |
| `--no-cache` | off | re-read every transcript |

In a terminal it opens a dashboard: `←→`/`1-4` period (7d/30d/90d/all), `s` size, `+/-` idle,
`a` active/wall, `v` subagent VMs, `↑↓` scroll projects, `q` quit. Transcripts load in the background; every
key re-prices in memory.

## Where transcripts come from

| Agent | Location | Session / subagent |
|---|---|---|
| Claude Code | `$CLAUDE_CONFIG_DIR` or `~/.claude`, `projects/` | `<project>/<id>.jsonl` / `<project>/<id>/subagents/**.jsonl` |
| Codex CLI | `$CODEX_HOME` or `~/.codex`, `sessions/` + `archived_sessions/` | `rollout-*.jsonl[.zst]`; subagents marked in `session_meta` |
| Gemini CLI | `$GEMINI_CLI_HOME` or `~`, `.gemini/tmp/<slug>/chats/` | `session-*.jsonl` / `<parentId>/*.jsonl` |

Projects are keyed by working directory, so one repo used from several agents is one project. opencode
(SQLite), Cursor CLI and Amp aren't supported yet; see `research/agent-transcripts.md`.

Reruns only read what was appended since the last run, via a cache at `~/.cache/boat-estimate/scan.bin`
(`~/Library/Caches` on macOS, `%LOCALAPPDATA%` on Windows).

## Model

- **active**: a VM runs while events arrive and stops `--idle` minutes after the last one; each resume is a
  start. A gap doesn't count as a stop when the event ending it is a returning tool result or a subagent
  handing back (the VM was busy through the gap), so long tool and agent runs stay one VM. **wall clock**:
  first to last event, one start. Treat wall clock as an upper bound: it bills nights in sessions resumed
  across days.
- **subagents**: `shared` (default) puts subagents on their parent session's VM, since Claude Code runs them
  inside the parent's process. `own` bills each as a separate VM, for flows that fan out to their own boxes.
- Plan pick: cheapest of $20/$100/$500/$2000 that fits size, VMs at once and start ceilings; cost =
  plan + VM time past the plan + extra-start fees (trailing minute/hour/day brackets).
- Monthly = window cost × 30 / days covered (the full window once your history predates it).
- Prices live in `src/pricing.rs` (`PRICES_CHECKED`).

### How accurate is it?

`research/accuracy.md` audits the model against 14 days of real transcripts (1.5M lines):

- Timestamp extraction matched the parsed JSON on every line.
- The subagent model is the biggest lever: `own` comes out about 4× higher than the default `shared`.
- `--idle` matters next. Very short values pile up start fees, and the idle tail is about 30% of VM-hours at
  the default. Set it to boat's real auto-stop delay.
- Gaps bounded by a returning tool result or subagent are counted as busy, not idle (since v0.2.1). On the
  audited data that raised VM-hours about 38%, cut starts about 60%, and moved the total roughly +$10/mo.
- A resume within 10 minutes of its stop usually takes back the kept machine, which boat doesn't count as a
  start (since v0.2.2). That cut starts about 24% on 14 and 30 days of data, with no change in dollars.
- Short windows swing a lot with day-to-day usage. Prefer `--days 14` or more.

## Release

Bump `version` in `Cargo.toml`, then push a tag `v<version>`. `.github/workflows/release.yml` builds static
binaries for linux/macOS/Windows × x86_64/arm64, attaches them to the GitHub release and publishes the npm
packages (`npm/build.mjs`: one per platform plus the `boat-estimate` launcher) via npm trusted publishing:
each package's npmjs.com settings list repo `Hexay/boat-estimate`, workflow `release.yml`. `install.sh` / `install.ps1` (hosted at `boat.dev/estimate.sh` / `.ps1`) download the latest
release. Without the boat.dev host:

```sh
curl -fsSL https://raw.githubusercontent.com/Hexay/boat-estimate/main/install.sh | sh
[Net.ServicePointManager]::SecurityProtocol = 'Tls12'; irm https://raw.githubusercontent.com/Hexay/boat-estimate/main/install.ps1 | iex
```

## Dev

CI (`.github/workflows/ci.yml`) runs fmt, clippy, tests on Linux/macOS/Windows and an npm packaging check.

```sh
cargo test
cargo build --release
cargo build --profile profiling                     # release + symbols, for perf/samply/heaptrack
python3 tools/compare.py                            # headline across windows × subagent modes
python3 tools/fake_transcripts.py /tmp/fake --days 90 --scale 12   # demo data, no real projects
uv run --with pillow --with pyte tools/snap.py docs/demo.gif --rows 30 --wait 4 \
  --keys s s + + a a Right Right --args="--dir /tmp/fake --agents claude --no-cache"
```
