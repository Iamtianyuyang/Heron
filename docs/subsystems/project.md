# Workspace project

## Responsibilities

Open and close an existing research project, validate its `project.yaml`, expose its file tree and UTF-8 text files read-only, remember recent project folders, and hold a per-project write lock while Heron has the project open.

## Boundaries

- Folders with a valid `project.yaml` open as projects, and a plain folder can be imported in place through the 导入文件夹 dialog: the internal `import_at` creates a minimal `project.yaml` (name from the folder) only when none exists and then opens it. Creation is exclusive and rejects a dangling manifest symlink or a path created concurrently. Import never moves, copies, or scaffolds anything, so an existing repository keeps its layout. The path-taking `import_project_at` and `create_project_at` IPC commands are compiled and registered in debug builds only, so the E2E harness can drive them without exposing them in release. Creating a new scaffolded project is supported; copying papers into a project, editing files, and theory associations are not implemented here.
- Project browsing commands are read-only. Heron writes only `theory/links.yaml` when the user saves associations and one user-confirmed Agent file proposal through `apply_agent_change`; it never applies a whole proposal set, generates a report, or commits. An agent adapter may also write through its own tools.
- The application data directory is not part of the project. Recent projects live in `config.json`; the project tree hides dotfiles, VCS metadata, virtual environments, and build output.
- The lock prevents a second Heron writer; it is not a security sandbox and does not control what a coding agent can write.

## Source of truth

- Manifest schema, fixed directories, and validation: [`parse_project_manifest`](../../crates/heron-domain/src/project.rs).
- Open, close, tree, and file reading: [`commands/project.rs`](../../src-tauri/src/commands/project.rs).
- Project Git summary: [`project_git_state`](../../crates/heron-store/src/lib.rs); it uses git2 and never spawns `git`.
- Project session, lock record, recent list, and configuration persistence: [`AppState`](../../src-tauri/src/state.rs).
- Association registry load/save and conflict checks: [`links.rs`](../../src-tauri/src/links.rs); schema and validation: [`heron-domain/links.rs`](../../crates/heron-domain/src/links.rs).
- Command registration and development example shortcut: [`src-tauri/src/lib.rs`](../../src-tauri/src/lib.rs), [`commands/mod.rs`](../../src-tauri/src/commands/mod.rs).

## Runtime path

