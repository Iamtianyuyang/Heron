# Storage

## Responsibilities

Persist run records and artifact metadata in SQLite, migrate older schemas, establish the plugin revision for provenance, and compute content and artifact hashes. File-system run directories hold the evidence; the database is an index over them.

## Boundaries

- `heron-store` does not execute plugins or decide validation outcomes. It stores what the command layer records.
- The database is an index, not the only copy of evidence. Run directories retain `provenance.json`, logs, events, results, and artifacts.
- Revisions describe the plugin content. A dirty working tree is recorded explicitly; it must not be presented as a clean revision.
- Runtime data under `data/` is local state and is not committed.

## Source of truth

- SQLite schema, migrations, and run records: [`Database`](../../crates/heron-store/src/db.rs).
- Git revision, dirty detection, content hashing, and SHA-256: [`revision`](../../crates/heron-store/src/lib.rs).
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
- `interrupt_active` changes `running` rows to `interrupted` on application start. `queued` runs are resumed by the command layer.
- Listing runs is limited to the most recent 100 records and can be filtered by plugin ID.

## Migrations and compatibility

- The plugin rename migrated `module_id` and `module_version` columns to `plugin_id` and `plugin_version`, dropped the old `runs_by_module` index, and creates `runs_by_plugin`. The rename runs in one transaction, and a database left half-renamed by an older build is repaired when opened.
- `Database::open` runs the migration before creating the current schema. A test opens a legacy schema and inserts a run through the current API.
- Changing a schema again requires a forward migration and a test starting from the previous schema; do not rewrite historical run directories.

## Revisions and hashes

- With a Git repository, the revision is the current HEAD commit. The dirty flag is scoped to the plugin directory: any Git status entry under it marks the revision dirty.
- Without a usable Git commit, the revision is a SHA-256 over sorted file paths and file bytes. `.git`, `__pycache__`, and `target` are excluded.
- Artifacts receive a SHA-256 at registration. Reads re-check both size and hash before display or export; a mismatch is an error.
- Inline artifact responses are limited to 20 MiB. Export paths use the same verification before writing.

## Failure behavior

- A database open, migration, or write failure is returned to the caller; run commands fail rather than pretending a record exists.
- A malformed or missing artifact read is an error; the database record is not silently repaired.
- A plugin missing from the current plugins root makes queued-run recovery fail that run with `plugin is no longer registered`.

## Verification

- `cargo test -p heron-store` covers run lifecycle storage, artifact storage, Git/content revisions, and the legacy column migration.
- `cargo test -p heron-desktop` covers run persistence and artifact verification through the command layer.

## Related

- [Execution](execution.md)
- [Plugins](plugins.md)
