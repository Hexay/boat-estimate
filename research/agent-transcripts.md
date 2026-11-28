# Other coding agents: transcript storage (researched 2026-11-28)

Sources are shallow clones at these HEADs (paths below are relative to each repo):
- openai/codex `065e18b` (2026-11-28)
- google-gemini/gemini-cli `60f8082` (2026-11-25)
- sst/opencode `2204311e` (2026-11-28, `@opencode/cli` 2.4.1)
- Aider-AI/aider `5dc9490` (2026-05-22)

Cursor CLI and Amp are closed source. Their rows come from community reports and are unverified.

## Summary

| Agent | Root (all OSes) | Override | Format | Per-event time | Project | Subagents |
|---|---|---|---|---|---|---|
| Codex | `~/.codex` (`%USERPROFILE%\.codex`) | `CODEX_HOME` | JSONL per thread, may be `.jsonl.zst` | `"timestamp":"…Z"`, first key on every line | `session_meta.payload.cwd` (line 1) | own rollout file; `source.subagent.thread_spawn.parent_thread_id` |
| Gemini CLI | `~/.gemini/tmp/<slug>/chats/` | `GEMINI_CLI_HOME` (replaces `$HOME`) | JSONL per session, legacy `.json` | `"timestamp":"…Z"` on message lines; `"lastUpdated"` on `$set` lines | `tmp/<slug>/.project_root` holds the abs path | `chats/<parentSessionId>/<childId>.jsonl` |
| opencode ≥1.2 | `$XDG_DATA_HOME/opencode/opencode.db` (default `~/.local/share/opencode`, also on macOS/Windows) | `XDG_DATA_HOME`, `OPENCODE_DB` | SQLite (WAL), one DB for everything | `time_created` INTEGER epoch ms column | `session*.directory` column | `parent_id` column |
| Cursor CLI | `~/.cursor/chats/` (unverified) | ? | SQLite `store.db` per chat (reported) | none known | hash dir | ? |
| Amp | `~/.local/share/amp/threads/T-<uuid>.json` (3rd-party) | ? | one JSON per thread, server is canonical | `meta.sentAt` epoch ms per message | `env.initial.trees[0].uri` (`file://…`) | ? |
| Aider | per repo: `<git_root>/.aider.chat.history.md`, `.aider.input.history` | `--chat-history-file` etc. | Markdown / prompt_toolkit history | session start, user inputs only | file location | none |

## Codex CLI

- Home: `utils/home-dir/src/lib.rs` `find_codex_home()`. Uses `CODEX_HOME` if it is set and non-empty, otherwise `dirs::home_dir()/.codex`.
- Layout: `rollout/src/recorder.rs` `precompute_new_rollout_path()` writes `$CODEX_HOME/sessions/YYYY/MM/DD/rollout-YYYY-MM-DDThh-mm-ss-<threadUuid>[_<rolloutUuid>].jsonl`. The date dirs and the filename stamp use **local** time.
  - Archived threads move to `$CODEX_HOME/archived_sessions/` (`rollout/src/lib.rs` `ARCHIVED_SESSIONS_SUBDIR`). Scan both dirs.
  - The filename parser is in `rollout/src/rollout_file_name.rs`.
- Format: compact JSONL, appended with one `serde_json::to_string` and `write_all` per item (`recorder.rs` `JsonlWriter::write_rollout_item`).
  - Line struct: `history/src/lib.rs` `RolloutLine { timestamp: String, ordinal: Option<u64>, #[serde(flatten)] item }`. `item` is `{"type":"session_meta|response_item|event_msg|turn_context|compacted","payload":{…}}`.
- Timestamp: on every line, as the first key. Format is `[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z` (UTC, ms). The existing first-match parser works unchanged.
- Example:
  ```
  {"timestamp":"2026-11-20T14:03:11.482Z","type":"session_meta","payload":{"session_id":"019a…","id":"019a…","timestamp":"2026-11-20T14:03:11.470Z","cwd":"/srv/agents/work/boat","originator":"codex_cli_rs","cli_version":"0.9x.0","source":"cli",…}}
  {"timestamp":"2026-11-20T14:03:15.002Z","type":"response_item","payload":{"type":"message","role":"user",…}}
  ```
- Project: `session_meta.payload.cwd` on line 1 (`protocol/src/protocol.rs` `SessionMeta`). `turn_context` lines also carry `cwd`. No path encoding, so it has to come from the JSON.
- Subagents: each spawned agent is its **own rollout file** in the same date tree.
  - `SessionMeta.source = {"subagent":{"thread_spawn":{"parent_thread_id":"…","depth":1,…}}}` (`SubAgentSource`, snake_case). There is also a top-level `parent_thread_id`, and `session_id` equals the root thread's id.
  - Other subagent kinds: `review`, `compact`, `memory_consolidation`, `{"other":"guardian"}`.
  - Group by `session_id` to fold children into the root session.
