# Maintainer state

## 2026-12-10 — Frontend refresh, region-frame linkage, UI issue fixes

- Branch: `feature/ui-refresh-region-frames`, worktree `ui-refresh`.
- Base: `origin/main` at the `#58` merge (`9cc1535`); no commits pushed to `main`.
- Coordinator task `task_23e2e105b03e` (dispatch `ctx_707e4d1171db`).

### Scope

- Visual refresh across the start screen, workspace shell, explorer, theory
  reader, source editor, connector rail, Agent panel, status bar, menus, and
  dialogs. Token and component changes, verified against before/after real
  window screenshots at 1440 and 960.
- Region-frame linkage: translucent tone frames around theory regions and their
  linked code ranges, corner resize with per-project persistence, hover pair
  highlighting, one-to-one connectors, stale links dashed, and one neutral
  aggregate marker with a target picker for offscreen mixed-tone links.
- Issue fixes in scope: #5 (code-selection menu side of the flow), #10 (aggregate
  notice color/targets), #52 (danger action styling and hit area), #42 (IME
  Enter in text inputs). #4 is covered by the refresh, frames, and connectors.
  #14 was already closed, and #48 is now fixed on `main` by #59; this branch
  merged that fix and dropped its own duplicate so the two cannot diverge.
- Registry contract unchanged: `theory/links.yaml` stays schema 3. Frame padding
  is view state under `heron.region-frames:<root>` in local storage.

### Verification

- `npm run typecheck`, unit tests, and production build from `frontend/`.
- Real Tauri/WebView2 scenario `tests/e2e/region-frames.mjs` at 1440×900 and
  960×760: frames, tint alpha, hover pairing, handle drag (544×35 → 570×49,
  stored `right: 40`/`bottom: 24`), reload restore, mixed-tone aggregate and
  picker relocation, stale dashed pair, no console errors. Run again after the
  `main` merge with the same result.
- Post-merge gates from `frontend/`: typecheck clean, Vitest 62 files / 426
  tests passed, Node tests 173 passed, production build succeeded.
- Issue evidence captured in the same window: #10 mixed marker/count/picker,
  #52 armed danger button colors and 28px height, #42 covered by regression
  tests on all four Enter paths. #48's merged scenario and unit tests come from
  `main`.
- Screenshots and JSON records live under the git-ignored `tmp/dev/` evidence
  directory; the PR description names the paths.

### Open items

- PR #64 is open against `main`; CI results and review state live on the PR.
  No Rust or backend files were changed, so the Rust gate was not rerun locally.
