# Desktop shell

## Responsibilities

Assemble backend state, register Tauri commands, resolve data and plugin directories, persist settings, enforce single-instance and close behavior, and own long-lived services such as the database and network sidecar. The shell is an adapter layer; domain behavior belongs in `crates/`.

## Boundaries

- Commands deserialize input, call a crate, and map errors. They must not become the home of business logic.
- The shell does not implement plugin discovery, indexing, execution, storage, agent protocol, or network extraction; those live in their owning subsystems.
- There is currently no frontend in the repository. `export_bindings` targets `frontend/src/lib/bindings.ts`, and the development commands documented for the previous frontend are not usable until it is rebuilt.
- The shell creates the plugins directory at startup; it does not bundle plugins.

## Source of truth

- Application setup, command registration, bindings export: [`src-tauri/src/lib.rs`](../../src-tauri/src/lib.rs).
- Path resolution and settings persistence: [`default_paths`](../../src-tauri/src/lib.rs), [`AppState`](../../src-tauri/src/state.rs), [`commands/settings.rs`](../../src-tauri/src/commands/settings.rs).
- Command facade and network dispatch: [`commands/mod.rs`](../../src-tauri/src/commands/mod.rs).
- Error mapping: [`commands/error.rs`](../../src-tauri/src/commands/error.rs).

## Runtime path

1. `default_paths` selects the data directory (`HERON_DATA_DIR`, the debug repository `data/`, or the application data directory), the plugins root (`HERON_PLUGINS_DIR`, the debug repository `plugins/`, or `<data>/plugins`), and the optional `HERON_PYTHON`.
2. `AppState::new` creates the data and plugin directories, loads `config.json` (Python, agent, and recent projects), keeps only saved Python and agent paths that still exist, opens SQLite, and interrupts active runs left by a previous process.
3. Setup resumes queued runs, manages state, and registers a close handler. Closing is prevented while the cancellation registry has an active run; the window receives `close-blocked`.
4. A second application instance focuses the existing window instead of starting another backend.
5. Commands are registered through `tauri::generate_handler!`. Network commands dispatch to the lazy sidecar on a blocking worker; run commands use the run subsystem; agent commands use the agent subsystem.
6. Settings commands read and update the Python path, agent runtime, program, and arguments. Updates validate paths and persist `config.json`. Environment checks run the configured Python to report its version and import each declared dependency.
7. Project commands validate a manifest, acquire the project lock, keep the open session and recent list in `AppState`, and release the lock on close and shutdown. See [Workspace project](project.md).

## State and contracts

- `AppState` owns the data directory, plugins root, config path, database, run gate, cancellation registry, active ACP session, permission broker, optional network service, the open project session with its write lock, and the recent project list.
- Settings and recent projects share `config.json`. Configuration writes are serialized and replace the whole file from the current in-memory state; a failed write leaves the in-memory state unchanged.
- `CommandResult<T>` wraps a value or a `CommandError` with a message. Commands return errors rather than panicking on user input.
- Long-lived services are process-wide: SQLite is opened once, the network sidecar is lazy, only one run executes at a time, and only one ACP session may be active.
- The close guard is based on active run cancellation entries, not on queued database rows.

## Failure behavior

- Invalid Python or agent paths fail settings updates; an empty value clears the setting.
- A `.cmd`/`.bat` agent program is accepted for the single CLI, Codex-native, and Claude-native modes but rejected for ACP sessions; use `node.exe` and an entry script for ACP.
- An invalid project folder, manifest, or lock prevents opening the project and leaves any previously open project unchanged.
- A database open failure prevents startup; a network service failure is returned to the calling command and resets the handle.
- Closing during an active run is blocked; after the run leaves the registry, the close request can proceed.

## Verification

- `cargo test -p heron-desktop` covers startup state, settings, command adapters, plugin commands, run commands, and agent commands.
- Configuration and path changes should be checked against a temporary data directory, not the user's live data.
- `cargo test --workspace` plus `cargo clippy --workspace --all-targets -- -D warnings` is the full backend check.

## Related

- [Workspace project](project.md)
- [Plugins](plugins.md)
- [Execution](execution.md)
- [Storage](storage.md)
- [Agent](agent.md)
- [Network](network.md)
