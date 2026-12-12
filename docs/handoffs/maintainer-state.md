# Maintainer state

## 2026-12-12 — README refresh (docs/readme-refresh)

- Branch: `docs/readme-refresh`, based on latest `origin/main` (`f3d661f` after
  the #186 merge). Coordinator task `task_fd67bcbf37a9` (dispatch
  `ctx_7bf22bf2ad5f`). Owner feedback: the README was outdated.
- Rewrote the root `README.md` only (plus this record) against current sources:
  `package.json` / `frontend/package.json` scripts and `engines`
  (`^24.15.0 || >=26.0.0`), `rust-toolchain.toml` (1.100.1), CI pins in
  `.github/workflows/ci.yml`, `docs/DESIGN.md`, `docs/PRODUCT.md`,
  `docs/architecture.md`, and `docs/subsystems/` (theory-code, agent, memory,
  project-runs). Kept the existing Chinese body, since project documentation is
  English except interface/README copy that the product ships in Chinese; the
  prior README was already Chinese.
- Corrections: split defaults are 50/50 per mode (fresh/reset), not 55/45 as the
  old text claimed; dropped unverifiable local-installer claims (`dist/` is
  git-ignored) and the 0.0.63/0.0.64 verification log; described the merged
  region-frame behaviour (shared-tone frames and connectors, corner-drag
  resize persisted per project in `heron.region-frames:<root>` local storage,
  schema stays 3) and the B workbench layout; added the Engram memory controls
  and the full local-runtime list; stated explicitly that a dark application
  theme, plugin/market UI, and Agent auto-apply/commit/report/tool-log
  streaming are not implemented. Every image and linked path in the new README
  was checked to exist in the tree.
- No non-document files changed. PR left open for CI; not merged.

## 2026-12-11 — B 工作台 merged (PR #64)

- `feature/ui-refresh-region-frames` merged into `main` as `7265005` (merge
  commit, PR #64), after the owner signed off on direction B「工作台」. No
  commits were pushed directly to `main`.
- Coordinator task `task_da2c85a9dc9a` (dispatch `ctx_7c88b9b75bcc`).

### Scope

- B workbench surface: locked palette, 44/32/24 chrome, quiet start-page
  anchor, 960 split with 导航 in the top bar, active-pane compact heads,
  unified frame labels with collision quieting, dark project rail.
- Merged `origin/main` through #169 as `b3a2d6f`. Conflicts were limited to
  `DiffViewer.vue` (keep main's `computed` plus the B `MONACO_THEME`) and
  `GlobalSearch.spec.ts` (keep both the IME Enter and stale-region tests).
- Dark rail tab labels: dockview resolves its tab-colour variables on the
  light theme root, so the navigation group now restates them
  (`#F3F5F9` active / `#B9C0CC` inactive on `#1B1F27`, about 15:1 and 8.8:1).

### Verification

- `npm run typecheck`, Vitest 71 files / 489 tests, Node 203 tests plus 4 e2e
  helper tests, and the production build, all clean from the merged tree.
- Real Tauri/WebView2 `tests/e2e/ui-v2-shots.mjs` at 1440×900 and 960×760:
  start page, frames and connectors, the 960 split, menus, review drawer,
  settings/Agent, and the empty state; zero console errors. Screenshots under
  `tmp/dev/e2e-rU9r1w/e2e-shots/ui-v2/b/`.
- PR CI on `b3a2d6f`: `check` and `linux` pass; `linux-packages` is skipped for
  pull requests. CI on `main` at `7265005` (`check`, `linux`): pass. The branch
  is an ancestor of `main`.

### Open items

- Out of scope, unchanged: Agent apply/commit beyond the Diff action, tool-log
  streaming, report/run history, project creation/import editing, and a dark
  application theme. Focus mode exists only as the below-896px fallback.
- The remote branch is kept: `deleteBranchOnMerge` is false and merged feature
  branches remain on the remote.

## 2026-12-10 — Issue #5 selection menus

- Branch: `feature/ui-refresh-region-frames`, worktree `ui-refresh`; PR #64
  remains open and receives these commits.
- Coordinator task `task_05fd034ab3f1` (dispatch `ctx_2fe2b9517e72`), continuing
  the frontend refresh work.

### Scope

- Theory selection menu regrouped into copy, association, AI, and note
  sections. Association rows cover create/link/find, edit/split, locate/edit/
  unlink (a per-link submenu when several links exist, with confirmed
  deletion), and named disabled reasons.
- Code selection menu covers copy code/location, locate/edit/unlink, saved
  region search or manual selection, AI intents, Agent handoff, and the link
  note.
- New one-level context submenu: teleported fixed-position surface, edge flip,
  hover grace, ArrowRight/ArrowLeft, Enter/Space, and `aria-haspopup`/
  `aria-expanded` with named disabled descriptions. Both AI 解读 submenus and
  the AI 分区 scope use it.
- AI 分区 scope submenu (整篇文档 / 仅当前选段) with `partitionSource` modes;
  the explicit selection scope refuses to widen a short range and names the
  real character count.
- Prompt builders gained intent variants without changing the read-only,
  fenced-data, and uncertainty contract; `theory/links.yaml` stays schema 3.

### Verification

- `npm run typecheck`, Vitest 62 files / 440 tests, Node 173 tests, and the
  production build, all clean from `frontend/`.
- Real Tauri/WebView2 `tests/e2e/issue5-menus.mjs`: theory 12 labels and 5 AI
  intents, code 9 labels and 5 AI intents, note dialog, partition reason
  `当前选区只有 49 字，至少需要 200 字`, all boxes inside 1440×900 and
  960×760, zero console errors. Screenshots and `issue5-menus.json` live under
  `tmp/dev/e2e-7Qxpyu/issue5-shots/`.
- PR #64's description is updated to mark #5 implemented with the same evidence.

### Open items

- PR #64 CI must pass on the appended commits before merge. No backend files
  changed, so the Rust gate was not rerun locally.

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