1. `open_project` shows a folder dialog; `open_project_at` opens a path only when it canonicalizes to an entry in the recent-project list (the recent rows and the project switcher use it), and `open_example_project` opens `examples/ddpm-2d` in debug builds only. Each path ends in the internal `open_at`.
1a. `import_project` shows a folder dialog and calls the internal `import_at`, which canonicalizes the folder, refuses non-directories, writes `schema_version: "0.1"` with the folder name when `project.yaml` is missing (keeping any existing manifest untouched), and opens it through `open_at`. The generated manifest records `code_roots` inferred from top-level folders: `code/` when present, otherwise every top-level directory (skipping docs, tests, build/vendor folders) that contains a source file within four levels. The start screen's 导入文件夹 button uses this path. The path-taking `import_project_at` IPC command exists only in debug builds.
1b. `create_project` asks for the project name in the start screen, shows a folder dialog for the parent location, and calls the internal `create_at`, which validates the name (non-empty, at most 80 characters, no path separators or Windows-reserved characters, no control characters), refuses an existing target directory or a missing parent, creates the project folder with `code/`, `papers/`, `theory/`, `experiments/`, `research/`, and `data/`, writes a minimal `project.yaml`, and opens it through `open_at`. The path-taking `create_project_at` IPC command exists only in debug builds.
2. The folder is canonicalized, `project.yaml` is read with a 64 KiB limit, and the manifest must use schema version `0.1` with a non-empty name. Missing `code/`, `papers/`, `theory/`, `experiments/`, `research/`, or `data/` directories are reported but do not prevent opening.
3. `AppState::open_project` takes `.heron.lock` (an OS advisory lock, falling back to the pid scheme on filesystems without locks), replaces the previous session (releasing its lock), and records the project at the front of the recent list. Opening the same folder again is a no-op that refreshes its recent entry. Run-marker resolution and lock acquisition happen before the in-memory project mutex is taken, so a slow database, filesystem, or process probe does not block project lookups.
4. `get_project_tree` runs on a blocking worker, so opening a project never waits on the folder walk. It walks the folder depth-first, listing directories before files in a deterministic name order: case-insensitive, with the original name as a case-sensitive tiebreaker for names that differ only by case. Each directory is scanned incrementally with a bounded selection: at most 4,000 entries are retained in display order and the rest are compared and discarded, so a whole directory is never collected or sorted, and the walk stops descending once the budget is full. The walk descends at most 8 levels. An entry kept in the bounded selection is canonicalized and must stay inside the project root before it is listed or descended into, so a link that resolves outside is skipped. Hidden entries, symlinks, and runtime directories are skipped. Truncation is reported instead of failing when entries are dropped, when a depth-limited directory still has listable children, or when a directory cannot be read.
5. `read_project_file` accepts a safe relative path, canonicalizes it inside the project, and rejects escapes, non-files, unsupported extensions, non-UTF-8 content, and files over 2 MiB.
6. `get_open_project` re-reads the manifest and Git state. If the folder or manifest is no longer valid, the session is closed and the error is returned.
7. `apply_agent_change` holds the project transition lock across validation and writing, requires the displayed project root to match, checks the proposed old text, and publishes one file only after canonical parent/target checks. Paths with dot-prefixed components, `.heron*`, `.heron.lock`, and `project.yaml` (including case and Windows alias forms) are refused. Existing content equal to the proposed new text is an idempotent success.
8. `close_project` releases the lock and forgets the session. Desktop shutdown releases it after active-run cleanup is confirmed. See [Desktop shell](desktop-shell.md).

## Verification

- Rust tests create a project in a temporary parent, assert the six directories and a parseable `project.yaml`, and reject empty names, path separators, `..`, Windows-reserved characters, existing targets, and missing parents. An import test opens a plain folder (refused by `open_at` first), asserts the manifest is named after the folder and no scaffold directories appear, keeps an existing manifest, infers `src` as a code root while skipping an empty docs folder, keeps `code/` as the default when it exists, and rejects a file path. Domain tests parse and reject malformed `code_roots`.
- A real Linux window created `tmp/dev/created-check` through the debug-only `create_project_at` IPC, showed the six directories after reload, and opened the project automatically.
- The start screen form opened the native folder picker with the requested name; canceling the picker returned to the form without an error. Typing a path into the GTK picker could not be automated on this machine, so the dialog-driven creation is covered by the backend path above and the Windows checklist.
- Rust search tests cover case-insensitive hits with line numbers, short-query
  rejection, hidden-directory exclusion, binary-extension exclusion, and the hit
  limit. In the real window, searching `noise` listed `code/ddpm.py:48`;
  clicking that row closed the palette and left the code pane with the line chip
  and Monaco cursor on line 48.

## Search

`search_project(query, limit)` scans project text files case-insensitively in a
background thread. It enumerates one directory at a time, inspecting files as
they are yielded and queueing subdirectories, so a wide directory is not
materialized. Every inspected text file that is not excluded by policy counts
against the 1,200-file budget before its bytes are read or decoded, so
undecodable files still use the budget.
It skips hidden entries, VCS/build directories, symlinks, files over 2 MiB,
non-text extensions, and `theory/links.yaml`, whose registry metadata repeats
theory text. Each entry is canonicalized and must stay inside the project root
before it is read or descended into. Hits stop at `limit` (default 60, capped at
200) or after 1200 inspected files and return `{path, line, text}` with the
matching line trimmed to 300 characters. Hits are returned in filesystem
enumeration order, not a sorted path order: children are not sorted, files in a
directory are inspected as the filesystem yields them, and queued subdirectories
are visited after the current directory in last-in-first-out order. The query
must be 2–200 characters. The global palette debounces queries, lists 内容 rows
after regions and before path matches, and `navigation.openCode(path, line)`
opens the file and reveals the line through the theory panel's jump path.

