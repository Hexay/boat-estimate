# boat-estimate

Reads your Claude Code transcripts (`~/.claude/projects`) and estimates what running those sessions and
subagents on [boat](https://boat.dev) VMs would cost per month.

```sh
curl -fsSL https://boat.dev/estimate.sh | sh
curl -fsSL https://boat.dev/estimate.sh | sh -s -- --by-project --size large
```

| Flag | Default | |
|---|---|---|
| `--days N` | 30 | history window; costs are scaled to 30 days |
| `--size` | `default` | size used for the plan pick (the table shows all sizes) |
| `--idle MIN` | 5 | gap after which a VM counts as stopped (active estimate) |
| `--project TEXT` | all | only project dirs containing TEXT |
| `--dir PATH` | `$CLAUDE_CONFIG_DIR/projects` or `~/.claude/projects` | |
| `--by-project` | off | per-project breakdown |

## Model

- Each session and each subagent (`<session>/subagents/**.jsonl`, workflow agents included) is its own VM.
- **active**: VM runs while events arrive and stops `--idle` minutes after the last one; each resume is a
  start. **wall clock**: first to last event, one start.
- Plan pick: cheapest of $20/$100/$500/$2000 that fits size, VMs at once and start ceilings; cost =
  plan + VM time past the plan + extra-start fees (trailing minute/hour/day brackets).
- Prices live in `src/pricing.rs` (`PRICES_CHECKED`).

## Release

Push a tag `v*`; `.github/workflows/release.yml` builds static binaries for linux/macOS × x86_64/arm64
and attaches them to the GitHub release. `install.sh` (hosted at `boat.dev/estimate.sh`) downloads the
latest one. Without the boat.dev host:

```sh
curl -fsSL https://raw.githubusercontent.com/Hexay/boat-estimate/main/install.sh | sh
```

## Dev

```sh
cargo test
cargo build --release
```
