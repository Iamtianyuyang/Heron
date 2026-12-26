# Code memory

> 注：本文中部分路径指向 2026-12-25 已删除的 legacy 目录（frontend/、src-tauri/、tests/、tmp/），仅作历史记录，已改为路径文本。

> **Migration status (2026-12-17):** The native Rust service now lives in [`crates/heron-app/src/code_memory.rs`](../../crates/heron-app/src/code_memory.rs) and exports `prepare`, `refresh`, `outline`, `locate`, and `stop`. `heron-gpui` starts it in the background after project load and stops it on reset/close. The native shell uses `CodeMemory::outline` for the 文件/代码结构 sidebar and current-file `Ctrl+T` symbol search, and `CodeMemory::locate` for the algorithm-detail candidate list, with local fallback and stale-response rejection. AI alignment hint injection is not yet wired into GPUI; the Tauri/Vue paths below document the legacy baseline where they still differ.

## Responsibilities

Integrate the local [codebase-memory-mcp](https://github.com/DeusData/codebase-memory-mcp) MCP server as the default provider for two desktop capabilities:

- the **代码结构** (`Ctrl+T`) declaration outline of the open source file, including C, C++, CUDA and other languages the local line parser does not cover;
- AI-facing code location lookup for **找实现**, **全部找实现**, and the code-position hints attached to AI alignment drafts.

Heron does not parse, store or modify project source for this integration. The external native tool owns indexing, syntax analysis and graph queries; Heron manages one MCP stdio session, reuses or starts an index, maps results into its own views, and falls back to the existing local outline and Python candidate engine when the tool is missing or unavailable.

## Boundaries

- The tool is discovered from `HERON_CODE_MEMORY_BIN` (an explicit executable path), `PATH`, `~/.local/bin`, or the vendor's Windows install location `${LOCALAPPDATA}/Programs/codebase-memory-mcp/`. Heron does not download, install, update or configure it. A missing binary is reported as unavailable and the local parsers remain active.
- `HERON_CODE_MEMORY_CACHE_DIR`, when set, is passed as `CBM_CACHE_DIR` to the MCP child. It is intended for isolated testing and must point to a private directory accepted by codebase-memory-mcp; production runs inherit the user's normal cache.
- The project index covers the open project root with mode `fast` (structural graph, outlines, BM25 and literal code search without semantic embeddings or documentation-candidate scoring). Existing indexes for the same root are reused; a deterministic `heron-<root hash>` name is used only when no index exists. The external tool's `.gitignore` and skip rules still apply, so an excluded or unscoped file falls back to the local outline instead of pretending to be parsed.
- Index freshness is checked per requested file through `check_index_coverage`; changed or new metadata triggers one asynchronous refresh before the outline is read. Saving through Heron also dispatches `heron:source-written`, which starts a background refresh and refetches an open outline. Unsaved editor text never reaches the external index: the UI switches to the live local outline while the buffer differs from the indexed content.
- AI location lookup is read-only and advisory. It queries the structural graph with BM25 and searches indexed code for selected literal identifiers, filters results to the project's configured `code_roots`, skips tests and documentation labels, and returns ranked locations. The UI still asks the user to confirm a candidate and opens the real file; AI drafts remain drafts.
- Heron does not inject MCP configuration into the user's coding-agent runtimes. Instead, location hints derived from the tool are added to the alignment prompt as data, explicitly requiring the agent to verify files and line numbers. Agent tools, permissions and credentials remain the runtime's responsibility.
- The MCP child process is spawned directly without a shell, with its working directory set to the project root, stderr discarded, and stdout reserved for newline-delimited JSON-RPC. Messages are bounded to 8 MiB and each request has a deadline. A protocol or transport failure drops and restarts the session; the session and its temporary daemon connection are stopped when the project closes, switches, or Heron exits.
- The integration does not expose write tools (`manage_adr`, trace ingestion) to the desktop and never passes user-selected editor text to `index_repository`.

## Source of truth

- Native Rust service, candidate helpers and GPUI callers: [`crates/heron-app/src/code_memory.rs`](../../crates/heron-app/src/code_memory.rs) (`prepare`, `refresh`, `outline`, `locate`, `stop`), [`crates/heron-app/src/algorithms.rs`](../../crates/heron-app/src/algorithms.rs) (`suggest_index_candidates`, `memory_candidates`, `merge_code_candidates`), [`crates/heron-gpui/src/app.rs`](../../crates/heron-gpui/src/app.rs), [`crates/heron-gpui/src/app/code_outline.rs`](../../crates/heron-gpui/src/app/code_outline.rs), [`crates/heron-gpui/src/app/algorithms.rs`](../../crates/heron-gpui/src/app/algorithms.rs) and [`crates/heron-gpui/src/app/tests.rs`](../../crates/heron-gpui/src/app/tests.rs).
- MCP discovery, lifecycle, index reuse/refresh, outline mapping and location ranking: [`crates/heron-app/src/code_memory.rs`](../../crates/heron-app/src/code_memory.rs).
- Desktop adapters and DTOs: the Rust service in `heron-app`, called by the GPUI shell. The Tauri command module, `lib.rs` registration, generated `bindings.ts` and `tauriBridge.ts` that used to front it were removed with the legacy desktop.
- Lifecycle ownership: the `heron-app` session stops `code_memory` on `open_project` (project switch) and `release_project` (close/exit); the legacy `AppState` field that held it is gone.
- Legacy shared outline state, local fallback and provider labels: `useCodeOutline.ts`（`../../frontend/src/composables/useCodeOutline.ts`）, `codeSymbols.ts`（`../../frontend/src/lib/codeSymbols.ts`）.
- Legacy code structure and symbol search UI: `CodeOutline.vue`（`../../frontend/src/features/explorer/CodeOutline.vue`） and `GlobalSearch.vue`（`../../frontend/src/components/GlobalSearch.vue`）.
- Legacy candidate normalization/merging: `candidates.ts`（`../../frontend/src/features/algorithms/candidates.ts`）; AI alignment prompt hints: `agentDrafts.ts`（`../../frontend/src/lib/agentDrafts.ts`）; callers: `TheoryPanel.vue`（`../../frontend/src/panels/TheoryPanel.vue`）; project-open warm-up and save refresh: `ReadingDesk.vue`（`../../frontend/src/components/ReadingDesk.vue`）.

## Native GPUI path

- On project open, `HeronApp` calls `CodeMemory::prepare` in the background and stops the session on project reset/close. Opening or saving a clean source file calls `CodeMemory::outline` off the UI thread. The service validates the relative path, checks `check_index_coverage` for that file, refreshes once when metadata changed or a new tracked file appeared, and pages `get_file_outline` up to 3,000 declarations.
- The 文件/代码结构 sidebar switch opens [`code_outline.rs`](../../crates/heron-gpui/src/app/code_outline.rs). `CodeMemory::outline` results render first with provider copy `结构来自 codebase-memory-mcp`; while loading, when the binary is missing or errors, or when an empty remote result belongs to a locally parseable or unsupported file, the UI shows the local `heron-index` declarations with `本地解析` copy. The list supports indentation, filtering, current-line highlighting, click-to-jump and the 3,000-row truncation note.
- Unsaved editor buffers never call the remote outline: edits switch immediately to a live local parse, and saving reloads the clean file through `CodeMemory::outline`. Generation, request, path, dirty and stale tickets reject late responses after a file switch, project reset, edit or newer request.
- `Ctrl+T` searches only the open source file and reuses that effective outline, so remote declarations work for C/C++/CUDA when indexed while Python, TypeScript/JavaScript, Rust and Go fall back locally. An unindexed C/C++/CUDA file with no remote outline reports no symbols instead of showing stale local results.

## Legacy runtime path

1. Opening a project fires `code_memory_prepare` in the background. It discovers the binary, starts one MCP stdio session in the project root, performs `initialize`, lists indexed projects and either remembers the index whose `root_path` matches the project or starts `index_repository(..., mode: "fast", async: true)`. It returns immediately with `indexing: true` and never blocks project opening.
2. `code_memory_outline(path)` decodes the web path and rejects non-relative, hidden or escaping paths. It resolves or waits for the project index, checks coverage for that one file, refreshes once when metadata changed or a new tracked file appeared, then pages through `get_file_outline` (200 rows per page, capped at 3,000 declarations).
3. Outline rows are converted to Heron symbol kinds (`class`, `function`, `method`, `struct`, `interface`, `trait`, `enum`, `type`, `constant`, `variable`, `macro`), with depth and parent derived from source-order line containment. The current source line supplies the tooltip detail. The frontend renders the remote outline first; while loading, when the tool is unavailable, when the file is outside the index, or when the buffer has unsaved edits, it shows the local parser result (Python, TypeScript/JavaScript, Rust, Go).
4. `code_memory_locate(query, limit)` extracts up to two code-like literal terms and runs `search_graph(query)` plus `search_code(pattern)` against the project index. Results are restricted to `code_roots`, skip tests and documentation labels, merge duplicate ranges with combined reasons, and preserve graph ranking ahead of literal matches. Frontend `findCandidates` merges these candidates before local Python candidates; `suggestAllLinks` uses the same source per region.
5. AI alignment requests (`问 AI` and `AI 全部找实现`) fetch up to four locations from `code_memory_locate` and append them to `buildAlignmentRequest` as sanitized, length-bounded data lines; the parser contract and user confirmation path are unchanged.
6. Closing or switching the project, or exiting the app, stops the session without waiting for an in-flight MCP response or initialization handshake: it advances the session generation, closes stdin, waits briefly, then kills the child if needed, and clears the session cache. The next project opens a fresh session.

## State and contracts

- Legacy IPC `CodeMemoryStatusView`: `available`, `binary`, `version`, `indexed`, `indexing`, `project`, `error` (nullable fields for unset values). Native `CodeMemory::prepare` returns `Status` and never waits for the index; `refresh` always starts an asynchronous refresh for the current or deterministic project name.
- Legacy IPC `CodeMemoryOutlineView` / native `Outline`: `symbols[]` with `name`, `kind`, `line`, `end_line`, `depth`, nullable `parent`, and `truncated`. Line ranges are 1-based inclusive source lines from the external index.
- Legacy IPC `CodeLocationView` / native `CodeLocation`: encoded project-relative `path`, `start_line`, `end_line`, `symbol`, `kind`, `reason`, `score`. Scores order graph matches before literal matches; callers still verify against the file.
- The session is process-local and protected by a mutex; each MCP request is bounded and stop/close cancels the active child outside that mutex so an in-flight request or initialization cannot block the window. Index waits are bounded at 120 seconds and return a retryable error; the background job may continue in the external daemon.
- Session state is not persisted in project files or `config.json`. External codebase-memory-mcp indexes live in the tool's own cache directory.
- The local parser, candidate engine, MCP server [`docs/mcp.md`](../mcp.md), and project file contracts are unchanged.

## Failure behavior

- Binary missing or not executable: `prepare` reports `available: false` with a Chinese recovery hint naming `HERON_CODE_MEMORY_BIN`; outline and locate fail and callers use local results. GPUI shows `本地解析 · 项目索引不可用` with the provider and diagnostic on hover.
- MCP process timeout, early exit, malformed or oversized output, or JSON-RPC error: the session is dropped, the command fails, and the UI keeps the local outline/candidates. The next request starts a fresh session; GPUI labels the fallback `本地解析 · codebase-memory-mcp 暂不可用`.
- Index job failed or cancelled: the failure text is returned; an existing published index may still serve until refreshed. Excluded, missing and hidden files are not reindexed repeatedly.
- Coverage or outline from an unsupported/empty file: an empty remote outline falls back to local declarations when the local parser finds any; non-source files keep the existing unsupported-type empty state. For C/C++/CUDA with no remote outline, the empty state explains that codebase-memory-mcp covers those languages and how the local fallback differs.
- Project not found in the external store (for example after external deletion): the cached name is forgotten, the session is restarted, and the project is indexed once more.

## Verification

- Native Rust: the `app.code-memory` parity component runs `cargo test -p heron-app --lib code_memory --offline` (30 tests, including prompt stop during a delayed request and during initialization) and `cargo test -p heron-app --test code_memory --offline` (2 tests), requiring at least 31 passing tests. The `heron-gpui` headless suite (106 tests) covers remote `CodeMemory::outline` for nested CUDA declarations, click-to-jump, filtering, current-line highlight, remote-empty fallback rules, live local parsing for unsaved edits with remote refresh after save, rejection of stale generation/request/path/dirty/stale results, late responses after file switch/project reset, 3,000-row local truncation, outline layout at 1440×900 and 960×640, current-file-only `Ctrl+T` symbol search, and algorithm-detail candidate lookup, source labels, local fallback and stale-result rejection. AI alignment hint injection is not yet wired into GPUI.
- Real-window GPUI evidence: `run-gpui-desktop.mjs` opens `code/ddpm.py` through `Ctrl+P`, runs `Ctrl+T` for `cosine_schedule`, and verifies navigation to `code/ddpm.py:52` with SQLite reading-state persistence; `run-gpui-algorithms.mjs` verifies the source outline requests (`check_index_coverage` and `get_file_outline` for `code/ddpm.py`) against the injected stdio MCP fixture. Both reports require fresh source/binary fingerprints.
- `cargo test -p heron-desktop code_memory` covers binary discovery paths, line-range/label parsing, nesting and same-line sibling depth/parent rules, code-root filtering, test/documentation filtering, result deduplication, literal term extraction, manifest `code_roots`, Windows verbatim paths, MCP stdio initialization and tool calls against a local fake server, asynchronous index polling, stale/new/excluded/missing path handling, existing-index reuse, refresh, tool-error recovery, process stop/restart and cleanup, and missing-binary fallback. The fake server is a temporary Node script; the test reports a documented skip only when Node is unavailable.
- Legacy frontend tests: `codeSymbols.spec.ts` (remote outline conversion and language labels), `candidates.spec.ts` (external candidate normalization/merge), `agentDrafts.spec.ts` (sanitized location hints), `CodeOutline.memory.spec.ts` (external outline render, fallback, late-response race, unsaved draft local fallback), and `GlobalSearch.symbols.spec.ts` (Ctrl+T C/C++ symbol search).
- The legacy Windows scenario `tests/e2e/code-memory.mjs`（`../../tests/e2e/code-memory.mjs`） opens a disposable project in the real desktop window. On 2026-12-15 it was run against the isolated FlashAttention project copy with `codebase-memory-mcp` 0.12.1: the Python `mha.py` outline listed 28 declarations from `结构来自 codebase-memory-mcp`, the C++ header `flash_fwd_kernel.h` listed six including `compute_attn_1rowblock`, `Ctrl+T` located `FlashSelfAttention.forward` and `compute_attn_1rowblock`, 找实现 returned `codebase-memory-mcp` candidates with `mha.py` and C++ paths, a disk edit to `mha.py` refreshed the outline with the new function, and a normal window close left no Heron or `codebase-memory-mcp` process running. A fallback run with an invalid `HERON_CODE_MEMORY_BIN` showed `本地解析 · codebase-memory-mcp 暂不可用` with local Python rows and the C/C++/CUDA explanation; both runs had zero browser console errors.

## Related

- [Indexing](indexing.md)
- [Theory and code binding](theory-code.md)
- `Agent`（`agent.md`）
- [Workspace project](project.md)
