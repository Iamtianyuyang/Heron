# Desktop shell

## Responsibilities

Assemble backend state, register Tauri commands, resolve data and plugin directories, persist settings, enforce single-instance and close behavior, and own long-lived services such as the database and network sidecar. The shell is an adapter layer; domain behavior belongs in `crates/`.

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

## Runtime path

1. `default_paths` selects the data directory (`HERON_DATA_DIR`, the debug repository `data/`, or the application data directory), the plugins root (`HERON_PLUGINS_DIR`, the debug repository `plugins/`, or `<data>/plugins`), and the optional `HERON_PYTHON`.
2. `AppState::new` creates the data and plugin directories, loads `config.json` (Python, agent, and recent projects), keeps only saved Python and agent paths that still exist, opens SQLite, and interrupts active runs left by a previous process.
3. Setup resumes queued runs, manages state, and registers the main window close handler.
4. A second application instance focuses the existing window instead of starting another backend.
5. Commands are registered through `tauri::generate_handler!`. Network commands dispatch to the lazy sidecar on a blocking worker; run commands use the run subsystem; agent commands use the agent subsystem.
6. Settings commands read and update the Python path, agent runtime, program, and arguments. Updates validate paths and persist `config.json`. Environment checks run the configured Python to report its version and import each declared dependency.
7. Project commands validate a manifest, acquire the project lock, keep the open session and recent list in `AppState`, and release the lock on close and shutdown. See [Workspace project](project.md).

## Close and shutdown

- The window close button keeps the window open and asks for confirmation while a run, Agent session, or model-catalog discovery is active. Keeping the work dismisses the prompt without canceling anything; canceling starts cleanup on a blocking worker. Closing an idle window proceeds without a prompt. If a project transition is in flight, the shell asks for confirmation instead of treating the window as idle, because an admitted operation may register a probe or session before it releases the transition. The prompt names the running work when one is registered; when only a transition is in flight it says an operation is still in progress, because nothing may be running yet.
- The native confirmation dialog is shown from the Rust window-close handler. Both choices and the cleanup run on a blocking worker, so the window and async runtime stay responsive.
- One close attempt covers the prompt and the cleanup. New run starts, Agent sessions, catalog probes, and project transitions are refused during the attempt, and the worker waits up to 15 seconds for the cancellation registry, the active project run, the active Agent session, and the catalog-probe registry to clear without holding a mutex across that wait. A retained catalog probe or Agent session carries its containment boundary; each wait round re-checks the boundary, attempts termination while the tree is still active (on Unix a group whose signal was delivered is only observed), and drops the entry once the boundary reports empty, so a transient cleanup failure does not block every later exit.
- Tauri 2.12.5 delivers `RunEvent::ExitRequested` before committing a normal application exit. Heron calls `prevent_exit` while cleanup is pending, then calls `AppHandle::exit` once the worker confirms cleanup and releases the project lock. The next exit request passes through, and `RunEvent::Exit` has no cleanup work.

## State and contracts

- `AppState` owns the data directory, plugins root, config path, database, run gate, cancellation registry, active ACP session, permission broker, retained Agent cleanup boundary, model-catalog probe registry, optional network service, the open project session with its write lock, the recent project list, and the close phase.
- Settings and recent projects share `config.json`. Configuration writes are serialized and replace the whole file from the current in-memory state; a failed write leaves the in-memory state unchanged.
- `CommandResult<T>` wraps a value or a `CommandError` with a message. Commands return errors rather than panicking on user input.
- Long-lived services are process-wide: SQLite is opened once, the network sidecar is lazy, only one run executes at a time, and only one ACP session may be active; catalog probes may run concurrently with each other and with that session.
- The close phase refuses new run and Agent-session starts, catalog probes, and project transitions while a close attempt is in progress. A failed attempt returns to idle, and the project lock stays held because the run's cleanup is not confirmed.

## Failure behavior

- Invalid Python or agent paths fail settings updates; an empty value clears the setting.
- A `.cmd`/`.bat` agent program is accepted for the single CLI, Codex-native, and Claude-native modes but rejected for ACP sessions; use `node.exe` and an entry script for ACP.
- An invalid project folder, manifest, or lock prevents opening the project and leaves any previously open project unchanged.
- A database open failure prevents startup; a network service failure is returned to the calling command and resets the handle.
- If cleanup times out, the native shell shows an error dialog. Heron stays running, the project lock remains held, and the user can retry. The error names the affected work and the recovery: confirm that no leftover process remains, then end the Heron process and reopen. A probe or session with no re-checkable boundary cannot clear on retry.

## Verification

- `cargo test -p heron-desktop` covers startup state, settings, command adapters, plugin commands, run commands, and agent commands.
- The close regression test verifies that duplicate requests are rejected, an unconfirmed cleanup retains the lock even after the cancellation entry clears, confirmed cleanup allows exit, a model-catalog probe is canceled and awaited like a session, and a retained catalog probe or Agent session is released once its containment is confirmed empty. Separate tests check that close readiness distinguishes an in-flight project transition from registered work, that the prompt copy names running work but not a bare admission, and that an unconfirmed probe or Agent session hands its boundary to `AppState` and is released by a later close.
- Configuration and path changes should be checked against a temporary data directory, not the user's live data.
- `cargo test --workspace` plus `cargo clippy --workspace --all-targets -- -D warnings` is the full backend check.

## Related

- [Workspace project](project.md)
- [Plugins](plugins.md)
- [Execution](execution.md)
- [Storage](storage.md)
- [Agent](agent.md)
- [Network](network.md)
