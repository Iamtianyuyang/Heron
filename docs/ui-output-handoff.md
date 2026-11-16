# UI output and status bar handoff

Worktree: `frontend/ui-output`. Scope: the shared bottom output panel and the
status-bar content. `App.vue`, global CSS, routes, and dependency manifests are
unchanged.

## Data-source audit

- Project experiment runs have no frontend or backend entry in this slice.
  `ProjectView` supplies only project metadata and Git state; the workspace
  supplies file paths, the active code line, and text contents.
- The backend run API (`start_run`, `get_run_events`, `read_run_log`,
  `list_run_artifacts`) is plugin-scoped, uses `plugin_id`, and is not connected
  to research-project `experiments/`. It is not used here.
- Agent ACP events are a separate stream and are not mixed into this panel.
- Git is reported only when the project root is its own repository. A missing
  branch or revision is shown as `Git 未检测`, not as a clean tree.
- No executor exists, so the panel defaults to a blocked state. The status bar
  shows `执行 未检测` and never repeats the long blocker text.

## Interface

`frontend/src/composables/useOutput.ts` exports:

- `OutputKey: InjectionKey<OutputStore>` and `getOutputStore(projectRoot, projectName)`.
  The registry is project-scoped and normalizes Windows and slash path forms.
- `createOutputStore(projectRoot, projectName, { storage, now })` for tests or
  isolated hosts.
- `OutputStore` methods: `setExecutor`, `beginRun`, `setRunStatus`, `append`,
  `appendStream`, `appendSystem`, `flushNow`, `finishRun`, `setArtifacts`,
  `clear`, `setCollapsed`, `toggleCollapsed`, `setHeight`, `setTab`,
  `saveUiState`, `toText`.
- Run input: `beginRun({ id, label?, projectName?, startedAt? })`. Stream input:
  `appendStream("stdout" | "stderr", chunk, timestampMillis?)`, which buffers
  partial lines until the newline or `finishRun`.
- Finish input: `finishRun({ status, exitCode?, error?, finishedAt? })` with
  `succeeded | failed | cancelled | interrupted`.
- Artifact input: `setArtifacts([{ name, path, size?, sha256?, runId?, projectRoot? }])`.
  The current run id and project root are filled in when omitted.
- Producer contract: `timestampMillis` is epoch milliseconds. Convert backend
  event timestamps before passing them. Provide explicit `append` levels when
  the source has real severity; `stderr` defaults to `error`.
- Limits: 5000 retained entries, 1500 rendered rows, batches of 120 entries per
  frame. Copy uses the retained 5000; notes state both truncation layers.
- UI preferences (`collapsed`, `height`, `tab`) persist per project under
  `heron.output.v1:<projectRoot>`. Logs, run state, and artifacts stay in memory
  and are isolated per project.
- The latest run is shown. Run history and cross-run log retention are out of
  scope for this slice; a new `beginRun` clears the previous run's logs and
  artifacts.

## Mounting and integration

- `OutputDrawer.vue` is now a thin wrapper around `OutputPanel.vue`, so the
  current `CenterWorkspace` mount keeps working without shell changes.
  Integration may mount `<OutputPanel />` directly or provide `OutputKey` at
  project scope.
- `OutputPanel` accepts optional `projectRoot` / `projectName`; otherwise it
  reads the injected `WorkspaceKey`. Experiments can call
  `getOutputStore(project.root, project.name)` until a project-scoped provider
  exists.
- `StatusBar.vue` remains the `App.vue` mount. It derives the current path from
  `NavigationKey` and `WorkspaceKey`: source in the workspace view, theory path
  in docs, experiment path in experiments, nothing in algorithms. `showLine` is
  true only for the source workspace so stale source lines are not shown in
  docs or experiments.
- Do not mount a second output store for the same project; it would split run
  events from the panel. Use the registry or the provided key.
- The old `.output-drawer*` and `.terminal-*` rules in `frontend/src/styles/app.css`
  are now unused. Integration owns global CSS and may remove them.
- No dependency was added. Unit tests use Node's built-in runner:
  `node --test frontend/tests/outputStore.test.ts`.

## Verification

- `npm run typecheck` and `npm run build` pass.
- Nine unit tests cover buffering, levels and sources, failure and exit info,
  artifact identification, retained/rendered caps, preferences, executor
  semantics, and project isolation.
- A Tauri debug window loaded the real project at 1280 and 980 px. Twenty-nine
  checks covered blocked, running, failed, artifacts, resize, keyboard resize,
  route-switch persistence, long output, and copies; ten more covered 980 px
  layout and project switching. Run events were injected through the component's
  public store in the test window because no project executor exists; they are
  test events, not product output. Screenshots are in `references/`.
