# Project experiment runs (archived)

> Execution was removed. These commands and checks describe the former desktop. Older projects and snapshots remain readable.

## Responsibilities

Turn an experiment declared inside a project into a reproducible run: read `experiments/experiment.yaml`, validate parameters, stage inputs, launch the project's Runner, enforce timeout and cancellation, verify `result.json` and registered artifacts, and expose the run through the same Experiments surface used by the frontend. Project runs are separate from plugin runs: their ownership and recovery rules are tied to the open project.

## Boundaries

- Heron does not import or execute experiment code in the Tauri process. It starts the declared Python or executable Runner as a subprocess.
- A runner exit code of zero only means the process ended normally. Validation checks compare declared metrics; they do not prove scientific correctness.
- Project experiment runs require a project root and an `experiments/experiment.yaml` manifest. A project has one active experiment in this version.
- The Runner follows the plugin contract: `--config <run.json> --output <run_dir>` for Python, `result.json`, optional `events.jsonl`, and declared artifacts relative to the run directory.
- Run records and artifact bytes stay under the application data directory, not inside the project. The project keeps its manifest and scripts; no run output is written into the project folder.
- Windows and Linux process containment is described in [Execution](execution.md). It is cleanup, not a security sandbox. Other platforms refuse project runs.
- The Linux AppImage runtime injects `PYTHONHOME` and `PYTHONPATH` pointing at bundled Python files that the configured system interpreter cannot use. `heron-exec` removes entries under `APPDIR` before launching a Runner; user-provided paths outside the AppImage are preserved.

## Source of truth

- Manifest parsing, validation, synthetic plugin identity: [`crates/heron-domain/src/experiment.rs`](../../crates/heron-domain/src/experiment.rs).
- Project run commands, staging, ownership, artifact access: the Rust project-run service in `crates/heron-app`; the Tauri command module `commands/project_runs.rs` was removed.
- Project transition, active-run state, run markers: the `heron-app` session; the legacy `AppState` in the removed Tauri `state.rs` is gone.
- SQLite columns, indexes, and project-run queries: [`crates/heron-store/src/db.rs`](../../crates/heron-store/src/db.rs).
- Process execution and verification: [`crates/heron-exec/src/lib.rs`](../../crates/heron-exec/src/lib.rs).
- Frontend adapter and command names: `frontend/src/lib/projectRun.ts`（`../../frontend/src/lib/projectRun.ts`）, `frontend/src/composables/useExperiments.ts`（`../../frontend/src/composables/useExperiments.ts`）.
- Example manifest and Runner: [`examples/ddpm-2d/experiments/experiment.yaml`](../../examples/ddpm-2d/experiments/experiment.yaml), [`examples/ddpm-2d/experiments/runner.py`](../../examples/ddpm-2d/experiments/runner.py).

## Runtime path

1. `get_project_run_config` reads the active project manifest, validates it, and returns the experiment name, runner, timeout, parameter specifications with defaults, and declared outputs.
2. `start_project_run` validates the supplied parameters, creates a `queued` run, writes the project-run pending marker under `<data_dir>/run-markers/`, and returns the run view. The backend, not the frontend, owns parameter defaults and validation.
3. The worker acquires the global execution gate, atomically changes the row to `running`, writes `run.json`, and launches the Runner with the plugin protocol. File parameters are staged from the content-addressed input store and copied into the run's `inputs/` directory.
4. `provenance.json` records the project root, experiment ID, manifest hash, runner and revision information, parameters, and environment summary. The `queued` row is inserted before this write, so a duplicate run id fails at the insert instead of overwriting another run's provenance.
5. Cancellation and timeout use the platform containment described in [Execution](execution.md). A project run holds the project's active-run slot until cleanup is confirmed.
6. A successful run verifies `result.json`, registered artifact paths, hashes, and declared output names, then records metrics, artifacts, validation status, and finish time. Failed or canceled runs preserve logs and do not claim validation.
7. `list_project_runs`, `get_project_run`, `get_project_run_events`, `list_project_run_artifacts`, `get_project_run_metrics`, `read_project_run_log`, `read_project_run_artifact`, and `export_project_run_artifact` all resolve the run through the current project and reject another project's ID.

## Browsing results

The fixed controls jump between parameters and the selected run. A new submission opens its results after the backend returns the new run ID. History entries show local time alongside the stored ID. A selected historical run and the active run can differ. Cancel always targets the active run.

The selected run lists PNG and GIF choices above the metadata. Only a chosen image is read. A new choice, closing the preview, replacing the run, changing projects, refreshing or disposing the view invalidates pending reads, including their errors and loading flags. The artifact list retains export actions for every registered file. Metric values retain the full stored strings.

## State and contracts

- In `projectRun.ts`, `PROJECT_RUN_COMMANDS` selects keys from the generated `commands`. `CommandRegistry` allows a missing command at probe time and preserves the generated signature of every present command. An incomplete set yields the unavailable adapter with the missing names. Add a required command here only when the entire surface depends on it.
- `startProjectRun` takes a channel of `EventView_Deserialize`. A live event can omit `progress` or `message`. `toExperimentEvent` normalizes absence to `null` and preserves zero and empty strings. The panel shows `—` for neither value and `0%` for zero progress without a message.

