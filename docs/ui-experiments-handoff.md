# UI experiments handoff

Status: implemented in 0.0.54. The frontend contract below is connected to the project-run backend; this page remains as the original UI design record. Current behavior is documented in [Project experiment runs](subsystems/project-runs.md).

Branch `feature/ui-experiments`, baseline `0dcee97`.

## Scope

Owned by this branch:

- `frontend/src/panels/ExperimentsPanel.vue` — three-part experiment surface (parameters, execution control, results) plus openable experiment-file tabs.
- `frontend/src/composables/useExperiments.ts` — project-scoped experiment state, validation, run lifecycle, project-switch isolation.
- `frontend/src/composables/experimentFeed.ts` — shared read-only feed for the bottom output panel.
- `frontend/src/lib/experimentParameters.ts` — parameter defaults, draft validation, typed payload conversion.
- `frontend/src/lib/projectRun.ts` — project-run adapter contract, capability probe, DTO mapping, run labels.
- `frontend/tests/experimentParameters.test.ts`, `projectRun.test.ts`, `useExperiments.test.ts` — 16 tests.
- `frontend/tests/loader.mjs`, `register-loader.mjs` — Node test resolve helper for extensionless TS imports.
- `references/ui-experiments-1280.png`, `references/ui-experiments-info-1280.png` — real rendered screenshots.

No `App.vue`, global CSS, routing, dependency, or lockfile changes. The page is already mounted by `CenterWorkspace` under the `experiments` primary view.

## Real behavior

- Reads experiment files through the existing workspace/bridge and keeps `README.md`/scripts as separate read-only info tabs. The README is no longer the whole surface.
- Probes the generated command registry for project-experiment commands. None exist in this baseline, so the page stays in an explicit unavailable state: disabled run control, precise blocker text, and a list of missing commands.
- Never infers parameters from README text, script arguments, or prose. It does not execute or parse commands from documentation.
- The full parameter form, validation, status display, cancellation, run history, artifact preview/export, and project isolation are implemented and covered by tests against the adapter contract; they activate when the backend adds the commands below.

## Missing backend interface request

All commands are project-scoped to the currently open project. Names below are the Tauri `snake_case` names; `bindings.ts` exposes the camelCase equivalents already listed in `PROJECT_RUN_COMMANDS`.

| Command | Signature |
| --- | --- |
| `get_project_run_config` | `() -> ProjectRunConfigView \| null` |
| `select_project_run_input` | `(parameter: String) -> InputSelectionView \| null` |
| `start_project_run` | `(parameters: Map<String, ParamValue>, on_event: Channel<EventView>) -> RunView` |
| `get_project_run` | `(run_id: String) -> RunView` |
| `list_project_runs` | `() -> Vec<RunView>` (project-scoped, newest first) |
| `cancel_project_run` | `(run_id: String) -> ()` |
| `get_project_run_events` | `(run_id: String, after: u32) -> Vec<EventView>` |
| `list_project_run_artifacts` | `(run_id: String) -> Vec<ArtifactView>` |
| `get_project_run_metrics` | `(run_id: String) -> Vec<MetricView>` |
| `read_project_run_log` | `(run_id: String, stream: String) -> String` |
| `read_project_run_artifact` | `(run_id: String, name: String) -> String` (data URL) |
| `export_project_run_artifact` | `(run_id: String, name: String) -> Option<String>` |

`ProjectRunConfigView` expected by the frontend:

```text
experiment_id, experiment_name, runner_kind, entry,
timeout_seconds, parameters: ParameterView[], outputs: [{ name, format }]
```

Contract requirements:

- Read the project run manifest in the backend. The plugin protocol (`ParameterSpec`, Runner invocation, `result.json`, `events.jsonl`, artifacts) is the closest existing contract; reuse `heron-domain`/`heron-exec` rather than adding a second command executor.
- Validate parameters and fill defaults on the server. The frontend validator is for immediate feedback only.
- Stage file inputs with the existing SHA-256 input store and verify hashes.
- Keep artifacts confined to the run directory and verify size/hash on read and export.
- Runs must be recorded per project, so switching projects cannot expose or overwrite another project's history.
- Do not spawn through a shell or execute README/script instructions.

To activate the frontend, register the commands in `src-tauri/src/lib.rs` (`collect_commands!` and `invoke_handler`), regenerate `frontend/src/lib/bindings.ts`, then verify with `cargo test -p heron-desktop`.

## Output panel integration

`experimentFeed` is a module-level reactive read-only state shared by the experiments page and the output drawer:

```text
projectRoot, runId, status, validationStatus, message,
events, stdout, stderr, artifacts, parametersJson, environmentJson, updatedAt
```

`ui-output` should import `experimentFeed` from `frontend/src/composables/experimentFeed.ts` and render it. The page writes on config block, run start, streamed events, completion, and history selection. Do not read the experiments page DOM, and do not duplicate the page's run controls in the drawer. Replace the drawer's current placeholder copy and disabled run button when wiring this feed.

## Verification

- `npm run typecheck` — pass.
- `npm run build` — pass (pre-existing chunk-size warning only).
- `node --import ./tests/register-loader.mjs --test tests/*.test.ts` — 16/16 pass.
- Real Tauri debug window, 1280x800, DDPM 2D example project: page, tabs, blocked state, and README tab inspected; screenshots under `references/`.
- Project switch A → B → A in the real window reset the info tab to **运行** and cleared the previous project's surface; the 980px viewport was inspected.
- A real project experiment run was not possible because the backend commands do not exist. This is recorded as a blocker, not simulated.

## Known gaps

- The project experiment backend above is not implemented in this branch.
- No original `final-experiments-1280.png` reference was present in the repository or the prompt bundle; the screenshots in `references/` are results captured from this branch.
- Bottom output integration belongs to `ui-output`/integration; this branch provides the feed but does not modify the shared drawer.
