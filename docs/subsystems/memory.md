# Memory

> Status: service integration and read-only project browsing implemented. Heron
> detects the Engram binary, reports the local daemon and the Pi package, starts,
> stops, and installs the Pi package from the Coding Agent settings, and lists or
> searches the current project's memories through Engram's local HTTP API.

## Responsibilities

Provide cross-agent long-term memory for coding agents running inside an open Heron
project, so the user does not have to re-explain project decisions after switching
agents or restarting the app. Engram owns capture, storage, retrieval, and injection;
Heron owns the project session, the transcript, and Pi process continuity.

## Decision

Use [Engram](https://github.com/Gentleman-Programming/engram) (MIT, v3.7.x) as the
memory engine instead of a purpose-built layer or a heavier framework.

- Engram is one Go binary (about 8.5 MB) with SQLite + FTS5, a local HTTP API, and an
  official Pi package (`gentle-engram`). It ships Windows amd64/arm64 builds and needs
  no Python, Bun, Docker, or vector database.
- Its per-repository memory is shared by every wired agent (Pi, Claude Code, Codex,
  Kimi, Cursor, and others), which is the cross-agent requirement.
- The rejected alternatives: Hindsight has stronger automatic semantic memory but
  needs a Python daemon, uv, embedded PostgreSQL, and an LLM for extraction;
  claude-mem's Pi automatic capture is source-verified only for Pi 1.0.2/1.0.4 while
  this machine runs Pi 1.6.1; Basic Memory is AGPL-3.0 and Serena is GPL-3.0, and
  Heron declares no license today.

## Boundaries

- Engram memory is not project data. Its SQLite database lives in `~/.engram`
  (`ENGRAM_DATA_DIR` overrides it); project files remain the source of truth for
  theory, code, experiments, and research notes.
- Heron does not implement its own fact extraction, does not maintain a second
  `memory.md`, and does not inject a second memory message. The Pi package injects
  the Memory Protocol at `before_agent_start` and captures prompts and session events.
- Pi conversation continuity is a separate concern: the Pi RPC session and its
  project-owned session files under `.heron/agent/pi/` keep the current conversation;
  Engram keeps long-term, cross-session memory.
- Enabling memory writes outside the project: the Pi package is installed into
  Pi's settings and skills directory (`~/.pi/agent` by default). Heron must present
  this as an explicit user action, never as a silent side effect of opening a project.
- Engram memory is curated, not a transcript sink: the agent saves decisions and
  session summaries and searches before repeating work. Retrieval is lexical
  (SQLite FTS5); it is not semantic embedding search or a knowledge graph.
- Engram Cloud is not used by default. The local SQLite database is authoritative;
  Git Sync and Cloud are optional, user-configured features.

## Runtime path (planned)

1. Detect the `engram` executable and a local server. `engram serve [port]` listens on
   `127.0.0.1:7437` by default; `GET /health` reports local service health. The shared
   daemon is managed with `engram run -d`, `engram ps`, `engram stop`, and diagnosed
   with `engram doctor`.
2. Install the Pi integration with `engram setup pi`, which pins
   `npm:gentle-engram@0.8.0` in Pi's settings and adds the companion skill. Pi loads
   the extension in print, json, and rpc modes; it injects the Memory Protocol,
   registers the native `mem_*` tools, captures the conversation, and recovers after
   compaction. Pi 0.99+ has built-in MCP, but Pi uses the native tools instead of an
   Engram MCP entry.
3. Project resolution follows Engram's order: explicit project, then
   `ENGRAM_PROJECT`, then working-directory detection. Heron already starts every
   agent session with the project root as the working directory, so the open project
   maps to the Engram project without a separate identifier.
4. Heron surfaces memory status through `memory_status` and offers explicit
   `memory_start`, `memory_stop`, and `memory_install_pi` commands. The Coding Agent
   settings show the binary path and version, daemon state and port, and the Pi
   package spec. Starting and stopping affect the shared local daemon. Every Engram
   subprocess runs with `ENGRAM_NO_UPDATE_CHECK=1` so a network update check cannot
   delay or fail a local operation. Every CLI call is also bounded: status reads
   (`--version`, `ps`) wait at most 10 seconds, start and stop at most 30 seconds, and
   `setup pi` at most 120 seconds; a timeout terminates the direct child and reports
   `命令等待超时（N 秒），已终止进程`. Captured stdout and stderr are each capped at
   8 MiB; a larger capture fails with `命令输出超过上限（8 MiB），已拒绝读取` instead
   of being read into memory.
5. The memory section lists recent observations and searches them. Heron resolves
   the project name with `GET /project/current?cwd=<project root>`, then reads
   `GET /observations/recent` or `GET /search`; observations show title, type,
   timestamp, and content. The browser is read-only: Heron does not create, edit,
   pin, or delete memories, and capture/injection remain the Pi package's
   responsibility.

## State and contracts

- Heron stores no memory content and no Engram settings yet. The status view reports
  the detected binary, version, daemon state and port, and the package spec read from
  Pi's `settings.json`; nothing is cached across calls.
- Engram's SQLite schema and HTTP API are Engram's contract. Heron must not open or
  write `engram.db` directly and must not depend on table names.
- The memory identity is the Engram project resolved from the project root; switching
  Heron projects must not merge memories, and renaming a project must follow Engram's
  explicit `engram init` guidance rather than silently rewriting history.
- When Engram is unavailable, Pi still runs normally. Memory tools fail honestly and
  the UI reports memory as unavailable; no mock memory is shown.
- The settings browser keeps list states distinct: a project with no saved memory, a
  query with no match, and a failed request each show their own message, and the list
  is cleared before a request so stale rows never sit under a new query. Only the
  latest request may update the list; an older response that resolves later is
  discarded.

## Failure behavior

- Missing binary, stopped server, or missing Pi package disables memory for the
  session with an actionable status; it does not block the Agent panel or a turn.
- An Engram HTTP response is capped at 8 MiB (`RESPONSE_LIMIT`), headers and body
  together, and read through a `take` of the cap plus one byte before any parsing.
  A longer response fails with `Engram 响应超过 8 MiB 限制`. The read timeout bounds
  how long a loopback response may take; this byte cap bounds how much memory it may
  force, and because it applies to the encoded stream of a chunked response, chunked
  decoding cannot amplify it. A non-200 response is shown as
  `Engram 返回 HTTP <status>: <text>`, with the body text clipped to its first 2,000
  characters plus `…`, and malformed chunk framing fails with an error instead of
  aborting the command.
- A background capture failure is reported by the Pi package as a warning and does not
  interrupt the agent. Heron must not present a failed capture as saved memory.
- Heron does not auto-restart a shared Engram server: one daemon can serve other
  agents, and stopping or restarting it is an explicit user action.
- A version mismatch between the binary, the server, and the Pi package is surfaced
  with `engram doctor` guidance; Heron does not silently upgrade any of them.

## Capture bounds and child lifetime

- Every CLI call captures stdout and stderr into a fresh pair of randomly named
  temporary files created for that call. The child writes and the parent reads
  through independently opened handles, so the parent's read cannot move a
  descendant's cursor. Both files are deleted on drop when the call returns; on
  Windows a descendant that still holds an inherited handle defers the actual
  removal until that handle closes.
- Each stream is capped at 8 MiB (`CAPTURE_LIMIT`). The reader snapshots the
  capture file's length once and reads at most the cap plus one byte, so a
  descendant that keeps writing cannot extend the read and the allocation never
  follows the file's full length. A capture over the cap fails with
  `命令输出超过上限（8 MiB），已拒绝读取` (I/O error kind `InvalidData`).
  `engram --version` and `engram ps` print a few KiB, `engram setup pi` npm logs
  stay well under the cap, and 8 MiB matches the network sidecar's response-body
  cap.
- On a timeout the helper kills and reaps only the direct child and reports
  `命令等待超时（N 秒），已终止进程`. Only the direct child is killed on purpose:
  `engram run -d` daemonizes, so a descendant can be the shared memory service
  itself, and a status read must not stop memory for every wired agent. The call
  never waits for inherited handles to close, so a descendant that keeps the
  capture handles open cannot delay the return.
- Status keeps the two failures distinct: a timeout reads
  `engram ps 执行失败: 命令等待超时（10 秒），已终止进程`, and a non-zero exit reads
  `engram ps 执行失败: 命令以退出码 N 结束`, with a bounded stderr tail (last 2000
  characters) appended when present. The `engram ps 执行失败` prefix is preserved
  for the settings UI, which renders `error` as-is.
- Diagnostic text that reaches the UI is clipped to its trimmed last 2000
  characters (`DISPLAY_TAIL`) and prefixed with `…` when anything was removed.
  Every user-visible capture message is bounded: `status.version`, `start` and
  `stop` failure stderr, `command_text`'s non-zero-exit stderr and its
  empty-stdout stderr fallback, and `install_pi`'s failure stderr and returned
  stdout/stderr. Successful stdout stays unclipped inside `command_text` so
  `parse_ps` reads the full `ps` listing; the `--version` sink clips it just
  before it becomes `status.version`. A large capture therefore cannot be
  serialized through Tauri IPC into the settings dialog.
- Repeated `status` polling does not accumulate Heron-side state: each call uses
  its own capture files, reads through handles it drops on return, and retains no
  process handle. `repeated_capture_calls_do_not_accumulate_processes` runs five
  captures whose descendants keep the output handles open, asserts every call
  returns within its five-second bound, then kills its own fixture descendants and
  asserts no helper or descendant process is left.

## Verification

Manual spike on 2026-11-28 (Linux, Pi 1.6.1, `engram` 3.7.2,
`gentle-engram@0.8.0`):

- `engram doctor` returned 10 ok checks; `engram run -d` served
  `127.0.0.1:7437`, and `engram save` / `engram search` round-tripped a memory.
- In a real Pi session, the extension called `mem_current_project`, `mem_save`, and
  `mem_search`; a new Pi process in the same project recalled the saved decision.
- Inside the Heron desktop window with a real Pi turn, the tool card showed the real
  `bash` arguments and output. After `清空对话` deleted `.heron/agent/pi`, a new Pi
  session still quoted both stored memories, proving long-term memory is independent
  of Pi's session file.
- The reply also separated the current project's memory from the `engram-spike`
  project, confirming project-scoped recall.

- After the backend integration, the Coding Agent settings in the running desktop
  window showed Engram 3.7.2, the daemon on port 7437, and `npm:gentle-engram@0.8.0`.
  `停止记忆服务` stopped the daemon and the row changed to `未运行`; `启动记忆服务`
  started it again and the row returned to `已运行 · 端口 7437` with
  `记忆服务已启动。`.
- The browser read the isolated spike store on port 7438: it showed
  `项目：project`, the `Spike decision` observation with its type and timestamp,
  expanded its content, and search for `SQLite` kept the matching item.

Still open: Windows verification with the released `engram.exe`; a second wired agent
(for example Kimi via `engram setup kimi`); memory editing, pinning, or deletion;
uninstall and repair actions; per-project enable/disable; and a `probe_agent` path
that does not create a Pi session.

## Open questions

- Bundle `engram.exe` as a Tauri sidecar, or require a user install and only detect it.
- Read or edit memory through Engram's HTTP API in Heron, or keep Heron to status and
  setup only.
- Whether to export or Git-sync memory with the project, and whether `.heron/` should
  also hold a portable memory export.
- Whether the first implementation enables only Pi or also the other wired agents.

## References

- [Engram repository](https://github.com/Gentleman-Programming/engram) and
  [DOCS.md](https://github.com/Gentleman-Programming/engram/blob/main/DOCS.md).
- [Pi package](https://github.com/Gentleman-Programming/engram/tree/main/plugin/pi)
  and [agent setup](https://github.com/Gentleman-Programming/engram/blob/main/docs/AGENT-SETUP.md).
- `Agent`（`agent.md`） for the Pi session and RPC work.