- Python experiments use one app-level interpreter setting stored in `config.json`. A stored path is preserved even when the file disappears (reported as path_invalid); `HERON_PYTHON` is captured once at startup as a fallback and is never written into the stored config. Project runs never fall back to `PATH`. `runner.dependencies` lists top-level import names (not distribution names); an empty list checks only the interpreter and minimum Python 3.9. The panel's 运行环境 block validates a candidate before saving only structurally usable paths, and `start_project_run` re-evaluates the environment before creating a run row, marker, or run directory. Missing dependencies are guidance only: there is no automatic install. The Facts row reports the environment state for Python runners rather than treating command availability as readiness.
- `experiments/experiment.yaml` uses `schema_version`, `id`, `name`, `version`, `runner`, `parameters`, `outputs`, and optional `validation`/timeout fields. The manifest is limited to 256 KiB; IDs are lowercase and safe; runner entries and artifact paths must stay inside their allowed roots.
- A project may have at most one active project run. Starting a second one, switching projects, or closing the project while it is active is refused. Opening the same project again is allowed.
- `runs` rows carry nullable `project_root` and `experiment_id`; plugin runs leave both null. Project lists are filtered by the canonical project root. Cross-project reads and writes are treated as not found.
- Startup never resumes a project run. A run whose marker is still pending is classified `interrupted`; a marker that cannot be read or established at all leaves the row `running` instead of interrupting it without evidence. The marker, not the row, is the blocker until cleanup evidence exists, and a queued row or a matching `.cleaned` receipt is resolved without waiting for it; a pending marker whose row is missing or has no matching receipt keeps blocking until the operator removes it. The pending marker is JSON carrying the run ID and, on Linux, the transient scope unit. On Linux, recovery reads that unit, stops it, and verifies that the final unit state is inactive or absent with an empty control group; a unit that appears during the poll is stopped again. A confirmed stop is cleanup evidence: the marker is released, and the project can be opened again. An unconfirmed stop leaves the marker in place, records the reason in `recovery-error.log`, and blocks the project; the marker is the only blocker the operator must resolve. A marker from an older version has no scope unit, so it cannot be verified and stays blocking. An unresolved project root stays blocked rather than being opened with a possibly live process.
- Run markers are keyed by a SHA-256 of the stored canonical root string, so recovery from a deleted project root does not require filesystem access. See [Workspace project](project.md) for the marker and recovery procedure.
- `result.json` is limited to 1 MiB and is read under that cap, so a file that grows past it is rejected instead of loaded whole; an `events.jsonl` snapshot read is limited to 32 MiB with an 8 MiB single-line bound; inline logs and artifacts are bounded; artifact reads verify size and SHA-256. `experiments/experiment.yaml` is read under its 256 KiB cap the same way. Exports use a save dialog and never write outside the chosen destination.
- The frontend does not invent runs or parameters. When the manifest is absent, invalid, or the backend returns a blocker, the Experiments surface displays the real error.
- The Experiments surface routes live channel events by run ID. The selected run is the only one whose live events enter the visible event list; every run keeps its own buffer, and loading a historical run merges only that run's buffer with its stored snapshot by sequence number. Polling follows the active run independently of which historical row is selected, so its status still updates in the history list. Stored-event reads use an inclusive sequence lower bound (`from`): `from = 0` includes the start event at sequence 0. A terminal run whose poll is still registered settles through a stored read; an unselected run uses the same one-shot read. The output feed is updated only for the selected run and receives the merged persisted-plus-live event list; the output drawer count is that merged event list plus the stdout/stderr lines it renders. A failed events read clears the feed's event list and the event logs the drawer mirrored from it, while stdout/stderr lines already appended stay visible; a later successful read appends the events again. Polling is scheduled only while the tracked run is active, so a just-started terminal run merges its details before any poll can prune the buffer. A terminal run's live buffer is dropped only after a stored-events read succeeds and covers every buffered persisted sequence: the selected run's details load, or a one-shot background read for a terminal run that is not selected. A missing `events.jsonl` is a legitimate empty snapshot; a path that exists but is not a regular file is an error. A failed read (for example a malformed final line, a non-file path, or a snapshot over the 32 MiB cap) keeps the buffer as the only complete copy. A fulfilled but incomplete snapshot also keeps the buffer and leaves the run unsettled. Synthetic tail-error events never count as missing persisted sequences. After a successful terminal snapshot read, the run is marked snapshot-complete and later live events are not added to its buffer.
- Run and cancel controls are project-global: they follow the actual active run in the history list, not the selected row. While a different historical run is selected, 运行实验 stays disabled with a reason naming the active run, 取消运行 targets that run, and cancelling leaves the selected run and its detail/feed state unchanged. The selected row shows only its own details; the progress note names the active run separately.
- Detail reads have an explicit loading state and per-resource errors for events, artifacts, metrics, stdout, and stderr. Before the reads settle, the panel says it is reading; for a terminal run, only a fulfilled empty result shows the empty copy. A newly started active run has no detail read yet, so its sections show the not-yet-read empty copy until the run finishes and details load. A failed resource shows its readable reason in its own section while other resources still render. `重新读取详情` reloads the selected run in place without changing the selection, configuration, or parameter draft and without starting a run. Log read failures are recorded in the output-feed data (`stdoutError`/`stderrError`). The drawer keeps previously read log lines on a failed read and retains the last successful offset for each stream. A retry that returns the same log with more text appends only the new part. The detail view displays the read error. The drawer does not render the error fields. A synthetic `tail_error_event` is not written to `events.jsonl`; if it arrives after an unselected terminal run is marked snapshot-complete, it is dropped rather than merged.