- Gotchas:
  - **Compression**: `rollout/src/compression.rs` has a background worker that zstd-compresses rollouts cold for 7 days or more (`MIN_ROLLOUT_AGE`) to `<name>.jsonl.zst`. Older history is mostly `.zst`, so supporting Codex needs the `zstd` crate. Readers prefer a plain file over a `.zst` sibling.
  - Legacy migration (`thread-store/src/local/rollout_migration/`) rewrites rollouts in place, publishing by atomic rename, into a canonical JSONL. Line timestamps are preserved (`canonicalizer.rs`).
  - Legacy subagent rollouts copied the parent's whole history into the child file (`rollout_migration/subagent.rs`). Those copied lines carry the copy time, so a child can start with a burst of identical timestamps. Harmless for interval unions.
  - `~/.codex/history.jsonl` is just a prompt log. Ignore it. `state_5.sqlite` is an index, not the transcript.

## Gemini CLI

- Home: `packages/core/src/utils/paths.ts` `homedir()` returns `GEMINI_CLI_HOME` or `os.homedir()`; the global dir is `<home>/.gemini` (`config/storage.ts` `getGlobalGeminiDir`).
  - Exception: under macOS seatbelt (`SANDBOX=sandbox-exec`) the runtime dir is `~/.cache/.gemini` (`getGlobalRuntimeDir`).
- Layout: `<runtime>/tmp/<projectSlug>/chats/session-YYYY-MM-DDThh-mm-<sessionId[0..8]>.jsonl`. The stamp is UTC. On a collision the name becomes `-<n>-`. Source: `services/chatRecordingService.ts` ~L798-840.
  - The slug comes from the project basename (`config/projectRegistry.ts`).
  - Legacy dirs were named `sha256(projectRoot)` hex. They are migrated to slugs on startup (`storage.ts` `performMigration`).
- Format: JSONL, appended (`appendRecord`, `fs.appendFileSync`).
  - Line 1 is metadata: `{"sessionId","projectHash","startTime","lastUpdated","kind","directories"}`.
  - Then message records (`chatRecordingTypes.ts` `MessageRecord`).
  - Control lines: `{"$set":{…}}`, `{"$patch":{…}}`, `{"$rewindTo":"<id>"}`.
  - Rewind and repair paths rewrite the whole file atomically (`rewriteConversationFile`, temp file plus rename).
- Timestamp: message lines are built as `{id, timestamp, type, content, …}` (`newMessage`), so `"timestamp"` is the first timestamp on the line.
  - After every message the CLI appends `{"$set":{"lastUpdated":"…Z"}}`. That line has no `"timestamp"` key.
  - Tool calls are recorded by re-appending the message under the same id with the original `timestamp`, plus nested `toolCalls[].timestamp` and `thoughts[].timestamp`. A first-match scan sees only the message's start time.
  - Example:
  ```
  {"sessionId":"3f2a…","projectHash":"9c1e…","startTime":"2026-11-20T14:03:11.482Z","lastUpdated":"2026-11-20T14:03:11.482Z","kind":"main"}
  {"id":"a1b2…","timestamp":"2026-11-20T14:03:15.010Z","type":"user","content":[{"text":"fix the build"}]}
  {"$set":{"lastUpdated":"2026-11-20T14:03:15.011Z"}}
  ```
- Project: read `<runtime>/tmp/<slug>/.project_root`, a plain-text absolute path (`projectRegistry.ts` `PROJECT_ROOT_FILE`). `~/.gemini/projects.json` maps `{"projects":{"<abs path>":"<slug>"}}`. A legacy sha256 dir is irreversible without the path.
- Subagents: `kind:"subagent"` files live at `chats/<parentSessionId>/<childSessionId>.jsonl`, the same nested shape as Claude's `subagents/`.
- Gotchas:
  - Legacy `session-*.json` files from before the JSONL format are a single object, rewritten on every message. From memory they were pretty-printed with `JSON.stringify(…, null, 2)`, so the key would read `"timestamp": "` with a space. `parseLegacyContentFallback` still loads them. Unverified at this HEAD.
  - Getting tool-call activity needs `"lastUpdated":"` matches as well, not just `"timestamp":"`.

## opencode (sst/opencode, v2.x)

- Root: `packages/util/src/global-roots.ts` uses `XDG_DATA_HOME` or `~/.local/share` + `/opencode`, the same scheme on every OS (Windows resolves to `%USERPROFILE%\.local\share\opencode`).
  - DB file: `packages/cli/src/database-path.ts`. It is `OPENCODE_DB` if set, otherwise `opencode.db`. Non-standard release channels use `opencode-<channel>.db` unless `OPENCODE_DISABLE_CHANNEL_DB=1`.
