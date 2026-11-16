# UI algorithms worktree handoff

Branch `ui/algorithms`, worktree `.worktrees/ui-algorithms`, baseline `0dcee97`.

## Scope

The centre **算法** surface. It no longer presents `code/` files as algorithm
modules by filename and size. It derives a module index from real source and
docstring references, shows interfaces and evidence, and opens source, theory,
and test files through the existing navigation API.

## Data rules

- A module is a non-test `.py` file under `code/`. `__init__.py` and non-Python
  text files are listed as unregistered, not as modules.
- Interfaces are top-level functions and direct class methods parsed without
  new dependencies. Signatures, defaults, annotations, and docstrings come from
  source; `self`/`cls` is removed from method display.
- `Theory:` and `Validation:` lines follow the existing plugin protocol. Each
  reference is checked for a safe relative path, an existing theory file and
  heading slug, or an existing test file and function. The checks mirror
  `heron-index` but run in the frontend.
- Statuses: 已关联 requires at least one resolved theory reference and one
  resolved validation reference with no broken references. 部分关联 has
  references but is missing a side or has broken references. 待补充 has no
  references. 读取失败 means the module file could not be read.
- The page never displays "tests passed", performance data, or scientific
  completeness. The footer states the evidence boundary.
- `project.yaml` schema 0.1 has no field/domain property, so 领域 is shown as
  未标注 with the reason. A real field needs a backend or project-schema change.
- The index reads at most 150 module files per pass and shows the skipped count.

## Typed navigation

`useNavigation` adds:

- `algorithmId: Readonly<Ref<string | null>>`
- `openAlgorithm(id)`: select and switch to the algorithms surface
- `selectAlgorithm(id | null)`: select without switching views

The centre surface opens source and test files with `openCode`, and theory
documents with `openTheory`.

## Files

- `frontend/src/features/algorithms/`: model, Python parser, Markdown slugs,
  link resolution, index builder, composable, and surface component.
- `frontend/src/components/AlgorithmsView.vue`: container (data load,
  auto-selection, navigation).
- `frontend/src/composables/useNavigation.ts`: typed algorithm events.
- `frontend/tests/algorithms/`: `node:test` suites using Vite SSR and the real
  `examples/ddpm-2d` fixture.
- `package.json`, `frontend/package.json`: `test` scripts only; no dependencies
  added and no lockfile change.
- `docs/DESIGN.md`, `docs/architecture.md`: algorithm surface description.
- `references/`: the supplied reference and result screenshots.

## Verification

Run from the worktree:

- `npm test` — 21 tests pass.
- `npm run typecheck` — pass.
- `npm run build` — pass.
- Real Tauri window (an isolated debug binary copy pointed at the worktree Vite
  server) opened `examples/ddpm-2d`:
  - the list shows one linked module; search "train" leaves `ddpm`;
  - the source action opens `code/ddpm.py`;
  - a theory chip opens `theory/ddpm.md`;
  - a validation chip opens `code/tests/test_ddpm.py`;
  - status chips and the evidence note render, with no console errors;
  - screenshots at 1280, 1440, and 980 CSS pixels.
- An isolated debug build (`tauri build --debug --no-bundle` with
  `CARGO_TARGET_DIR=.worktrees/ui-algorithms/target` and this worktree's
  `frontend/dist`) opened a temporary long-name project:
  - a 64-character module name truncates in the list (`scrollWidth 378`,
    `clientWidth 131`) and wraps in the detail header;
  - the pending module, unregistered `code/notes.md`, and search filtering
    render as expected;
  - no console errors; screenshots at 980 and 1280 CSS pixels.
- The fixture project and its lock file were temporary and were removed after
  verification. The isolated debug binary remains at
  `.worktrees/ui-algorithms/target/debug/heron-desktop.exe`.

## Integration notes

- **Mounting**: no `App.vue`, global CSS, route, `CenterWorkspace`, or lockfile
  changes. `AlgorithmsView` keeps its existing path and remains mounted by
  `CenterWorkspace`.
- **Explorer/left tab (02)**: the left **算法模块** tab still uses the old file
  list in this branch. Import the feature index (or a hoisted
  `useAlgorithmIndex` provided at workspace level) and call
  `navigation.openAlgorithm(id)`; highlight `navigation.algorithmId`. Do not
  parse files a second time if the index is already provided.
- **Editor (03)**: references carry test line numbers and theory anchors. The
  current `openCode`/`openTheory` APIs only open files; extend them with a target
  line or anchor during integration if desired.
- **Docs (06)**: theory references already include anchors; the docs renderer
  can consume them when anchor navigation is added.
- **Integration (09)**: provide one algorithm-index instance for the left tab and
  the centre surface at workspace level, add `npm test` to CI, and keep the
  current status vocabulary.
- **Build isolation**: use an isolated `CARGO_TARGET_DIR` when verifying this
  worktree. The shared repository `target` is rewritten by parallel worktrees;
  during this task its debug binary changed identity and loaded another
  worktree's packaged frontend.
- **CI**: `npm test` is not yet in `.github/workflows/ci.yml`; add it during
  integration.

## Limitations

- The parser is intentionally dependency-free and static. It handles top-level
  functions, direct class methods, multiline signatures, decorators, and
  docstrings; nested classes and exotic f-strings are not parsed.
- Link resolution mirrors the backend's static checks. It does not execute tests
  or prove scientific correctness.
- Domains (领域) are unavailable until the project manifest or another explicit
  registry provides them.
- Changes are left uncommitted in the worktree; commit them before merging.
