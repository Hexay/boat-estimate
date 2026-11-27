# boat-estimate

Reads your Claude Code transcripts (`~/.claude/projects`) and estimates what running those sessions and
subagents on [boat](https://boat.dev) VMs would cost per month.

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
| `--project TEXT` | all | only project dirs containing TEXT |
| `--dir PATH` | `$CLAUDE_CONFIG_DIR/projects` or `~/.claude/projects` | |
| `--plain` | off | print the report instead of the dashboard (automatic when piped) |
| `--json` | off | full estimate as JSON |
| `--by-project` | off | per-project breakdown (report) |

In a terminal it opens a dashboard: `←→`/`1-4` period (7d/30d/90d/all), `s` size, `+/-` idle,
`a` active/wall, `↑↓` scroll projects, `q` quit. Transcripts load in the background; every key re-prices
in memory.

## Model

- Each session and each subagent (`<session>/subagents/**.jsonl`, workflow agents included) is its own VM.
- **active**: VM runs while events arrive and stops `--idle` minutes after the last one; each resume is a
  start. **wall clock**: first to last event, one start.
- Plan pick: cheapest of $20/$100/$500/$2000 that fits size, VMs at once and start ceilings; cost =
  plan + VM time past the plan + extra-start fees (trailing minute/hour/day brackets).
- Prices live in `src/pricing.rs` (`PRICES_CHECKED`).

## Release

Bump `version` in `Cargo.toml`, then push a tag `v<version>`. `.github/workflows/release.yml` publishes the
npm packages (`npm/build.mjs`: one per platform plus the `boat-estimate` launcher; needs the `NPM_TOKEN`
repo secret) and builds static binaries for linux/macOS × x86_64/arm64 Windows x86_64/arm64 (`.zip`) and attaches them to the GitHub release. `install.sh` / `install.ps1`
(hosted at `boat.dev/estimate.sh` / `.ps1`) download the latest one. Without the boat.dev host:

```sh
curl -fsSL https://raw.githubusercontent.com/Hexay/boat-estimate/main/install.sh | sh
[Net.ServicePointManager]::SecurityProtocol = 'Tls12'; irm https://raw.githubusercontent.com/Hexay/boat-estimate/main/install.ps1 | iex
```

## Dev

```sh
cargo test
cargo build --release
cargo build --profile profiling     # release + symbols, for perf/samply/heaptrack
uv run --with pillow --with pyte tools/snap.py out.png --keys Right a   # dashboard screenshot
```