- Format: a single SQLite DB in WAL mode (`core/src/database/database.ts`). Every session lives in it. There are no per-session files.
- Timestamp: `time_created` and `time_updated` INTEGER columns in epoch ms (`core/src/database/schema.sql.ts` `Timestamps`), set by `Date.now()`.
- v2 tables (`core/src/session/sql.ts`):
  - `session_v2(id, project_id, parent_id, directory, time_created, …)`
  - `session_message(id, session_id, seq, type, time_created, data JSON)`
  - `session_part(message_id, session_id, ordinal, time_created, data)`
- v1 tables (opencode 1.2–1.x): `session(id, project_id, parent_id, directory, …)`, `message(id, session_id, time_created, data)`, `part(…)`.
  - `core/src/database/v1-migration.bun.ts` copies v1 rows into v2 and **leaves the v1 rows intact**, so the same ids can appear in both. Dedupe by session id.
- Query:
  ```sql
  SELECT s.id, s.parent_id, s.directory, m.time_created
  FROM session_message m JOIN session_v2 s ON s.id = m.session_id;
  ```
- Project: `session_v2.directory` (absolute, `/`-separated even on Windows), or `project.worktree` via `project_id`.
- Subagents: the task tool creates child sessions with `parent_id` set. Walk to the root for grouping.
- Gotchas:
  - Open the DB read-only while opencode may be live. The `-wal` file must be readable, and an immutable or URI open would miss WAL contents.
  - Pre-1.2 opencode used JSON files under `storage/session|message|part/…`, with `time.created` in ms inside pretty JSON. That is from memory and long gone.

## Cursor CLI (`cursor-agent`): not feasible now

- Closed source. Forum reports put CLI chats in `~/.cursor/chats/` and ACP sessions in `~/.cursor/acp-sessions/<id>/store.db`; IDE transcripts are separate under `~/.cursor/projects/`.
- The store is reported as SQLite with content-addressed blobs. I found no documented per-message timestamp, and the format is undocumented and churning.
- Skip until someone has local data to reverse-engineer.
- Sources: https://forum.cursor.com/t/local-ide-agent-chats-and-the-agent-cli-still-use-separate-session-stores/165486 and https://forum.cursor.com/t/where-is-cursor-agent-text-output-history-stored/118639

## Amp: possible, low priority

- Threads are server-canonical. Third-party parsers read a local mirror at `~/.local/share/amp/threads/T-<uuid>.json`, one JSON file per thread, with the same path on all OSes.
- Fields: top-level `created` (epoch ms), `messages[].meta.sentAt` (epoch ms), and `env.initial.trees[0].uri` for the cwd. Source: https://docs.rs/crate/lore-cli/latest/source/src/capture/watchers/amp.rs
- The whole file is rewritten. Formatting and local completeness are unverified. The scan would need a `"sentAt":` key and an epoch-ms parser.

## Aider: not worth it

- No central store: the files are per repo (`aider/args.py` L272-275).
- `.aider.chat.history.md` has only `# aider chat started at %Y-%m-%d %H:%M:%S` (local, no TZ; `io.py` L335).
- `.aider.input.history` (prompt_toolkit) has `# <datetime.now()>` per user input.
- There are no assistant/tool timestamps, and discovery would need a list of repos.

## Recommendation

Support **Codex** and **Gemini CLI** first, then **opencode**. All three are open source and have stable, timestamped event records.

1. **Codex**: closest to Claude, almost free.
   - Walk `$CODEX_HOME/{sessions,archived_sessions}/**/rollout-*.jsonl[.zst]`.
   - Decompress `.zst` with the `zstd` crate (streaming decoder into the same chunk scanner), then run the existing `"timestamp":"` first-match-per-line scan unchanged.
   - Read line 1 with a tiny serde struct for `payload.{session_id, cwd}`. Use `session_id` as the timeline key so subagent files merge into the root, and `basename(cwd)` as the project.
2. **Gemini CLI**: the existing scanner plus one key.
   - Walk `<GEMINI_CLI_HOME|~>/.gemini/tmp/*/chats/` for `session-*.jsonl`, plus `<dir>/*.jsonl` for subagents keyed by the parent dir name.
   - Project name: read `../.project_root`.
   - Scan with two finders, `"timestamp":"` and `"lastUpdated":"`, first match per line, so the `$set` lines capture tool-call activity. Same ISO parser.
   - Optionally also accept `"timestamp": "` for legacy pretty `.json`.
3. **opencode**: this breaks the scan design, so add a small separate source.
   - Use `rusqlite` with `bundled`, open read-only, and run one `SELECT session_id, time_created` over `session_message` (v2) UNION the v1 `message` table where it exists, deduped by id.
   - Join to the session table for `directory` and `parent_id`. Timestamps are already epoch ms, so no parsing is needed.
   - Cost: a ~1.5 MB binary increase. Gate it behind a cargo feature if size matters.

Defer Amp (needs local data to confirm the mirror is complete) and skip Cursor CLI and Aider.
