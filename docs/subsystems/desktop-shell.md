# Desktop shell

## Responsibilities

Assemble backend state, register Tauri commands, resolve data and plugin directories, persist settings, enforce single-instance and close behavior, and own long-lived services such as the database and network sidecar. The shell is an adapter layer; domain behavior belongs in `crates/`.

## Research desk

The [Zotero adapter](../../src-tauri/src/commands/zotero.rs) separates read operations and version-bound writes. Only a native picker can enroll an attachment as a local reference. The sidecar checks the exact parent and attachment, then returns a local file URL solely to seed the picker. A different selection fails. The dedicated Zotero opener constructs a fixed select or PDF action from a numeric group ID or the personal library and a validated eight-character item key. It cannot open caller-supplied URLs. The general web link policy stays unchanged.

The desktop command list registers `attach_library_pdf` and `lookup_research`. The former validates the open project and the complete PDF digest, then publishes a synchronized temporary file without replacement. The latter uses the [network sidecar](network.md) for explicit public requests. An explicit `import_source_commit` request verifies each chunk from the sidecar and rechecks the selected project before handing validated source text to [project storage](project.md). The renderer does not supply any destination or file bytes. Boot, local reading, offline annotation and project switching require no network. The [research desk](../research-desk.md) describes local storage and failure recovery.

## Boundaries

- Commands deserialize input, call a crate, and map errors. They must not become the home of business logic.
- The shell does not implement plugin discovery, indexing, execution, storage, agent protocol, or network extraction; those live in their owning subsystems.
- The frontend in `frontend/` is a Vue 3 + Dockview workspace. `export_bindings` targets `frontend/src/lib/bindings.ts`; the frontend uses the generated bridge and has no browser preview fixture.
- The shell creates the plugins directory at startup; it does not bundle plugins.

## Source of truth

- Application setup, command registration, bindings export: [`src-tauri/src/lib.rs`](../../src-tauri/src/lib.rs).
- Path resolution and settings persistence: [`default_paths`](../../src-tauri/src/lib.rs), [`AppState`](../../src-tauri/src/state.rs), [`commands/settings.rs`](../../src-tauri/src/commands/settings.rs).
- Command facade and network dispatch: [`commands/mod.rs`](../../src-tauri/src/commands/mod.rs).
- Error mapping: [`commands/error.rs`](../../src-tauri/src/commands/error.rs).

## Adding a desktop command