## State and contracts

- `project.yaml` holds `schema_version`, `name`, an optional `description`, and an optional `code_roots` list (at most 16 safe relative directories, no duplicates, `code/` when omitted); unknown fields and unsupported schema versions are rejected. `schema_version` is compared exactly, so a whitespace-padded value is rejected, and YAML anchors and aliases are rejected from the parser event stream before deserialization. A created project starts with `schema_version: "0.1"` and an escaped quoted name.
- `ProjectView.code_roots` always carries the effective roots. `missing_dirs` keeps reporting the six scaffold directories but stops listing `code/` when the project's roots do not include it.
- A created project folder must not already exist; the parent must exist. Creation is not transactional beyond removing nothing it did not create: an interrupted creation can leave a partial folder that the user can delete and retry.
- The Git summary reports branch, short revision, and dirty state only when the project folder is the root of its own repository. A project nested inside another repository reports no revision. An unborn repository reports its symbolic branch (for example `main`) with no revision. It is read through libgit2 in `heron-store`, so repository-configured programs such as `core.fsmonitor`, which `git status` executes, never run when a project opens. Dirty means tracked modifications, matching `git status --porcelain --untracked-files=no`; untracked files do not make a project dirty.
- The project lock file is `.heron.lock` in the project root. Heron opens it and holds an OS advisory lock for the session (`flock` on Unix, `LockFileEx` on Windows); while holding it, it writes machine name, process ID, and start time in Unix seconds into the file. The OS lock decides ownership; the JSON record only describes the holder, and project content hashing ignores the lock file. Opening the lock path refuses a symlink, a file with more than one hard link, and any non-regular file such as a FIFO: the record is written through the opened handle, so it must not follow a planted link, share another inode, or block on a special file. On Unix the open is non-blocking for the same reason.
- A dead process's lock is released by the OS, so the next open simply locks the leftover file and overwrites its record; the primary path has no stale-takeover step. Before trusting an acquired handle, Heron verifies it still names the path (device and inode on Unix, volume serial and file index on Windows) and retries, bounded at 20 attempts with a 10 ms pause, when another process removed or replaced the file between open and lock. On close the file is removed while the lock is still held, then the lock is released; a removal failure is returned from `release_project` instead of hidden. Windows byte-range locks are mandatory, so another process cannot read the record while the lock is held and a blocked opener reports unknown holder details there; Unix `flock` leaves the record readable.
- On a filesystem without advisory locks (`ENOTSUP`/`EOPNOTSUPP` on Unix, `ERROR_INVALID_FUNCTION`/`ERROR_NOT_SUPPORTED` on Windows), the fallback publishes an exclusive record by writing a temporary file beside the lock, syncing it, and hard-linking it into place, so `.heron.lock` only ever names a complete record; a filesystem that also lacks hard links uses an exclusive create-and-write instead. It takes over a same-machine record when its process is gone (the Windows probe compares the `tasklist` image name with this executable, Linux compares `/proc/<pid>/comm`, and macOS and other Unix use `kill(pid, 0)`, so a reused pid can still look alive) and adopts a record naming this machine and this process. An empty or unparseable lock is refused, never removed, because it may be another process's record mid-publication; after a crash that leaves one, the user removes it by hand. That fallback still has a check-then-unlink window when two processes take over the same stale record at once, and its same-pid adoption cannot distinguish two openers that share one process; the advisory path does not have either limitation.
- Run recovery markers live under `<data_dir>/run-markers/`, keyed by a SHA-256 of the canonical root string already stored on the run row (no filesystem canonicalization), so startup and cleanup never depend on project write access and a deleted project root can still be recovered. A project run first persists its `queued` row, then writes and flushes the pending marker. The worker marks the row `running` before it launches a process. This order makes crash recovery unambiguous: a `queued` row never has a live process, while a `running` row with a pending marker may. Confirmed process cleanup writes a `.cleaned` receipt and then removes the pending marker; the receipt closes the crash window between "cleanup confirmed" and "marker removed". The pending marker is JSON naming the run ID and, on Linux, the transient scope unit that owns the process tree. Startup stops that unit and releases the marker only after the final unit state is inactive or absent with an empty control group; an unconfirmed stop leaves the marker in place, appends the reason to `recovery-error.log`, and marks the run `interrupted`. The marker, not the run row, is then the only blocker: opening the project is refused until the operator resolves it. At startup, only active rows returned by `active_project_runs` (queued or running) are visited: a `queued` row is settled by removing its pending marker, and a matching `.cleaned` receipt also settles the row. On open, any active row for the root blocks opening with the manual-cleanup message, and a pending marker without a matching receipt blocks even when no row matches it, so a marker whose run row is missing or terminal without a receipt stays blocking until the operator removes it.
- Startup processes each active project row independently and does not fail the application because a project root is missing, read-only, or the marker directory cannot be written. When a marker cannot be established, the row is deliberately left `running` rather than interrupted without evidence, and opening that project is refused by the active-row check. When startup could not establish the marker at all, the error names the run ID and the marker path: restore write access to the data directory and restart so Heron records the marker and interrupts the row. Then stop any remaining processes, delete the named file under `<data_dir>/run-markers/`, and remove the stale `.heron.lock` if present. Heron cannot prove cleanup of processes started outside its containment by external services.
- Recent projects are persisted newest first in `config.json`, deduplicated by path, and capped at 10. `list_recent_projects` adds `available`, which is true only when `project.yaml` still exists. A failed recent-list write does not fail opening the project; it emits one bounded log warning.
- `ProjectView` reports name, description, root, Git state, and missing fixed directories. Tree paths use `/` separators.

