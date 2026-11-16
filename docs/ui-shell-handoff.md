# UI shell handoff

Branch: `feature/ui-shell`, based on `0dcee97`.

## Scope

This branch owns the global application shell only: the 54px top bar, primary
navigation placement, project switcher and its menu, and shell-level focus and
responsive behavior. It does not change the editor, explorer, docs, Agent, or
experiments surfaces.

## Changed files

- `frontend/src/components/AppBar.vue` — grid top bar, two-line project
  switcher, single-column recent-project menu, keyboard navigation, focus
  restoration, busy/unavailable states.
- `frontend/src/styles/app.css` — shell layout, switcher, menu, focus, and
  responsive rules in the "Final design pass" section.
- `frontend/src/components/__tests__/AppBar.spec.ts` — nine Vitest component
  tests.
- `frontend/vitest.config.ts`, `frontend/package.json`, `package.json`,
  `package-lock.json` — Vitest, jsdom, and Vue Test Utils test tooling.
- `docs/DESIGN.md` — shell and project-menu behavior.
- `docs/code-standards.md` — frontend test command.
- `references/` — reference screenshots copied from the design review.

## Interfaces

- No backend, store, or route changes. Project switching still calls
  `WorkspaceApi.openRecent`, `openDialog`, `refresh`, and `closeProject`.
- New stable shell hooks: `#project-switcher-button` and `#project-menu`.
  Menu actions use `[data-menu-item]`; the current project remains in
  `aria-labelledby` and is excluded from the recent list.
- `PrimaryNav` is mounted in the grid center column, so other views must not
  absolutely position content in the top bar.
- Shell tests run with `npm run test` from the repository root. The Tauri
  window keeps native OS chrome; no `data-tauri-drag-region` is used.

## Verification

- `npm run typecheck`, `npm run build`, `npm run test` pass.
- Real app switching was exercised between two local copies of
  `examples/ddpm-2d`: keyboard and mouse switching, current name/path, source
  and tree changes, per-project layout/agent history keys, unavailable recent
  projects, empty history, four primary views, source scroll retention, and
  980/1280/1440/1920 widths.
- Result screenshots: `.impeccable/review/ui-shell/`.
