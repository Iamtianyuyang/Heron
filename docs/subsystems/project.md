# Workspace project

## Responsibilities

Open and close an existing research project, validate its `project.yaml`, expose its file tree and UTF-8 text files read-only, remember recent project folders, and hold a per-project write lock while Heron has the project open.

## Boundaries

- Folders with a valid `project.yaml` open as projects, and a plain folder can be imported in place: `import_project_at` creates a minimal `project.yaml` (name from the folder) only when none exists and then opens it. Creation is exclusive and rejects a dangling manifest symlink or a path created concurrently. Import never moves, copies, or scaffolds anything, so an existing repository keeps its layout. Creating a new scaffolded project is supported; copying papers into a project, editing files, and theory associations are not implemented here.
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

1. `open_project` shows a folder dialog; `open_project_at` opens a known path, and `open_example_project` opens `examples/ddpm-2d` in debug builds only. Each path ends in the internal `open_at`.
1a. `import_project` shows a folder dialog and calls `import_project_at`, which canonicalizes the folder, refuses non-directories, writes `schema_version: "0.1"` with the folder name when `project.yaml` is missing (keeping any existing manifest untouched), and opens it through `open_at`. The generated manifest records `code_roots` inferred from top-level folders: `code/` when present, otherwise every top-level directory (skipping docs, tests, build/vendor folders) that contains a source file within four levels. The start screen's 导入文件夹 button uses this path.
1b. `create_project` asks for the project name in the start screen, shows a folder dialog for the parent location, and calls `create_project_at`, which validates the name (non-empty, at most 80 characters, no path separators or Windows-reserved characters, no control characters), refuses an existing target directory or a missing parent, creates the project folder with `code/`, `papers/`, `theory/`, `experiments/`, `research/`, and `data/`, writes a minimal `project.yaml`, and opens it through `open_at`.
2. The folder is canonicalized, `project.yaml` is read with a 64 KiB limit, and the manifest must use schema version `0.1` with a non-empty name. Missing `code/`, `papers/`, `theory/`, `experiments/`, `research/`, or `data/` directories are reported but do not prevent opening.
3. `AppState::open_project` acquires `.heron.lock`, replaces the previous session (releasing its lock), and records the project at the front of the recent list. Opening the same folder again is a no-op that refreshes its recent entry.
4. `get_project_tree` walks the folder depth-first, listing directories before files, and stops at 4000 entries or depth 8; it reports truncation instead of failing. Hidden entries, symlinks, and runtime directories are skipped.
5. `read_project_file` accepts a safe relative path, canonicalizes it inside the project, and rejects escapes, non-files, unsupported extensions, non-UTF-8 content, and files over 2 MiB.
6. `get_open_project` re-reads the manifest and Git state. If the folder or manifest is no longer valid, the session is closed and the error is returned.
7. `apply_agent_change` holds the project transition lock across validation and writing, requires the displayed project root to match, checks the proposed old text, and publishes one file only after canonical parent/target checks. Paths with dot-prefixed components, `.heron*`, `.heron.lock`, and `project.yaml` (including case and Windows alias forms) are refused. Existing content equal to the proposed new text is an idempotent success.
8. `close_project` releases the lock and forgets the session. Desktop shutdown releases it after active-run cleanup is confirmed. See [Desktop shell](desktop-shell.md).

## Verification

- Rust tests create a project in a temporary parent, assert the six directories and a parseable `project.yaml`, and reject empty names, path separators, `..`, Windows-reserved characters, existing targets, and missing parents. An import test opens a plain folder (refused by `open_at` first), asserts the manifest is named after the folder and no scaffold directories appear, keeps an existing manifest, infers `src` as a code root while skipping an empty docs folder, keeps `code/` as the default when it exists, and rejects a file path. Domain tests parse and reject malformed `code_roots`.
- A real Linux window created `tmp/dev/created-check` through the `create_project_at` IPC, showed the six directories after reload, and opened the project automatically.
- The start screen form opened the native folder picker with the requested name; canceling the picker returned to the form without an error. Typing a path into the GTK picker could not be automated on this machine, so the dialog-driven creation is covered by the backend path above and the Windows checklist.
- Rust search tests cover case-insensitive hits with line numbers, short-query
  rejection, hidden-directory exclusion, binary-extension exclusion, and the hit
  limit. In the real window, searching `noise` listed `code/ddpm.py:48`;
  clicking that row closed the palette and left the code pane with the line chip
  and Monaco cursor on line 48.

## Search

`search_project(query, limit)` scans project text files case-insensitively in a
background thread. It skips hidden entries, VCS/build directories, symlinks,
files over 2 MiB, non-text extensions, and `theory/links.yaml`, whose registry
metadata repeats theory text. Hits stop at `limit` (default 60, capped at 200)
or after 1200 scanned files and return `{path, line, text}` with the matching
line trimmed to 300 characters. The query must be 2–200 characters. The global
palette debounces queries, lists 内容 rows after regions and before path
matches, and `navigation.openCode(path, line)` opens the file and reveals the
line through the theory panel's jump path.

