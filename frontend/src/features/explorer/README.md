# Explorer feature

The left dock group is mounted by `WorkspaceView` through two thin adapters:
`panels/ResourcesPanel.vue` and `panels/ModulesPanel.vue`. Their implementation
lives here so the workbench shell does not need to change.

## Data sources

- `ResourcesPanel` reads `WorkspaceApi.state.tree`, the real `get_project_tree`
  result. Entry paths are project-relative; the panel builds directories and
  implicit parents from those entries and never invents files.
- File selection uses the existing `NavigationApi` contract: code opens the
  source surface, `theory/*.md` opens docs, and `experiments/*` opens
  experiments. No new events or backend commands are required.
- Reads that fail (for example a file removed after the tree was loaded) are
  reported in the panel footer from `fileError`, `theoryError`, or
  `experimentError`.
- Binary entries remain visible but are labeled as non-previewable; activating
  one explains the limitation instead of opening an empty editor.

## Tree behavior

`tree.ts` is pure and tested without Vue. It covers nesting, directory-first
sorting, search that keeps ancestors, empty-directory rows, and keyboard index
helpers. The component adds per-project expansion, roving focus, and the
following keys:

| Key | Action |
| --- | --- |
| Up / Down | Move between visible rows |
| Left | Collapse a directory, or move to the parent |
| Right | Expand a directory, or move to its first child |
| Home / End | First / last visible row |
| Enter / Space | Open a file or toggle a directory |

Search expands matching branches without changing the saved expansion set.
Activating a matching directory clears the query and reveals that directory in
the normal tree. Escape clears the query.

Expansion resets when the backend finishes loading a different project root.
The initial tree expands only the ancestors of the current primary selection;
it does not copy expansion state from the previous project.

## Context menus

Right-clicking a file, a directory, or empty space opens the shared
`ContextMenu` component. File menus open or copy the project-relative path;
directories expand/collapse, copy, and refresh; blank areas clear a failed
search or refresh, and an initial load exposes only a disabled refresh item.
`Shift+F10` and the Menu key open the active row's menu from its bounding
rectangle. Menus close on Escape, Tab, outside pointerdown, external focus,
outside scroll, resize, or window blur, and action closures capture the row and
project root they were opened with.

## Algorithm tab

`AlgorithmExplorer` intentionally shows an empty state. The current project API
provides a file tree but no algorithm/module metadata, so listing `code/` files
as algorithms would be false. The empty state reports the real number of `code/`
files and explains that they are not registered modules.

When a module catalog becomes available (for example from the algorithms
feature work), replace the empty state with that catalog and emit a typed
`selectModule` event. Do not infer module identity from filenames.

## Verification

- Pure tests: `node --test frontend/tests/explorer/tree.test.mjs`
- Type check: `npm run typecheck --workspace frontend`
- Build: `npm run build --workspace frontend`
- Visual and interaction checks were run against a debug Tauri build with two
  real local projects. Screenshots are kept outside Git under
  `.impeccable/review/ui-explorer/`.

`docs/DESIGN.md` should be updated during integration: it still says the left
algorithm tab is built from the `code/` tree.