1. Check the [feature guide](../feature-guide.md) for an existing path. Define shared input and result types with serde and specta in the owning domain. Keep desktop-only views next to the command.
2. Add a thin `#[tauri::command]` / `#[specta::specta]` function under `src-tauri/src/commands/`. Resolve the active project from `AppState`, enforce scope and limits in Rust, and return `CommandResult<T>`. Map failures to `CommandError` with an actionable message. Keep blocking work off the UI thread.
3. Add the command path **once** to the `@list` arm of `desktop_commands!` in [lib.rs](../../src-tauri/src/lib.rs). The runtime expands that list with `tauri::generate_handler!`. The debug exporter passes the same paths to `tauri_specta::collect_commands!`. Keep `import_project_at` and `create_project_at` gated in both their definitions and the runtime list. Their presence in the generated file does not make them available in release builds.
4. Run `cargo run -p heron-desktop --bin export_bindings` at the repository root. Inspect the generated diff, map the result in the [owning frontend adapter](../architecture.md#frontend), and test accepted and rejected input. Run `cargo check --release -p heron-desktop --lib` when changing registration or debug gates.

## Runtime path

1. `default_paths` selects the data directory (`HERON_DATA_DIR`, the debug repository `data/`, or the application data directory), the plugins root (`HERON_PLUGINS_DIR`, the debug repository `plugins/`, or `<data>/plugins`), and the optional `HERON_PYTHON`, captured once at startup only when `config.json` has no `python` key; the panel shows that source as `来源：HERON_PYTHON`, and project experiments never fall back to `PATH`. Stored path takes precedence over captured `HERON_PYTHON`; with neither, the environment is unconfigured.
2. `AppState::new` creates the data and plugin directories, loads `config.json` (Python, agent, and recent projects), keeps only saved Python and agent paths that still exist, opens SQLite, and interrupts active runs left by a previous process.
3. Setup resumes queued runs, manages state, and registers the main window close handler. At startup only, maximize on a work area of at least 1500 × 820 logical pixels. Use the current monitor's scale and leave the normal window size available for Restore. A second instance only focuses the existing window.
4. A second application instance focuses the existing window instead of starting another backend.
5. Commands are registered through `tauri::generate_handler!`. Network commands dispatch to the lazy sidecar on a blocking worker; plugin discovery (listing, detail, and source reads), plugin symbol indexing, Python environment checks, local agent discovery, the project tree walk and search, and the plugin and project run starts are async commands that perform their file walks, revision hashing, input staging, provenance writes, and database work on blocking workers, so they never hold the desktop main thread. A run start still acquires the project transition and hands off to the run subsystem's worker; agent commands use the agent subsystem.
6. Settings commands read and update the Python path, agent runtime, program, and arguments. Updates validate paths and persist `config.json`. Environment checks run the configured Python to report its version and import each declared dependency. Each interpreter probe has a 10-second total timeout, a 2-second reader grace, and a 2-second reap timeout; an unconfirmed cleanup takes the containment boundary's bounded safety reap (at most `CLEANUP_TIMEOUT` = 5 seconds) and surfaces as `check_failed`/`internal`. Only the output tail is kept, so a hanging or noisy interpreter cannot stall the check or grow its capture without bound.
7. Project commands validate a manifest, acquire the project lock, keep the open session and recent list in `AppState`, and release the lock on close and shutdown. See [Workspace project](project.md).

## Security boundaries

- **Local origin only.** The `default` capability applies to the `main` window, and Tauri resolves capabilities for local content only, so a remote origin gets no IPC. The app registers no other capability and no remote origin.
- **Application commands are not ACL-gated.** `src-tauri/permissions/` does not exist, so the capability list does not restrict Heron's own commands: any script that runs in the main window can invoke every registered application command. The capability only limits Tauri core and plugin commands. It grants `core:event:default` (the frontend imports `listen`; `Channel` needs no permission) and nothing else. Every native dialog is opened from Rust through `DialogExt`, which bypasses the JavaScript ACL, so the `dialog` plugin grant is not needed.
- **CSP.** `app.security.csp` in [`tauri.conf.json`](../../src-tauri/tauri.conf.json) allows scripts, workers, fonts, media, and connections only from the app origin, and blocks remote scripts, frames, objects, and form submissions; Tauri adds nonces and hashes when it serves assets. `app.security.freezePrototype` is not enabled: with `Object.prototype` frozen, monaco-editor 0.56.0 throws `TypeError: Cannot assign to read only property 'toString' of object '#<Object>'` from `esm/vs/base/common/keyCodes.js` and the workspace never mounts, so the flag was reverted.
- **New windows are denied.** No new-window handler is installed, so wry cancels `window.open` and `target="_blank"` requests by default. Renderer link handlers route external links through `open_external_url`, which accepts only `http`/`https`/`mailto` and spawns the system opener without a shell.
- **Navigation guard.** A small plugin ([`navigation.rs`](../../src-tauri/src/navigation.rs)) attaches `on_navigation` to the app webviews. It allows the `tauri` scheme, the `http(s)://tauri.localhost` origin wry derives from that scheme on Windows and Android, and, in debug builds only, the Vite dev server at `http://localhost:*`. Every other top-level navigation is cancelled.
- **WebView script execution equals local code execution.** `probe_agent`, `list_agent_models`, and `list_agent_catalog` accept any existing program path and arbitrary arguments from the WebView, and `update_agent_settings` persists that pair for `run_agent*` to execute later. This is required so the settings UI can point Heron at any agent CLI; treat renderer XSS as critical, not as a contained UI bug. See [Agent](agent.md).

## Close and shutdown

- The window close button keeps the window open and asks for confirmation in an in-app modal while a run, Agent session, or model-catalog discovery is active. Keeping the work dismisses the modal without canceling anything; canceling starts cleanup on a blocking worker. Closing an idle window proceeds without a prompt. If a project transition is in flight, the shell asks for confirmation instead of treating the window as idle, because an admitted operation may register a probe or session before it releases the transition. The prompt names the running work when one is registered; when only a transition is in flight it says an operation is still in progress, because nothing may be running yet.
- Rust remains the sole close authority. `CloseRequested` always calls `prevent_close`; the frontend only presents the prompt, progress, and error through `get_close_state`, `confirm_close`, and `cancel_close`. The close phase is `Idle -> Closing -> Cleaning -> Ready`; a failed cleanup returns to `Idle` and its error stays readable through `get_close_state` so a missed event is still recoverable. The quiescent path takes `Idle -> Cleaning` in one lock, so no second request can interleave. A second title-bar X while the prompt is open is `继续运行` (the backend cancels the prompt and emits `close-cancelled`); X during `Cleaning` or `Ready` is ignored. A quiescent close enters `Cleaning` while its background worker runs.
- `confirm_close` moves to `Cleaning` and runs `prepare_exit(true)` on a blocking worker, so the UI can repaint and continue processing animation frames. The modal shows `正在取消并退出…` with `aria-busy=true` and disables its actions until the app exits or the command returns an error. On timeout it replaces progress with a `role=alert` containing the existing cleanup-timeout text; the project lock and pending marker stay held. `cancel_close` only works in `Closing` and returns to `Idle`.
- Tauri 2.12.5 delivers `RunEvent::ExitRequested` before committing a normal application exit. This is the deliberate OS-initiated exception: while cleanup is pending Heron calls `prevent_exit`, cancels and cleans without a prompt, then calls `AppHandle::exit` once cleanup is confirmed and the project lock is released. If `ExitRequested` arrives while the confirmation modal is open, Heron closes the prompt with `close-cancelled`, cancels the run, and starts the same background cleanup; it keeps `prevent_exit` until cleanup is confirmed, so the user does not need to click anything. The next exit request passes through, and `RunEvent::Exit` has no cleanup work.
- Debug-only `e2e-faults` injects `retain-unsettled` or `delay-settle-2000` only when `HERON_E2E_ISOLATED=1`. `retain-unsettled` keeps the synthetic cancellation entry and a pending marker so the real Windows timeout branch runs; `delay-settle-2000` removes the entry after 2 seconds so progress is visible before exit. The feature has a compile-time release-build guard. The "15 seconds" is a staged budget, not a single total: the first project-transition wait and `cancel_all_and_wait` are each bounded by their own deadline (`CLOSE_CLEANUP_TIMEOUT`), so a close that waits in both stages can take longer than 15 seconds before it reports a timeout.

## State and contracts

- `AppState` owns the data directory, plugins root, config path, database, run gate, cancellation registry, active ACP session, permission broker, retained Agent cleanup boundary, model-catalog probe registry, optional network service, the open project session with its write lock, the recent project list, and the close phase.
- Settings and recent projects share `config.json`. Configuration writes are serialized and replace the whole file atomically from the current in-memory state: the new contents go to a temporary file in the data directory, are flushed with `sync_all`, and are renamed over the old file. A failed write leaves both the previous file and the in-memory state unchanged. If `config.json` exists but does not parse at startup, `AppState::new` renames it to `config.json.corrupt-<unix-seconds>`, starts from defaults, and logs one warning; it never deletes the file without that backup.
- `CommandResult<T>` wraps a value or a `CommandError` with a message. Commands return errors rather than panicking on user input.
- Long-lived services are process-wide: SQLite is opened once, the network sidecar is lazy, only one run executes at a time, and only one ACP session may be active; catalog probes may run concurrently with each other and with that session.
- The close phase refuses new run and Agent-session starts, catalog probes, and project transitions while a close attempt is in progress. A failed attempt returns to idle, and the project lock stays held because the run's cleanup is not confirmed.

## Failure behavior

- Invalid Python or agent paths fail settings updates; an empty value clears the setting.
- A `.cmd`/`.bat` agent program is accepted for the Codex-native, Codex app-server, Claude-native, and Pi-native modes but rejected for ACP sessions; use `node.exe` and an entry script for ACP.
- An invalid project folder, manifest, or lock prevents opening the project and leaves any previously open project unchanged.
- A database open failure prevents startup; a network service failure is returned to the calling command and resets the handle.
- If cleanup times out, the in-app modal replaces progress with an error alert. Heron stays running, the project lock and pending marker remain held, and the user can dismiss the alert and retry. `重试清理` reads `get_close_state` first and, when the backend is idle, re-enters the same cleanup path; `返回应用` only clears the local dialog - the persisted error is returned again by `get_close_state` after a restart, so it is not an acknowledgement that the failed cleanup succeeded. The error names the affected work and the recovery: confirm that no leftover process remains, then end the Heron process and reopen. A probe or session with no re-checkable boundary cannot clear on retry.

## Verification

- `cargo test -p heron-desktop` covers startup state, settings, command adapters, plugin commands, run commands, and agent commands.
- The close regression test verifies that duplicate requests are rejected, an unconfirmed cleanup retains the lock even after the cancellation entry clears, confirmed cleanup allows exit, a model-catalog probe is canceled and awaited like a session, and a retained catalog probe or Agent session is released once its containment is confirmed empty. Separate tests check that close readiness distinguishes an in-flight project transition from registered work, that the prompt copy names running work but not a bare admission, that the close phase separates confirmation from cleanup, and that an unconfirmed probe or Agent session hands its boundary to `AppState` and is released by a later close.
- Real-window close checks use `tests/e2e/close-active-run.mjs` with `delay-settle-2000` and `tests/e2e/close-cleanup-timeout.mjs` with `retain-unsettled` through `run-desktop.ps1` at 1440×900 and 960×640. They verify the in-app modal's initial focus (DOM and UIA), Tab trap (DOM), second-X dismissal, progress repaint, the real 15-second Windows timeout alert, lock/marker retention, run status, and database integrity. `run-desktop.ps1` supplies `HERON_WINDOW_PID` and the tracked `tests/e2e/resize-window.ps1` for native client sizing; the scenarios run at DPR 1. The Linux limitation is the same as the rest of the desktop suite: no Linux real-window run is claimed; the shared Rust state machine is covered by unit tests.
- Configuration and path changes should be checked against a temporary data directory, not the user's live data.
- `cargo test --workspace` plus `cargo clippy --workspace --all-targets -- -D warnings` is the full backend check.

## Related

- [Workspace project](project.md)
- [Plugins](plugins.md)
- [Execution](execution.md)
- [Storage](storage.md)
- [Agent](agent.md)
- [Network](network.md)