## State and contracts

- `project.yaml` holds `schema_version`, `name`, an optional `description`, and an optional `code_roots` list (at most 16 safe relative directories, no duplicates, `code/` when omitted); unknown fields and unsupported schema versions are rejected. A created project starts with `schema_version: "0.1"` and an escaped quoted name.
- `ProjectView.code_roots` always carries the effective roots. `missing_dirs` keeps reporting the six scaffold directories but stops listing `code/` when the project's roots do not include it.
- A created project folder must not already exist; the parent must exist. Creation is not transactional beyond removing nothing it did not create: an interrupted creation can leave a partial folder that the user can delete and retry.
- The Git summary reports branch, short revision, and dirty state only when the project folder is the root of its own repository. A project nested inside another repository reports no revision. An unborn repository reports its symbolic branch (for example `main`) with no revision. It is read through libgit2 in `heron-store`, so repository-configured programs such as `core.fsmonitor`, which `git status` executes, never run when a project opens. Dirty means tracked modifications, matching `git status --porcelain --untracked-files=no`; untracked files do not make a project dirty.
- The project lock file is `.heron.lock` in the project root and records machine name, process ID, and start time in Unix seconds.
- On the same machine, a lock whose process is no longer running is replaced. A lock from another machine or a malformed lock is refused with the holder information; the user must confirm no other Heron is writing before removing it.
- Run recovery markers live under `<data_dir>/run-markers/`, keyed by a SHA-256 of the canonical root string already stored on the run row (no filesystem canonicalization), so startup and cleanup never depend on project write access and a deleted project root can still be recovered. A project run first persists its `queued` row, then writes and flushes the pending marker. The worker marks the row `running` before it launches a process. This order makes crash recovery unambiguous: a `queued` row never has a live process, while a `running` row with a pending marker may. Confirmed process cleanup writes a `.cleaned` receipt and then removes the pending marker; the receipt closes the crash window between "cleanup confirmed" and "marker removed". On startup and on open, Heron clears a pending marker when the run is `queued`, has no row, or matches a receipt, and blocks a `running` or terminal row without that evidence.
- Startup processes each active project row independently and does not fail the application because a project root is missing, read-only, or the marker directory cannot be written. When a marker cannot be established, the row is deliberately left `running` rather than interrupted without evidence, and opening that project is refused by the active-row check. When startup could not establish the marker at all, the error names the run ID and the marker path: restore write access to the data directory and restart so Heron records the marker and interrupts the row. Then stop any remaining processes, delete the named file under `<data_dir>/run-markers/`, and remove the stale `.heron.lock` if present. Heron cannot prove cleanup of processes started outside its containment by external services.
- Recent projects are persisted newest first in `config.json`, deduplicated by path, and capped at 10. `list_recent_projects` adds `available`, which is true only when `project.yaml` still exists. A failed recent-list write does not fail opening the project.
- `ProjectView` reports name, description, root, Git state, and missing fixed directories. Tree paths use `/` separators.

## Failure behavior

- A missing or invalid manifest, a folder that is not a directory, a lock conflict, or an unreadable lock fails the open command and leaves the previous session untouched.
- Tree and file commands fail with `请先打开一个项目` when no project is open.
- A file that escapes the project, is not a regular file, is too large, or is not supported text returns an error rather than a partial preview.
- An Agent proposal fails without writing when the project switched, the old text does not match, a missing file was proposed as an edit, the parent is missing or escapes, or the target is protected. New files are published without replacing a concurrently created target. Immediately before replacing an existing file, Heron re-reads it and aborts if it changed. An external editor can still change a file after that final re-read; that residual TOCTOU window is not a security sandbox.
- A lock conflict message names the holding machine, process, and start time. Removing a foreign or malformed lock is a manual user action.

## Verification

- `cargo test -p heron-domain` covers manifest parsing and rejection.
- `cargo test -p heron-desktop` covers opening, tree limits, path confinement, text limits, Git state, recent ordering and availability, lock conflict, stale-lock takeover, switching projects, and release on close and drop. Its Git state test opens a project with a marker-writing `core.fsmonitor` configured and asserts that opening it does not create the marker.
- `cargo test -p heron-store` covers tracked versus untracked changes, nested projects, detached and unborn HEAD, bare repositories, and missing folders; its `core.fsmonitor` fixture proves the script runs under the `git` CLI but not through `project_git_state`.
- Tests use temporary folders and isolated data directories; they do not open the user's live projects.

## Related

- [Agent](agent.md)
- [Desktop shell](desktop-shell.md)
