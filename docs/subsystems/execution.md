# Execution

## Responsibilities

Validate a plugin run, prepare its inputs and provenance, launch the Runner subprocess, enforce timeout and cancellation, verify result artifacts, and persist execution and validation status. Execution status and validation status are separate facts.

## Boundaries

- Heron does not import or evaluate plugin code. It starts the declared Runner and verifies the outputs that Runner writes.
- A Runner exit code of zero only means the process ended normally. It does not establish a successful result or scientific correctness.
- Linux runs require an accessible systemd user manager. Heron refuses to launch when `systemctl --user` is unavailable. It starts the runner inside a transient user scope with `KillMode=control-group` and `TimeoutStopSec=5s`, and treats the settled final scope state as authoritative: an inactive or absent unit with an empty cgroup confirms that no scope process remains, including runs too short to be observed when the launcher has exited normally. A stop request that races with the unit disappearing is not itself a failure; only a final state that still reports an active or populated scope, or an unreadable state, leaves cleanup unconfirmed. An unconfirmed plugin run is failed; an unconfirmed project run also remains blocked.
- On cancellation, timeout, or a launcher wait error Heron kills and reaps the `systemd-run` launcher before stopping the scope, closing the window in which a canceled launcher could still register its unit. Because a registration request can already be queued in systemd, confirmation keeps polling and stopping any unit that appears until the 12 s confirmation deadline, which outlasts `TimeoutStopSec=5s`. Once a scope has been observed, polling continues only for its final inactive state. An aborted run whose scope was never observed is **never** confirmed merely because the launcher exited: the outcome is failed, cleanup stays unconfirmed, and the error names the scope unit so a project run remains blocked until the operator resolves it.
- A Linux process group alone cannot contain a descendant that calls `setsid()`; a scope can stop such a descendant while it remains in the scope's cgroup. A local WSL2 Ubuntu 24.04 user-scope test exercised this behavior, but manager and scope availability vary by host. Scopes are not security sandboxes and cannot guarantee containment of processes launched outside the scope by an external service.
- Crash containment differs by platform. On Windows the Job handle is owned by the Heron process, so `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` terminates every member when Heron exits for any reason, including a crash, a panic abort, or a force-kill. On Linux the transient scope is owned by the systemd user manager, not by Heron, so it survives a crash: the scope unit name is persisted in the project run's pending marker at start, and startup recovery stops and verifies that unit before it classifies the run. A unit that is already gone counts as stopped; only an inactive or absent unit with an empty control group confirms cleanup. A confirmed stop releases the marker, so the run is classified `interrupted` and the project can be opened again. An unconfirmed stop keeps the marker and records the reason in `recovery-error.log`; the run is classified `interrupted`, and the marker, not the row, keeps the project blocked until the operator resolves it. Plugin runs have no marker; startup recovery stops their deterministically named scopes on a best-effort basis and records a stop it cannot confirm, but keeps nothing blocked because a plugin run owns no project lock.
- Scope unit names are derived from the run id (`heron-run-<run_id>.scope`), so a name persisted by an earlier process can only address the unit Heron created for that same run; it cannot match an unrelated systemd unit. Recovery validates the `heron-run-*.scope` shape before passing a persisted name to `systemctl`.
- Agent sessions use the same containment primitives, but they have no persisted boundary. On Windows a crash still kills their Job; on Unix they are process groups only, so a Heron crash leaves the group running and startup recovery does not stop it. The same residual gap applies to macOS. Heron does not use `PR_SET_PDEATHSIG`: the signal follows the parent thread, so a worker thread exiting while Heron lives would kill a healthy child.
- Windows runs create the runner inside a Job Object at process creation with `PROC_THREAD_ATTRIBUTE_JOB_LIST`, so no window exists in which the process is outside the job. The launcher passes explicit inherited standard handles and a quoted command line to `CreateProcessW`. On every exit path Heron terminates the job and requires `JOBOBJECT_BASIC_ACCOUNTING_INFORMATION.ActiveProcesses == 0` before reporting cleanup as confirmed; a project run also retains its project marker until then. A failed job query or termination leaves cleanup unconfirmed; a failed process creation is reported with its own cleanup query result. The Job creation, assignment, termination, and active-process query primitives live in [`heron-process`](../../crates/heron-process/src/lib.rs) and are shared with Agent session containment. A Job does not contain processes created through `Win32_Process.Create`; it is not a security sandbox.
- Other platforms refuse runs until their process cleanup is implemented. There is no fallback that kills only the direct Runner, so a plugin run's descendant lifecycle is guaranteed on the same platforms and by the same means as a project run's.
- Validation checks compare declared metrics; passing them does not prove the method is correct.
- One worker holds the global run gate, so runs execute sequentially even when several are queued.

## Source of truth

- Plugin run commands, staging, persistence, and server-side validation: [`commands/runs.rs`](../../src-tauri/src/commands/runs.rs).
- Project experiment startup, project-owned runs, marker handling, and artifact access: [`commands/project_runs.rs`](../../src-tauri/src/commands/project_runs.rs).
- Subprocess lifecycle and result verification: [`heron-exec`](../../crates/heron-exec/src/lib.rs).
- Shared platform containment primitives: [`heron-process`](../../crates/heron-process/src/lib.rs).
- Run protocol types: [`protocol.rs`](../../crates/heron-domain/src/protocol.rs).
- Stored run records: [Storage](storage.md).

## Runtime path

