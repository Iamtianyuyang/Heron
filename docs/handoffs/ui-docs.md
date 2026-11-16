# ui-docs handoff

Worktree: `.worktrees/ui-docs` · branch `frontend/ui-docs` · baseline `0dcee97`.

## Scope

Docs and Theory rendering only: the `文档` surface and the theory column inside
the source split. The editor split container, Shell, Agent, backend parsing
protocol, `App.vue`, global CSS, routes, and dependency lock files are unchanged.

## Changed files

- `frontend/src/lib/markdown.ts` — shared renderer extended with safe link
  validation, heading IDs and anchors, GitHub-style line anchors, relative path
  resolution, explicit theory-to-code link classification, and document analysis.
  The default renderer used by experiments keeps its previous link and formula
  error behavior; docs mode adds the new features.
- `frontend/src/components/DocReader.vue` — new docs reading surface with
  reading-first typography, KaTeX block scrolling, heading anchors, table
  scrolling, and link click delegation. KaTeX CSS is imported here.
- `frontend/src/components/MarkdownView.vue` — KaTeX CSS import moved here so
  `markdown.ts` can run under Node's test runner without a CSS loader.
- `frontend/src/panels/TheoryPanel.vue` — path line, outline popover, missing
  target notice, explicit association footer, per-document scroll memory, and
  code jump behavior.
- `frontend/package.json` — added `test` script using Node's built-in test runner.
- `frontend/tests/docs-rendering.test.mjs` — 14 tests covering safe rendering,
  math errors, heading IDs, link resolution, associations, and the fixtures.
- `frontend/tests/fixtures/docs-project/` — a real project fixture for the long
  English/Chinese docs, formulas, missing links, broken math, and security cases.
  It is a test fixture, not a shipped example or a plugin.
- `docs/DESIGN.md`, `docs/architecture.md` — updated the theory reader behavior.
- `references/docs-*.png` — before/after verification screenshots.

No dependency was added or upgraded, and no lock file changed. The test runner is
`node --test` with Node's TypeScript type stripping; the existing Vite and
TypeScript toolchain is unchanged.

## Explicit association contract

The docs reader never infers a theory-to-code mapping. A document establishes an
association only through a relative Markdown link to a file under `code/`, for
example:

```markdown
The objective is implemented in
[`training_objective`](../code/demo.py#L10-L12).
```

The reader accepts `L10`, `L10-L20`, and `L10C2-L12C4` fragments. The footer shows
the file and range; when no link exists it says **尚未建立关联**. A link whose
target is absent from the project tree is shown as **缺失** and is not navigable.
Links to other Markdown documents and in-page heading anchors are navigated inside
the reader. The backend plugin symbol index and its docstring `Theory:` links are
plugin-only and are not exposed for project folders, so they are not consumed here.

## Integration notes

- **Code jump:** `SourceEditor` has no target-line API. The docs panel reveals the
  line through `monaco.editor.getEditors()` scoped to `.source-code`. If the editor
  worktree adds a reveal-line prop or event, replace `revealInSource` in
  `TheoryPanel.vue` and delete the registry lookup. No editor file was modified in
  this branch.
- **Scroll memory:** scroll positions are kept in a module-level map keyed by
  project root and document path for the current app session. Persisting across
  restarts would need `sessionStorage` or project-scoped storage; it is intentionally
  not written to the workspace layout key.
- **Mounting:** the reader uses the existing `WorkspaceKey` and `NavigationKey`
  injections. No new mount point or route is required.
- **Shared renderer:** `markdown.ts` is also used by `MarkdownView.vue` in the
  experiments panel. Docs mode is opt-in; the default renderer keeps the previous
  target-blank links and `throwOnError: false` error color.
- **Reference images:** `final-docs-1280.png` and `final-split-1280.png` were not
  present on this machine, so they could not be copied into `references/`. The
  `references/docs-before-*.png` and `references/docs-after-*.png` files are the
  actual before/after captures; fonts in the after captures were verified as
  `KaTeX_Main` after fixing a local worktree Vite allow-list issue. The temporary
  Vite/Tauri configs live under `.tools/` (ignored) and must not be committed.

## Verification

Run from the worktree root:

```text
npm test --workspace frontend   # 14 passed
npm run typecheck               # passed
npm run build                   # passed
```

Real Tauri window (isolated app identifier and `HERON_DATA_DIR`): opened the
fixture project, verified the docs surface at 1280, 1440, and 960 CSS pixels; the
narrow source split at 1280; heading outline and in-page anchor jumps; cross-document
links with a Chinese anchor; explicit associations and a line-10 code jump; a
missing linked document; a missing theory file and retry; invalid formulas; raw
HTML and dangerous link schemes; and per-document scroll restoration. Screenshots
are in `references/`.

Not run: external link opening in the system browser, packaged distribution
checks, and a browser-only preview (this frontend intentionally has no fixture
preview).