## Failure behavior

- A missing or invalid manifest, a folder that is not a directory, or a lock held by another live process fails the open command and leaves the previous session untouched. A leftover record without a live OS lock is not a conflict: the next open takes the lock and overwrites it.
- Tree and file commands fail with `请先打开一个项目` when no project is open.
- A file that escapes the project, is not a regular file, is too large, or is not supported text returns an error rather than a partial preview.
- An Agent proposal fails without writing when the project switched, the old text does not match, a missing file was proposed as an edit, the parent is missing or escapes, or the target is protected. New files are published without replacing a concurrently created target. Immediately before replacing an existing file, Heron re-reads it and aborts if it changed. An external editor can still change a file after that final re-read; that residual TOCTOU window is not a security sandbox.
- A lock conflict message names the holding machine, process, and start time when the platform lets the blocked opener read the record, and otherwise says the holder details are unknown; it always names the lock path. Removing a foreign or malformed lock is a manual user action.

## Verification

- `cargo test -p heron-domain` covers manifest parsing and rejection.
- `cargo test -p heron-desktop` covers opening, tree limits, path confinement, text limits, Git state, recent ordering and availability, lock conflicts, switching projects, and release on close and drop. Lock tests cover a second acquisition while an advisory lock is held, reacquisition after close, takeover of a dead-pid record without an OS lock, a record left by this process, identity mismatch retries after a replaced or unlinked path, the legacy foreign and fail-closed empty/malformed refusals, same-process adoption, the unsupported-lock branch leaving another process's empty lock in place, a non-regular (FIFO) lock file that must not block, the reported recent-write warning, a release that returns a lock-removal failure and does not block the next open, and the Windows image-name comparison (skipped when the fixture cannot spawn). Its Git state test opens a project with a marker-writing `core.fsmonitor` configured and asserts that opening it does not create the marker.
- `cargo test -p heron-store` covers tracked versus untracked changes, nested projects, detached and unborn HEAD, bare repositories, and missing folders; its `core.fsmonitor` fixture proves the script runs under the `git` CLI but not through `project_git_state`.
- Tests use temporary folders and isolated data directories; they do not open the user's live projects.

## Related

- [Agent](agent.md)
- [Desktop shell](desktop-shell.md)
