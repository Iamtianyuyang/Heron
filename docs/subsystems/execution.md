# Execution

## Responsibilities

Validate a plugin run, prepare its inputs and provenance, launch the Runner subprocess, enforce timeout and cancellation, verify result artifacts, and persist execution and validation status. Execution status and validation status are separate facts.

## Boundaries

- Heron does not import or evaluate plugin code. It starts the declared Runner and verifies the outputs that Runner writes.
- A Runner exit code of zero only means the process ended normally. It does not establish a successful result or scientific correctness.
- **Known blocker:** the current executor only terminates the direct Runner process. A descendant can continue writing after cancellation, timeout, or normal parent exit, including after the project-run worker releases its active marker. Project-run lock safety is therefore not established.
- A Linux process group alone cannot contain a descendant that calls `setsid()`. In a local WSL2 Ubuntu 24.04 experiment, an unprivileged user/PID namespace stopped an escaped descendant when its namespace init terminated. A separate `systemd-run --user --scope` experiment created a scope, observed its cgroup populated, stopped the scope, and confirmed the escaped descendant was no longer active. Neither mechanism is integrated into the executor, and their availability and permissions vary by host; the cgroup hierarchy was not directly writable in that session. Neither process groups, namespaces, nor scopes make a Runner a security sandbox. Windows Job Objects also do not contain processes created through `Win32_Process.Create`; see Microsoft's [Job Objects documentation](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects).
- Validation checks compare declared metrics; passing them does not prove the method is correct.
- One worker holds the global run gate, so runs execute sequentially even when several are queued.

## Source of truth

- Run commands, staging, persistence, and server-side validation: [`commands/runs.rs`](../../src-tauri/src/commands/runs.rs).
- Subprocess lifecycle and result verification: [`heron-exec`](../../crates/heron-exec/src/lib.rs).
- Run protocol types: [`protocol.rs`](../../crates/heron-domain/src/protocol.rs).
- Stored run records: [Storage](storage.md).

## Runtime path

1. `start_run` discovers plugins, validates the requested parameters against the manifest, fills defaults, and creates a run directory under `data/runs/<run_id>`.
2. File parameters must reference a content-addressed input under `data/inputs/<sha256>/<filename>`. Heron verifies the hash, copies the file into the run directory as `inputs/<parameter>-<filename>`, and records its size and hash.
3. Heron resolves the plugin revision, summarizes the environment, computes an input hash, and writes `provenance.json` with plugin ID/version, revision and dirty state, parameters, files, and environment.
4. A `queued` row is inserted into SQLite. A worker thread acquires the global run gate, marks the run `running`, and calls `heron_exec::execute`.
5. The worker writes `run.json`, starts the Runner in the plugin root, redirects logs to `stdout.log` and `stderr.log`, and polls for exit every 50 ms. Cancellation kills the process; the manifest timeout kills it and records a failure.
6. After a normal exit, `verify_results` requires `result.json`, validates artifacts against declared outputs, confines artifact paths to the run directory, verifies that each artifact exists, and computes its SHA-256.
7. The worker stores artifacts only for a successful execution, evaluates `validation.checks`, sets `validation_status` to `passed`, `failed`, or `not_run`, and finishes the run record.
8. An attached event channel tails `events.jsonl` every 200 ms until the run leaves the cancellation registry.

## State and contracts

- Execution statuses are `queued`, `running`, `succeeded`, `failed`, `canceled`, and `interrupted`.
- Validation status is `not_run` unless execution succeeded; `passed`/`failed` reflect the declared metric checks only.
- On application startup, `running` rows become `interrupted`; `queued` rows resume. Closing the window while a run is active is blocked.
- The Runner receives `--config <run.json> --output <run_dir>` for Python. Executable runners receive only the declared placeholders. The working directory is the plugin root.
- `result.json` paths must be relative to the run directory. Artifacts are registered with size and SHA-256; later reads verify both.
- Inline artifact reads are limited to 20 MiB; exports are verified before being written.

## Failure behavior

- Invalid or unknown parameters fail before a run record is created.
- A missing executable, spawn failure, non-zero exit, timeout, or cancellation produces a failed or canceled outcome with logs preserved.
- Missing `result.json`, an invalid result manifest, a missing or escaped artifact, or a hash failure fails the run even when the process exited zero.
- A failed or canceled run records `validation_status = not_run`; validation is never inferred from execution alone.

## Verification

- `cargo test -p heron-exec -p heron-desktop` covers execution and run-command behavior.
- Run tests use temporary plugins and fake runners; they do not execute repository examples.
- `cargo test --workspace` is the full backend check.

## Related

- [Storage](storage.md)
- [Plugins](plugins.md)
- [Plugin protocol](../plugin-spec.md)
