# UI integration report

Date: 2026-11-17. Baseline: `0dcee97` (`main`).

## What was integrated

The eight UI worktrees existed with completed but uncommitted work. Each branch
was committed, then merged into `main` in the required order:

| Slice | Branch commit | Merge |
| --- | --- | --- |
| Shell | `851145c` | `9926825` |
| Explorer | `d6e856e` | `09c7457` |
| Editor | `a5f2b3f` | `d98b9a8` |
| Docs | `09f98ed` | `d13881d` |
| Algorithms | `00f6e67` | `6e133c2` |
| Experiments | `a6d5388` | `309ac7c` |
| Output | `0531be9` | `e32d865` |
| Agent | `9ad4013` | `99adf6d` |

Reference screenshots (`references/`) and worktree-only scratch tooling were
not committed.

## Conflicts and integration fixes

- **Docs vs Agent renderer:** `frontend/src/lib/markdown.ts` conflicted. The docs
  renderer is the base; the agent instance was added as
  `createMarkdown(false, breaks = true)` and `renderAgentMarkdown`. The merge
  commit briefly contained conflict markers; `26544aa` replaced the file from
  the first parent and re-applied the agent line-break renderer.
- **Test scripts:** the shell added Vitest while docs/algorithms added Node test
  scripts. The final script runs both:
  `vitest run && node --test --import ./tests/register-loader.mjs "tests/**/*.test.mjs" "tests/**/*.test.ts"`.
- **Docs:** `docs/DESIGN.md` and `docs/architecture.md` were merged to keep the
  editor, docs, algorithms, output, and Agent behavior in one description.
- **Dependencies:** no new runtime dependency. `vitest`, `jsdom`, and
  `@vue/test-utils` came from `feature/ui-shell` and are already in the lock
  file. CI now runs `npm test`.

## Cross-slice wiring

- **Agent runtime regression:** the Vue rebuild forced every conversation
  through `run_project_agent_acp`. The bridge now calls `run_project_agent`, so
  the saved runtime (`acp`, `codex`, `codex-app-server`, `claude`, `opencode`,
  `kimi`, `pi`) is honored. `AppSettings` exposes `agentRuntime`, and the
  settings dialog selects a runtime and saves it through
  `update_agent_runtime`.
- **Shared algorithm index:** one `useAlgorithmIndex` instance is provided by
  `WorkspaceView`; the centre algorithm surface and the left algorithm tab use
  the same index instead of parsing `code/` twice. The left tab now lists real
  indexed modules and opens the typed algorithm selection.
- **Experiment output:** `OutputPanel` mirrors `experimentFeed` into the shared
  output store through `experimentFeedBridge.ts`, so the output tabs and the
  status bar show the active project run. The feed is only accepted for the
  current project root.
- **Agent width:** the right panel range is now 320–420px (was 340–380px) and
  was verified at 320px without horizontal overflow.
- **Shell:** recent projects are compared with normalized separators, the
  current project and duplicate entries are removed, and the navigation and
  Agent toggles show text labels below 1100px so the 980px collapsed state has
  an obvious recovery path.
- **Output/status:** the legacy `.output-drawer*`, `.terminal-*`,
  `.experiment-mode*`, and `.quiet-button` rules were removed; the panel uses
  the `out-*` rules and per-project preferences.

## Verification

- `npm run typecheck` — passed.
- `npm run build` — passed (pre-existing Monaco chunk-size warning only).
- `npm test` — 10 Vitest + 96 Node tests passed. New coverage:
  `experimentFeedBridge.test.ts` and separator-normalized recent projects.
- `cargo test -p heron-agent -p heron-desktop` — 23 + 26 tests passed.
- Real Tauri debug window, isolated `HERON_DATA_DIR`, Vite on port 1420,
  WebView2 remote debugging:
  - Opened the DDPM example from the real recent-project list and read source,
    split theory, algorithm index/detail, experiments, docs, search, and output.
  - Switched to a second copy of the project: source, layout, output
    preferences, and Agent history stayed per project; the switcher excluded
    the current and duplicate paths.
  - 980px: both side docks auto-collapse; the top bar shows **导航** and
    **Agent** labels. 1280px: the source/theory split degrades to
    **源码 / 数学原理** tabs because the 688px centre cannot hold 420px + 400px;
    the theory tab shows all four display formulas without clipping. 1440px:
    split is 443px code / 400px theory with side docks open. 1920px: docs are
    capped at 800px; the panel widths stay at 232/360.
  - Output: blocked state names the missing executor; height adjusts from the
    keyboard (180 → 196px). A test-only feed injection verified running and
    succeeded states, log levels/sources, tab counts, artifacts, and the status
    bar label.
  - Agent: context chips exposed the project root, `code/ddpm.py`, `L1`, and
    `theory/ddpm.md`; a real Codex native session replied
    `HERON-E2E-OK` with status **已连接**; the panel was hidden, restored, and
    resized to 320px with the conversation intact.
  - Console audit across the navigation sweep: 0 errors or warnings.

## Blockers and known gaps

- **Project experiment runs:** the project-scoped run backend commands listed in
  `docs/ui-experiments-handoff.md` do not exist. The experiments page and output
  panel correctly stay blocked; no real experiment was executed through the UI.
  The output feed was exercised with a clearly test-only injection.
- **Permission approval:** the real integration run used the Codex native
  runtime, which follows its own sandbox and does not raise ACP permission
  requests. The permission card is covered by the Agent tests and the earlier
  Kimi ACP verification; it was not triggered in this run.
- **Agent tool details:** the backend still forwards only generic tool notices;
  parameters, outputs, and error slots remain labeled as not provided.
- **Apply/report/commit:** the diff review stays read-only; the action is
  disabled.
- **Reference screenshots:** `final-*.png` from the prompt bundle were not
  present on this machine; the captures in
  `.impeccable/review/ui-integration/` are real window results, and
  `61-output-succeeded.png` is labeled test-only output.