1. `start_run` discovers plugins, validates the requested parameters against the manifest, fills defaults, and creates a run directory under `data/runs/<run_id>`.
2. File parameters must reference a content-addressed input under `data/inputs/<sha256>/<filename>`. Heron verifies the hash, copies the file into the run directory as `inputs/<parameter>-<filename>`, and records its size and hash.
3. Heron resolves the plugin revision, summarizes the environment, computes an input hash, and writes `provenance.json` with plugin ID/version, revision and dirty state, parameters, files, and environment.
4. A `queued` row is inserted into SQLite. The plugin worker acquires the global run gate and creates a durable launch reservation under `data/plugin-launch-reservations/`. It calls `heron_exec::execute` only after the reservation exists and the row is marked `running`. After the `running` write commits, Heron best-effort removes the reservation; if removal fails, it reports the path to stderr and continues. If launch never reaches `running`, the reservation remains.
5. The worker writes `run.json`, starts the Runner in its root, redirects logs to `stdout.log` and `stderr.log`, and polls for exit. Plugin and project runs use the platform containment described above; project runs release their project-run marker only after cleanup is confirmed.
6. After a normal exit, `verify_results` requires `result.json`, validates artifacts against declared outputs, confines artifact paths to the run directory, verifies that each artifact exists, and computes its SHA-256.
7. The worker stores artifacts only for a successful execution, evaluates `validation.checks`, sets `validation_status` to `passed`, `failed`, or `not_run`, and finishes the run record. A completion write failure is reported to stderr and to `data/persistence-error.log` with the run ID.
8. An attached event channel polls `events.jsonl` every 200 ms. The cursor reads appended bytes, buffers a partial trailing line, and checks sequence continuity as it parses. When the worker exits, the relay drains the file and accepts a complete final event at EOF. This also ends delivery when unconfirmed cleanup keeps the run in the cancellation registry. A file that shrinks below the cursor or changes identity is read from byte zero, and the relay forwards only sequences it has yet to deliver. A corrupt line stops the relay after forwarding the valid prefix and reporting an error event.

## State and contracts

- Execution statuses are `queued`, `running`, `succeeded`, `failed`, `canceled`, and `interrupted`.
- Validation status is `not_run` unless execution succeeded; `passed`/`failed` reflect the declared metric checks only.
- Startup recovery differs by run kind. For plugin runs, `running` rows become `interrupted`; on Linux, recovery first stops and verifies any scope named for the run and records an unconfirmed stop in `recovery-error.log`. A `queued` row resumes only if recovery can verify that its launch reservation is absent; a remaining reservation means the launch never reached `running`, so recovery fails the queued row instead of retrying it, and skips execution even when that update fails. Project runs are never resumed: both `queued` and `running` project rows become `interrupted` after their recovery evidence is established, and an unresolved project row stays active and blocks that project (see [Workspace project](project.md)). For a `running` project row, recovery reads the pending marker first. On Linux a marker that names a scope is resolved only after that scope is stopped and verified empty, which also removes the marker through the normal cleanup receipt; a marker without a scope unit (the legacy format) cannot be verified, so the marker stays and keeps the project blocked. A missing marker is recreated without claiming that an earlier process tree is gone. The [desktop shell](desktop-shell.md) prompts before canceling active runs on window close.
- The Runner receives `--config <run.json> --output <run_dir>` for Python. Executable runners receive only the declared placeholders. The working directory is the plugin root.
- `result.json` is required and limited to 1 MiB (`MAX_RESULT_BYTES`); a larger file fails the run with `result.json 超过 1 MiB 限制`. Its paths must be relative to the run directory. Artifacts are registered with size and SHA-256; later reads verify both.
- Inline artifact reads are limited to 20 MiB; exports are verified before being written.
- Inline run-log reads return at most the last 64 KiB of a stream. The tail starts at a UTF-8 character boundary and is decoded lossily, so a multibyte or binary log cannot panic the reader; because lossy decoding can expand the result, the decoded tail is trimmed again to the same byte budget on a character boundary.
- Event snapshot reads are limited to 32 MiB (`MAX_EVENTS_BYTES`); a larger `events.jsonl` fails with `events.jsonl 超过 32 MiB 快照限制` instead of being read. The live cursor reads only appended bytes and buffers one partial trailing line, bounded at 8 MiB (`EVENT_LINE_LIMIT`, the same bound the agent runtimes use); a longer pending line stops the relay with `events.jsonl 单行超过 8 MiB 限制`. Delivery has no event-count cap. Replacement detection uses platform file identity where available. An in-place rewrite that fills the previous offset before the next poll can evade the length check.

## Failure behavior

- Invalid or unknown parameters fail before a run record is created.
- A missing executable, spawn failure, non-zero exit, timeout, or cancellation produces a failed or canceled outcome with logs preserved. If process cleanup cannot be confirmed, the outcome reports failure and the run stays registered, so window close keeps waiting for it instead of treating the run as settled; a project run also leaves its project blocked, see [Workspace project](project.md) for recovery.
- A reservation or `mark_running` failure prevents launch. The worker attempts to finish the row as `failed` with the cause. If the update also fails, the diagnostic goes to the application data log and stderr. If the log write fails, stderr includes both errors.
- Missing or oversized `result.json`, an invalid result manifest, a missing or escaped artifact, or a hash failure fails the run even when the process exited zero.
- A failed or canceled run records `validation_status = not_run`; validation is never inferred from execution alone.

## Verification

- `cargo test -p heron-exec -p heron-desktop` covers execution, persisted-scope recovery, and run-command behavior.
- Run tests use temporary plugins and fake runners; they do not execute repository examples.
- `cargo test --workspace` is the full backend check.

## Related

- [Storage](storage.md)
- [Plugins](plugins.md)
- [Plugin protocol](../plugin-spec.md)
