# Storage

## Responsibilities

Persist run records and artifact metadata in SQLite, migrate older schemas, establish the plugin revision for provenance, and compute content and artifact hashes. File-system run directories hold the evidence; the database is an index over them.

## Local research snapshots

The desktop checkpoint commands lock project transitions, verify the open root and use the bounded workcopy scanner in `crates/heron-store/src/workcopy/snapshot.rs`. One SQLite file per canonical root lives in `research-snapshots/` under the local data directory. A sorted map of percent-encoded paths and SHA-256 content hashes describes a tree, including empty directories. The transaction reuses file bodies by hash and scans again before commit. A mismatch rejects the checkpoint. Capturing Git metadata never checks out a branch or executes a repository hook.

The scanner rejects links and skips hidden entries, runtime folders and common build output. Limits are 10,000 entries, 40 levels, 64 MiB per file and 256 MiB for the tree. Normal text previews have a separate 16 MiB limit. Excluded paths and unsaved edits are outside a snapshot. Preserve both the profile's WebView storage (research records) and this SQLite directory (source trees) before moving or clearing the profile. JSON reports alone cannot restore the file tree.

Before copying, the store validates the project-specific inventory and file contents. It only publishes to a new directory and writes the project manifest last. An interrupted output stays available for inspection. Local independent projects live under `research-copies/`. Reopening a copy uses the same recent-project gate as a normal open. Authorization and unrelated profile data stay with the original project.

## Boundaries

- `heron-store` does not execute plugins or decide validation outcomes. It stores what the command layer records.
- The database is an index, not the only copy of evidence. Run directories retain `provenance.json`, logs, events, results, and artifacts.
- Revisions describe plugin or project content. A dirty working tree is recorded explicitly; it must not be presented as a clean revision.
- Runtime data under `data/` is local state and is not committed.

## Source of truth

- SQLite schema, migrations, and run records: [`Database`](../../crates/heron-store/src/db.rs).
- Git revision, dirty detection, plugin and project content hashing, and SHA-256: [`revision`, `project_revision`](../../crates/heron-store/src/lib.rs).
- Run persistence and artifact verification: [`commands/runs.rs`](../../src-tauri/src/commands/runs.rs).
- Data directory resolution: [`default_paths`](../../src-tauri/src/lib.rs).

## Data layout

- The data directory contains `config.json`, `heron.db`, `runs/`, `inputs/`, and the network `library/`.
- `HERON_DATA_DIR` overrides the data directory. Debug builds default to the repository's `data/`; release builds use the application data directory.
- The plugins root is separate and is described in [Plugins](plugins.md).

## Schema and state

- `runs` stores the run ID, plugin ID and version, revision and revision kind, dirty flag, parameters JSON, input hash, environment summary, execution status, validation status, exit code, error, run directory, and created/started/finished timestamps.
- `artifacts` stores run ID, artifact name, relative path, byte size, and SHA-256. The pair `(run_id, name)` is unique.
- SQLite runs in WAL mode with foreign keys enabled. Every connection waits up to 5 seconds for a competing writer through SQLite's busy handler, pinned explicitly in `Database::connect`.
- `interrupt_active` changes `running` rows without a project root (plugin runs) to `interrupted` on application start. `queued` runs are resumed by the command layer. Project rows take a separate path: queued project rows are settled during startup marker recovery in `AppState::new` and are never resumed (only queued plugin rows are resumed, through `resume_queued`), while running project rows are interrupted per ID by `interrupt_project_run` after their marker is resolved.
- Listing runs is limited to the most recent 100 records and can be filtered by plugin ID. Startup recovery reads queued plugin rows through a separate query with no listing cap, oldest first, so an old queued run is still resumed.

## Migrations and compatibility

- The plugin rename migrated `module_id` and `module_version` columns to `plugin_id` and `plugin_version`, dropped the old `runs_by_module` index, and creates `runs_by_plugin`. The column introspection and every rename, drop, and add run inside one `BEGIN IMMEDIATE` transaction, so a second process opening the same data directory waits for the first opener to commit and then decides from the committed schema. A database left half-renamed by an older build is repaired when opened, and rows that existed before the rename keep their values.
- `Database::open` runs the migration before creating the current schema. A test opens a legacy schema and inserts a run through the current API.
- Changing a schema again requires a forward migration and a test starting from the previous schema; do not rewrite historical run directories.

## Revisions and hashes

- With a Git repository, the revision is the current HEAD commit. A plugin or project folder nested inside a larger repository records the enclosing repository's HEAD as its Git revision, with the dirty flag scoped to the folder, because the revision names the code state that produced the run. The project view's Git summary (`project_git_state`) reports branch and revision only when the folder is the worktree root, because a nested folder is not committed separately; the two behaviors intentionally differ. The dirty flag is scoped to the plugin or project directory and follows content, not runtime state: tracked modifications and untracked files under it mark the revision dirty; ignored files do not, and the project lock file `.heron.lock` never does.
- A Git status query that fails counts as dirty, so the project view never claims a clean tree from an error.
- Without a usable Git commit, the revision is a SHA-256 over the tree. The walk excludes `.git`, `__pycache__`, `target`, `node_modules`, `.venv`, and `venv` through the shared runtime-directory rule in `heron_domain::exclusions` (matched case-insensitively, so the hash and the symbol index share the runtime exclusions; the index additionally skips `tests/`), plus the runtime `.heron.lock`, and bounds directory depth (64), discovered files, discovered directories, per-file bytes, and total readable bytes. Plugin revisions use the strict plugin budget: 8,192 files, 8,192 directories, 2 MiB per file, 64 MiB total. Project revisions used as run provenance use a larger budget: 65,536 files, 65,536 directories, 256 MiB per file, 2 GiB total, because a project can hold datasets and build output. Each file is framed as its relative path, a tag, and its own digest, so a file that is present but unreadable or over the per-file cap keeps its path with a skip tag and does not hash like an absent file. Bytes read from such a file still count toward the total budget, so over-cap or unreadable files cannot bypass it; a project whose large files sum past 2 GiB fails `project_revision` and cannot start a run. A tree beyond a bound fails with one error naming the limit; a partial tree is never recorded as a complete revision.
- `project_runs::start` records `project_revision` for the project root; plugin commands and plugin runs use `revision`.
- Artifacts receive a SHA-256 at registration. Reads re-check both size and hash before display or export; a mismatch is an error.
- Inline artifact responses are limited to 20 MiB. Export paths use the same verification before writing.

## Failure behavior

- A database open, migration, or write failure is returned to the caller; run commands fail rather than pretending a record exists.
- A malformed or missing artifact read is an error; the database record is not silently repaired.
- A plugin missing from the current plugins root makes queued-run recovery fail that run with `plugin is no longer registered`.

## Verification

- `cargo test -p heron-store` covers run lifecycle storage, artifact storage, Git/content revisions, the legacy column migration (including row preservation), and a concurrent second opener that must read the first opener's committed schema.
- `cargo test -p heron-desktop` covers run persistence and artifact verification through the command layer.

## Related

- [Execution](execution.md)
- [Plugins](plugins.md)
