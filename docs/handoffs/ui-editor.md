# ui-editor handoff

Baseline: `0dcee97` (worktree `feature/ui-editor`). This worktree owns the center source reading surface: editor, file tabs, and the source/theory split.

## What changed

- `frontend/src/panels/SourcePanel.vue`: path/status row, duplicate-name tab labels, narrow-mode tab fallback, split divider, theory association note, view persistence.
- `frontend/src/components/SourceEditor.vue`: one Monaco instance with one model and saved view state per open file; cursor/selection events now carry the project-relative path.
- `frontend/src/composables/useWorkspace.ts`: restores open tabs and the active file per project, persists tab changes, and ignores stale file reads when tabs switch quickly.
- `frontend/src/lib/editorLayout.ts`: split thresholds and ratio clamping (new).
- `frontend/src/lib/editorSession.ts`: per-project tab/view storage and validation (new).
- `frontend/src/lib/types.ts`: `CodeSelection` gained `path`.
- `frontend/tests/editorLayout.test.ts`: Node test for layout and storage validation (new).
- `docs/DESIGN.md`, `docs/PRODUCT.md`, `docs/architecture.md`: behavior notes.
- `references/final-*.png`: reference screenshots copied into this worktree.

No changes to `App.vue`, global layout, global CSS, routes, or dependency lock files.

## Contracts for integration

- `CodeSelection` is `{ path, startLine, endLine, text }`. The path is the project-relative source path; Agent code that only reads line/text is unaffected.
- Split layout: code ≥ 420px, theory ≥ 400px, 5px divider. Below 825px of center width the split degrades to `源码 / 数学原理` tabs. This is a center-local decision; the shell does not need to change.
- Storage keys are per project root:
  - `heron.editor.tabs.v1:<root>`: `{ openPaths, selectedPath }`
  - `heron.editor.view.v1:<root>`: `{ split, ratio }`
  - `heron.editor.views.v1:<root>`: validated Monaco view states for visited files.
- Project files remain read-only. There is no write command in this slice, so "unsaved" cannot occur; the UI labels **只读** and never fakes a save. If file editing is added later, put a dirty indicator in the same path row.
- The split theory pane always states **未建立理论映射** and names the manually opened document. It does not infer principles from source.

## Optional shell follow-up

At 1280px with both side panels visible, the center is about 688px, so split requests degrade to tabs. The fallback names the recovery ("收起左侧或 Agent 面板后可并排"). If the Shell later wants one-click recovery, expose a way for the center to collapse its side panels when a split is requested; the editor does not require it.

## Verification

Run from `frontend/`:

```text
node --test tests/editorLayout.test.ts   # 10 passed
npm run typecheck
npm run build
```

Real Tauri WebView2 window, DDPM example and a generated fixture:

- Single pane: 1280×800, 980×800, 1920×1080; multi-tab, duplicate-name labels, selection, scroll, tab switch restore.
- Split: 1280×800 with both sidebars (narrow tabs), 1280×800 after hiding Agent (side-by-side), divider drag, 980×800, 1920×1080.
- Close/reopen: closing the active tab and reopening the same file restores its cursor/selection and does not duplicate the tab.
- Reopen after window close: tabs, split, active file, and scroll restored.
- Large file: 1,841,456-byte / 61,505-line Python file rendered in about 205ms; `Ctrl+End` reached line 61,505.
- Failure: a 2,471,846-byte file shows the real backend error ("文件超过 2 MiB，暂不在阅读器中打开") with retry.
- Formula: theory pane at its 400px minimum keeps paragraphs readable and gives the over-wide matrix its own horizontal scrollbar.

Known limitation outside this ownership: when a read fails, the existing Agent context chip still shows the selected path because `useAgentSession` falls back to `selectedPath`. The editor itself shows the real error and no content; Agent integration should treat missing file content as unavailable.

Result screenshots are in `.impeccable/review/` (ignored by Git).
