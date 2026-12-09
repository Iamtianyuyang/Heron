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
- Issue fixes in scope: #5 (selection context menu), #10 (aggregate notice
  color/targets), #48 (conflict notice placement and focus), #52 (danger action
  styling and hit area), #42 (IME Enter in text inputs). #4 and #14 were
  verified as already addressed on this base.
- Registry contract unchanged: `theory/links.yaml` stays schema 3. Frame padding
  is view state under `heron.region-frames:<root>` in local storage.

### Verification

- `npm run typecheck`, unit tests, and production build from `frontend/`.
- Real Tauri/WebView2 scenario `tests/e2e/region-frames.mjs` at 1440×900 and
  960×760: frames, tint alpha, hover pairing, handle drag (544×35 → 570×49,
  stored `right: 40`/`bottom: 24`), reload restore, mixed-tone aggregate and
  picker relocation, stale dashed pair, no console errors.
- Issue evidence captured in the same window: #10 mixed marker/count/picker,
  #48 conflict notice sticky above the header with focus, #52 armed danger
  button colors and 28px height, #42 covered by regression tests on all four
  Enter paths.
- Screenshots and JSON records live under the git-ignored `tmp/dev/` evidence
  directory; the PR description names the paths.

### Open items

- Awaiting CI on the PR and a maintainer review. No Rust or backend files were
  changed, so the Rust gate was not rerun locally.