## Failure behavior

- Missing or invalid `experiment.yaml`, unknown parameters, a parameter without a default, or an escaping runner/artifact path fails before execution.
- Missing executable, spawn failure, non-zero exit, timeout, cancellation, invalid `result.json`, missing artifact, or hash mismatch produces a failed or canceled run with logs preserved.
- If process cleanup cannot be confirmed, the run is failed and the project stays blocked; the error names the run and recovery path. Do not delete a marker while its process may still be running. The same rule applies at startup: if the persisted Linux scope cannot be stopped and verified, the marker stays and the project stays blocked; the run is classified `interrupted`, and `recovery-error.log` names the unit and the failure.
- Linux requires an accessible `systemctl --user` manager; absence is reported as a launch failure, not as a successful run. Windows uses a Job Object. Neither is a sandbox for processes started outside Heron's containment.

## Verification

- `projectRun.contract.spec.ts`（`../../frontend/src/lib/__tests__/projectRun.contract.spec.ts`） checks missing commands and live events. `npm run typecheck` checks the generated signatures. The desktop `experiment scenario`（`../../tests/e2e/experiment-runs.mjs`） exercises display of omitted and zero progress after switching runs.

- `cargo test -p heron-domain -p heron-store` covers manifest parsing, path rejection, identity, migration, and project-run queries.
- `cargo test -p heron-exec` covers fake runners, result/artifact validation, cancellation, timeout, descendant cleanup, the incremental event tail, the Linux scope lifecycle, and persisted-scope recovery.
- `cargo test -p heron-desktop` covers project ownership, start/validation/artifact behavior, one-active-run, startup recovery, and marker handling.
- `cargo test --workspace` is the full backend check; use `cargo +1.100.1` because tauri-specta needs Rust 1.100.1.
- Real Windows and Linux desktop checks use the DDPM example with an external Python environment. The Experiments panel must show a real run ID, terminal status, validation, and artifact path before the feature is accepted.

## Related

- [Execution](execution.md)
- [Workspace project](project.md)
- [Storage](storage.md)
- [Plugin protocol](../plugin-spec.md)


- Execution controls in the Experiments panel are a sticky bar: 运行实验/取消运行/刷新 and the single status note stay visible while history and detail scroll, including at 960×640. The status note combines the active-run id, the selected historical run (when different), and the disabled reason; the Runner guidance is a tooltip. Cancel still targets the active run and leaves the selected row and detail unchanged.
- A running (`queued`/`running`) run's detail says metrics/artifacts are produced when the run finishes, not that they are unregistered; the true empty copy is reserved for terminal runs. `重新读取详情` appears only when a detail read failed.
- Status polling treats read failures as recoverable: it keeps the visible error, retries indefinitely with exponential backoff capped at 16× the poll interval (the backoff persists across reschedules and resets on success, terminal state, a different run, or an explicit refresh), and 刷新 re-reads `listRuns` and resets the backoff once the run is no longer active. A stale active entry is therefore cleared automatically when the backend reaches a terminal state; one transient failure cannot lock 运行实验/取消运行.

- Feed durations use the run record's persisted `startedAt` (epoch milliseconds) and `updatedAt` as the finish time; the visible event window is never used to infer a start, and an unknown start renders as 「—」 instead of a guessed `<1 秒`.
- Live event buffers and the selected run's event list are capped at 256 entries. Older events are dropped with a visible truncation notice naming the count; the stored snapshot remains the authoritative complete record, and the run still settles normally when the cap is hit.
- YAML anchor/alias rejection reports a Chinese, actionable message naming the file, marker, line and column. The start screen renders it as a titled 「无法打开项目」 alert; legacy English parser text is mapped to the same copy.

- Global search keeps file, region and content results independent: a failed content or region read shows its own inline error with a retry that re-runs only that source, and the zero-match copy appears only when every applicable source succeeded. Stale responses never overwrite the current query or project.
- Text-entry Enter handlers (global search, region picker, document find, agent composer) ignore IME composition Enter (`isComposing` or keyCode 229); the next genuine Enter acts once.
- The algorithms detail pane is derived from the visible (filtered) module set, so a filtered-out selection shows no stale detail or jump actions; clearing the filter restores it.
- `PdfReader.scrollToQuote` returns `Promise<boolean>` that resolves only after its text layers are built and the document generation is still current; `TheoryPanel.openRegion` awaits it and ignores stale completions, so a missing PDF quote surfaces the existing failure notice.
