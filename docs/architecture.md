# Architecture

## Processes and dependencies

```text
Frontend (to be rebuilt) → Tauri commands → src-tauri → heron-index / heron-exec / heron-store → heron-domain
                                                    ↓
                                              Runner subprocess (Python / executable)
```

- `heron-domain` defines `plugin.yaml`, parameters, Runner I/O, and validation rules; it has no internal crate dependencies.
- `heron-index` parses Python and C/C++/CUDA with tree-sitter; link validation performs static checks only.
- `heron-exec` launches a single Runner subprocess and manages timeouts, cancellation, and result validation; `heron-store` handles state persistence.
- `heron-store` maintains SQLite data, plugin revisions (Git or content hashes), artifact hashes, and export verification.
- `src-tauri` handles command adaptation, state assembly, single-instance behavior, dialogs, and close interception.

## Run lifecycle

1. `start_run` validates parameters and the plugin revision, creates `data/runs/<id>` and `provenance.json`, and records the run as `queued`.
2. A worker thread acquires the run gate in sequence, changes the state to `running`, and starts the Runner through `heron-exec`, collecting `events.jsonl` and logs.
3. The Runner must write `result.json`. The platform checks that artifacts exist, that their formats match, and that their SHA-256 hashes can be recomputed; a failed check prevents a success status.
4. The platform evaluates `validation_status` separately against `validation.checks`, and displays it separately from the execution status.
5. On startup, `running` runs become `interrupted` and `queued` runs resume automatically. Closing the window during a run requires confirmation.

## Data

- The application data directory contains `config.json`, `heron.db`, and `runs/`; use `HERON_DATA_DIR` to isolate development data.
