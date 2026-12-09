# Execution

## Responsibilities

Validate a plugin run, prepare its inputs and provenance, launch the Runner subprocess, enforce timeout and cancellation, verify result artifacts, and persist execution and validation status. Execution status and validation status are separate facts.

## Boundaries

- Heron does not import or evaluate plugin code. It starts the declared Runner and verifies the outputs that Runner writes.
- A Runner exit code of zero only means the process ended normally. It does not establish a successful result or scientific correctness.
- Linux project runs require an accessible systemd user manager. Heron refuses to launch when `systemctl --user` is unavailable. It starts the runner inside a transient user scope with `KillMode=control-group` and `TimeoutStopSec=5s`, and treats the settled final scope state as authoritative: an inactive or absent unit with an empty cgroup confirms that no scope process remains, including runs too short to be observed when the launcher has exited normally. A stop request that races with the unit disappearing is not itself a failure; only a final state that still reports an active or populated scope, or an unreadable state, leaves cleanup unconfirmed. Unconfirmed cleanup keeps the project blocked.
- On cancellation, timeout, or a launcher wait error Heron kills and reaps the `systemd-run` launcher before stopping the scope, closing the window in which a canceled launcher could still register its unit. Because a registration request can already be queued in systemd, confirmation keeps polling and stopping any unit that appears until the 12 s confirmation deadline, which outlasts `TimeoutStopSec=5s`. Once a scope has been observed, polling continues only for its final inactive state. An aborted run whose scope was never observed is **never** confirmed merely because the launcher exited: the outcome is failed, cleanup stays unconfirmed, and the error names the scope unit so the project remains blocked until the operator resolves it.
- A Linux process group alone cannot contain a descendant that calls `setsid()`; a scope can stop such a descendant while it remains in the scope's cgroup. A local WSL2 Ubuntu 24.04 user-scope test exercised this behavior, but manager and scope availability vary by host. Scopes are not security sandboxes and cannot guarantee containment of processes launched outside the scope by an external service.
- Windows project runs create the runner inside a Job Object at process creation with `PROC_THREAD_ATTRIBUTE_JOB_LIST`, so no window exists in which the process is outside the job. The launcher passes explicit inherited standard handles and a quoted command line to `CreateProcessW`. On every exit path Heron terminates the job and requires `JOBOBJECT_BASIC_ACCOUNTING_INFORMATION.ActiveProcesses == 0` before releasing the project. A failed job query or termination leaves cleanup unconfirmed; a failed process creation is reported with its own cleanup query result. A Job does not contain processes created through `Win32_Process.Create`; it is not a security sandbox.
- Other platforms refuse project runs until their process cleanup is implemented. Legacy plugin runs still terminate only the direct Runner, so their descendant lifecycle is not guaranteed.
- Validation checks compare declared metrics; passing them does not prove the method is correct.
- One worker holds the global run gate, so runs execute sequentially even when several are queued.

## Source of truth

- Plugin run commands, staging, persistence, and server-side validation: [`commands/runs.rs`](../../src-tauri/src/commands/runs.rs).
- Project experiment startup, project-owned runs, marker handling, and artifact access: [`commands/project_runs.rs`](../../src-tauri/src/commands/project_runs.rs).
- Subprocess lifecycle and result verification: [`heron-exec`](../../crates/heron-exec/src/lib.rs).
- Run protocol types: [`protocol.rs`](../../crates/heron-domain/src/protocol.rs).
- Stored run records: [Storage](storage.md).

## Runtime path

1. `start_run` discovers plugins, validates the requested parameters against the manifest, fills defaults, and creates a run directory under `data/runs/<run_id>`.
2. File parameters must reference a content-addressed input under `data/inputs/<sha256>/<filename>`. Heron verifies the hash, copies the file into the run directory as `inputs/<parameter>-<filename>`, and records its size and hash.
3. Heron resolves the plugin revision, summarizes the environment, computes an input hash, and writes `provenance.json` with plugin ID/version, revision and dirty state, parameters, files, and environment.
4. A `queued` row is inserted into SQLite. A worker thread acquires the global run gate, marks the run `running`, and calls `heron_exec::execute`.
5. The worker writes `run.json`, starts the Runner in its root, redirects logs to `stdout.log` and `stderr.log`, and polls for exit. Project runs use the platform containment described above and release their project-run marker only after cleanup is confirmed; legacy plugin runs still kill only the direct process on cancellation or timeout.
6. After a normal exit, `verify_results` requires `result.json`, validates artifacts against declared outputs, confines artifact paths to the run directory, verifies that each artifact exists, and computes its SHA-256.
7. The worker stores artifacts only for a successful execution, evaluates `validation.checks`, sets `validation_status` to `passed`, `failed`, or `not_run`, and finishes the run record.
8. An attached event channel polls `events.jsonl` every 200 ms. The cursor reads appended bytes, buffers a partial trailing line, and checks sequence continuity as it parses. When the run leaves the cancellation registry, the relay drains the file and accepts a complete final event at EOF. A file that shrinks below the cursor or changes identity is read from byte zero, and the relay forwards only sequences it has yet to deliver. A corrupt line stops the relay after forwarding the valid prefix and reporting an error event.

## State and contracts

- Execution statuses are `queued`, `running`, `succeeded`, `failed`, `canceled`, and `interrupted`.
- Validation status is `not_run` unless execution succeeded; `passed`/`failed` reflect the declared metric checks only.
- Startup recovery differs by run kind. For legacy plugin runs, `running` rows become `interrupted` and `queued` rows resume. Project runs are never resumed: both `queued` and `running` project rows become `interrupted` after their recovery evidence is established, and an unresolved project row stays active and blocks that project (see [Workspace project](project.md)). Closing the window while a run is active is blocked.
- The Runner receives `--config <run.json> --output <run_dir>` for Python. Executable runners receive only the declared placeholders. The working directory is the plugin root.
- `result.json` paths must be relative to the run directory. Artifacts are registered with size and SHA-256; later reads verify both.
- Inline artifact reads are limited to 20 MiB; exports are verified before being written.
- Event delivery has no event-count or file-size cap. Replacement detection uses platform file identity where available. An in-place rewrite that fills the previous offset before the next poll can evade the length check.

## Failure behavior

- Invalid or unknown parameters fail before a run record is created.
- A missing executable, spawn failure, non-zero exit, timeout, or cancellation produces a failed or canceled outcome with logs preserved. If project-run process cleanup cannot be confirmed, the outcome reports failure and the project remains blocked; see [Workspace project](project.md) for recovery.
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
