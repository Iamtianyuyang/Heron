# Storage

> **Migration target:** SQLite remains the small local database for the Rust + GPUI desktop app. Extend `heron-store` to own project-scoped blocks, links, notes, pins, revisions, migrations, and backups, with readable YAML/Markdown imports/exports and conflict checks. Preserve compatibility with older projects and snapshots. See [the migration reference](../migration/rust-gpui-sqlite.md).

## Responsibilities

The [background paper writer](#paper-block-writes) and the synchronous [`ProjectSession::create_region_link`](../../crates/heron-app/src/session/region_link.rs) helper both add a new region and its first link in [one SQLite transaction](../../crates/heron-store/src/workspace/region_link.rs), revision and undo group. The link must reference that region in the same document. Validation failures, existing IDs and stale revisions leave both the database and session registry unchanged. Successful edits update the sorted session records after commit, without writing `theory/links.yaml`.

Drawn PDF boxes use the smallest strictly enclosing active region on the same document, page and digest, unless the caller provides a valid parent. A new outer box adopts strictly enclosed user-drawn siblings in that same transaction. Equal and partially overlapping boxes remain independent. Existing descendants retain their immediate parents.

[`PdfAreaEdit`](../../crates/heron-app/src/session/pdf_area/mod.rs) captures the session generation, revision and affected subtree at pointer-down. Preview translates descendants in millionths of a page or checks a resize against the enclosing box and direct children without SQLite access. After PDF digest verification, a [background write](../../crates/heron-app/src/session/pdf_area/write.rs) holds the project lock and recaptures only affected regions. Geometry-only anchors hash the new area. Existing text anchors require a nonempty, contiguous [glyph selection](../../crates/heron-pdf/src/text.rs). An independent link quotation blocks the entire edit.

After `BEGIN IMMEDIATE`, the [writer](../../crates/heron-store/src/workspace/pdf_area.rs) checks revision, session lifetime and the verified file's size and modification time before journaling regions and attached link quotes together as `edit_pdf_area`. A replacement preserving both stamp fields after digest verification can escape detection. Code, margin positions and notes remain unchanged. The [receipt](../../crates/heron-app/src/session/tests/pdf_area/write.rs) requires the same generation, project lock and prior revision. It replaces affected records in memory and sorts only the span crossed by changed quotation keys. Geometry-only edits skip sorting.

New research checkpoint fingerprints bind the link and region IDs, document, page, digest, code anchor and saved line range independently of rectangle placement. A pre-migration coordinate fingerprint must match the current area or an unbroken series of applied `edit_pdf_area` journal entries on that page. Missing history cannot establish a legacy match.

## Paper block writes

The [paired desk queue](../../crates/heron-gpui/src/app/reading_pair/anchors/blocks/queue.rs) accepts overlapping **保留为块** or Enter confirmations and processes them in order. The [link writer](../../crates/heron-gpui/src/app/reading_pair/anchors/blocks/commit/link.rs) submits a new box with its first link (**关联代码** or **绑定参数**) or a connection between existing endpoints directly to the same `PaperBlockWrite` worker. Code block creation, rewiring, disconnection, box adjustment and history replay retain separate commit paths.

[Background verification](../../crates/heron-app/src/session/blocks/mod.rs) checks the PDF digest and, for a link, the source file hash and exact range. The [session](../../crates/heron-app/src/session/blocks/paper.rs) checks the generation and revision and plans nesting for new regions. After `BEGIN IMMEDIATE`, [`create_checked_paper_region`](../../crates/heron-store/src/workspace/region_link.rs) and [`connect_checked_blocks`](../../crates/heron-store/src/workspace/blocks.rs) check the revision and call the worker's guard to verify the live session and each file's length and modification time before insertion. A changed stamp rejects the transaction. The guard does not reread file contents, so a replacement preserving both values after verification can escape this check.

The new region, any adopted children and the optional first link share one revision and undo group. Connecting existing endpoints rechecks the stored endpoints and rejects duplicates before journaling just the new link. The [write guard](../../crates/heron-app/src/session/registry_write.rs) holds the project lock until the receipt is applied or dropped. `finish_pdf_block_write` checks the session, lock and prior revision and updates the affected records in sorted order. Selection runs as a separate background write outside registry history, suppressed if the caret or buffer changed. See the [session and lock tests](../../crates/heron-app/src/session/tests/pdf_area/blocks/paper.rs) and [nested quick-link tests](../../crates/heron-app/src/session/tests/pdf_area/blocks/quick_link.rs).

## Margin position writes

The [margin queue](../../crates/heron-gpui/src/app/reading_pair/margins/queue.rs) dispatches one [position write](../../crates/heron-app/src/session/margin.rs) at a time for the same session, registry revision, document and page. The row key combines the document path with `pdf-link-note:<link-id>` or `pdf-region-note:<region-id>`. Text edits use the existing note and summary commands. A drop or arrow key changes only the page-relative position. Home queues `MarginChange::Reset` only if the latest pending or stored placement is manual and belongs to this page. A second Home cannot enqueue another removal for that reset.

After acquiring the SQLite writer, [`upsert_checked_margin_position` and `remove_checked_margin_position`](../../crates/heron-store/src/workspace.rs) check the revision and session. A placement journals the new timestamped row. A reset journals the previous row and removes only that key, leaving automatic layout to the desk. Each successful change is one undo step. The shared lock guard protects the receipt. The session applies the returned row or deletion before the next write starts. The session and [canvas](../../crates/heron-gpui/src/app/canvas_input.rs) locate changed keys by binary search in document and note order. Undo and redo use the journal's affected position keys. See [receipt, restart and session lifetime tests](../../crates/heron-app/src/session/tests/margin.rs).

## Local associations and YAML

Normal edits and subsequent opens use `heron.db`. The [session](../../crates/heron-app/src/session.rs) initializes a project once per data directory and canonical project path. An existing `theory/links.yaml` seeds the registry on that first open. A project can start with no YAML. Moving the project or switching data directories can initialize a different registry.

The [file menu](../../crates/heron-gpui/src/app/shell.rs) asks before replacing local associations from YAML. Cancel is the default. A session or registry change invalidates the confirmation. The [store](../../crates/heron-store/src/workspace.rs) rejects a missing file on reimport before replacing rows or clearing history. Export writes a portable copy of associations. Manual export checks for external changes and preserves backups. The document tree and search skip the interchange file.

### Local snapshot contents

[Snapshot capture](../../crates/heron-store/src/workcopy/snapshot.rs) reads the registry, custom ports, bindings, margin geometry, PDF annotations and sticky notes in one read transaction on the project database. The snapshot database stores their serialized bytes by digest alongside the file blobs. The empty manifest key is reserved for this digest and cannot name a file. It participates in the snapshot ID and the second consistency scan. A missing, modified or malformed interchange file has no effect on capture. File counts and sizes describe the file tree only. The record blob has the same 64 MiB limit as an individual file.

Source rollback preserves the current annotations and associations. Forking a snapshot initializes an independent project from its frozen records in the same local profile. No undo history, YAML tracking state or credentials are inherited. Old file-only snapshots retain their original IDs and restore their original files for first-open compatibility. The project schema remains at version 15.

## Independent sticky notes

On a writable open, the [workspace migration](../../crates/heron-store/src/workspace.rs) backs up an older database containing runs, artifacts or workspace projects with `VACUUM INTO` before starting `BEGIN IMMEDIATE`. For v9 and v10 the sibling backups use `heron.db.pre-v9-<milliseconds>.bak` and `heron.db.pre-v10-<milliseconds>.bak` respectively, with a numeric suffix on collision. Backup failure stops the upgrade. Schema creation and the change to `user_version = 11` commit together. The v9 upgrade starts with an empty `workspace_stickies` table and preserves existing margin positions, including page zero, and their journal entries. [Read-only opens](../../crates/heron-store/src/db.rs) skip migration.

The [sticky writer](../../crates/heron-store/src/workspace/stickies/storage.rs) stores one body and one tagged anchor per `(project_key, id)`. See the [project contract](project.md#independent-sticky-notes) for verified paths, digest formats, coordinates and limits. The [paired inspector](desktop-shell.md#paired-comparisons-and-annotations) treats link notes and region summaries separately. Each create, edit, move or delete checks the registry revision and previous row, then commits the row and one `sticky` journal entry together. A cross-surface move changes only the anchor. A failed final endpoint or session check rolls back the revision, row and history. Undo requires the current row to match the recorded after-state. Redo requires the before-state, including an absent row when appropriate.

[Importing](../../crates/heron-app/src/session.rs) `theory/links.yaml` replaces regions, code blocks, links and evidence. It preserves the local sticky rows and clears the project's entire undo and redo history, including sticky changes. The session reloads the notes at the new revision. Export serializes the links registry only. The YAML file and its backups omit independent notes.

## Registry undo and redo

The [SQLite journal](../../crates/heron-store/src/workspace/history.rs) replays one group inside the writer transaction. Undo reads `before_json` in descending sequence order. Redo reads `after_json` in ascending order. A null payload deletes the record. Each decoded record must match its journal key, including both document path and note key for margin positions. Stale revisions, invalid payloads and key mismatches abort the group without advancing the revision.

After commit, `undo_with_changes` and `redo_with_changes` return the ordered `HistoryEntry` used by desktop selection and the final value or deletion for each affected key. The [session](../../crates/heron-app/src/session/history.rs) applies these values directly, keeping stored timestamps, registry schema and revision. Single edits use sorted insertion or deletion. A batch filters and sorts each affected collection once, without reloading the project from SQLite. Open, import and explicit reload still read the full registry. See [journal rollback tests](../../crates/heron-store/src/workspace/tests/history.rs) and [session equivalence tests](../../crates/heron-app/src/session/tests/history.rs).

## Reading pair preferences

Schema 11 adds [`workspace_reading_pairs`](../../crates/heron-store/src/workspace/preferences/pair.rs) with primary key `(project_key, document_path)` and cascading deletion from `workspace_projects`. Upgrading v10 preserves the existing sticky rows and journal and starts with an empty pair table. Each canonical project-relative PDF path stores its 64-character lowercase hexadecimal SHA-256 digest. Paired reading stores a distinct canonical project-relative `source_path` and `source_hash` containing `sha256:` followed by 64 lowercase hexadecimal digits. Two null source fields record an explicit return to paper-only reading. A partial pair is invalid.

The [session preference queue](../../crates/heron-app/src/session/preferences.rs) coalesces choices per document. A choice updates local reading preferences outside the registry revision, undo journal and YAML exchange. See [restoring a PDF](project.md#returning-to-a-pdf) for the difference between a missing row and an explicit choice.

## Reading preferences

[`workspace_reading_preferences`](../../crates/heron-store/src/workspace.rs) stores one optional row per project in the local profile. Schema 6 introduced `stroke_mode` with the `legacy values`（`../../frontend/src/lib/readingPreferences.ts`） `auto`, `focus`, `all` and `hidden`. Schema 7 added `split_ratio` (paper share, 0.1–0.9) and `collapsed_pane` (`paper`, `source` or null). The ratio retains the last expanded layout when a pane collapses. New projects and separate research copies default to automatic density and an even split with both panes visible. Opening a project leaves an absent preference row absent.

Schema 8 adds nullable integer sizes in logical pixels: `sidebar_width` (204–540) and `regions_height` (96–620). Null selects the default for that dimension. The migration backs up populated v5, v6 and v7 databases before upgrading and preserves existing preferences. A v7 named-column upsert changes only the wire and split fields, leaving the two new columns intact. Opening an older backup read-only does not migrate it.

The [session](../../crates/heron-app/src/session/preferences.rs) applies wire, split and sidebar changes immediately and issues at most one background `PreferenceWrite` at a time. Each [write](../../crates/heron-store/src/workspace/preferences.rs) saves all three choices in one transaction. `finish_preferences` ignores results from another session generation and dispatches only the latest combined choice. A failed final write restores the last persisted preferences and returns an error to the caller. A close request returns an error immediately while a write is pending. Project recency, registry revisions, undo and redo, document position, selection, project files and exports remain unchanged. See [migration and history tests](../../crates/heron-store/src/workspace/tests/preferences.rs) and [session isolation tests](../../crates/heron-app/src/session/tests/preferences.rs).

## Source draft recovery

Schema 9 adds [`workspace_source_drafts`](../../crates/heron-store/src/workspace/source_drafts/mod.rs) to the local profile. [Migration](../../crates/heron-store/src/workspace/tests/preferences.rs) backs up a populated v8 database and starts with an empty draft table. Legacy WebView drafts stay in their original profile. A row holds one source buffer's UTF-8 text, base file SHA-256, original encoding, relative display path and update time. The key combines project identity and normalized relative path, folded to lowercase on Windows. Opening the project lists paths only. Opening a file reads its own draft.

The [desktop queue](../../crates/heron-gpui/src/app/reading_pair/drafts/recovery/queue.rs) coalesces snapshots over 250 ms and converts the rope to text on a background worker. Only committed snapshots survive an abrupt exit. The [session](../../crates/heron-app/src/session/source_drafts/mod.rs) holds the project lock during each write. Preparing a newer write for that path invalidates its predecessor. The writer checks the session and token before committing an upsert or deletion. Stale writes roll back. Quotas allow 32 drafts and 64 MiB of UTF-8 text per project, up to 32 MiB per draft. Exceeding a quota rejects the write and preserves all existing rows.

Saving or discarding a buffer clears its row. Draft writes leave source files, exports, registry history, reading state and project recency unchanged. If the disk hash differs, the [editor](../../crates/heron-editor/src/document/recovery/mod.rs) blocks saving the recovered buffer, even after undo. A successful reload clears that guard. See [storage tests](../../crates/heron-store/src/workspace/source_drafts/tests.rs), [session tests](../../crates/heron-app/src/session/tests/source_drafts.rs) and [conflict tests](../../crates/heron-editor/src/document/recovery/tests.rs).

## Local research snapshots

The desktop checkpoint commands lock project transitions, verify the open root and use the bounded workcopy scanner in `crates/heron-store/src/workcopy/snapshot.rs`. One SQLite file per canonical root lives in `research-snapshots/` under the local data directory. A sorted map of percent-encoded paths and SHA-256 content hashes describes a tree, including empty directories. The transaction reuses file bodies by hash and scans again before commit. A mismatch rejects the checkpoint. Capturing Git metadata never checks out a branch or executes a repository hook.

The scanner rejects links and skips hidden entries, runtime folders and common build output. Limits are 10,000 entries, 40 levels, 64 MiB per file and 256 MiB for the tree. Normal text previews have a separate 16 MiB limit. Excluded paths and unsaved edits are outside a snapshot. Preserve both the profile's WebView storage (research records) and this SQLite directory (source trees) before moving or clearing the profile. JSON reports alone cannot restore the file tree.

Before copying, the store validates the project-specific inventory and file contents. It only publishes to a new directory and writes the project manifest last. An interrupted output stays available for inspection. Local independent projects live under `research-copies/`. Reopening a copy uses the same recent-project gate as a normal open. Authorization and unrelated profile data stay with the original project.

## Boundaries

- Revisions describe plugin or project content. A dirty working tree is recorded explicitly; it must not be presented as a clean revision.
- Runtime data under `data/` is local state and is not committed.

## Source of truth

- Legacy SQLite schema, migrations, and run records: [`Database`](../../crates/heron-store/src/db.rs).
- Git revision, dirty detection, plugin and project content hashing, and SHA-256: [`revision`, `project_revision`](../../crates/heron-store/src/lib.rs).
- Data directory resolution: the data-directory resolution in `heron-app`; the legacy `default_paths` in the removed Tauri `lib.rs` is gone.

## Legacy data layout and run storage

The following sections describe historical data and recovery behavior. The desktop no longer starts or resumes runs.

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

## Verification today

- `cargo test -p heron-store` covers run lifecycle storage, artifact storage, Git/content revisions, the legacy column migration (including row preservation), and a concurrent second opener that must read the first opener's committed schema.

## Archived references

- [Execution](execution.md)
- [Plugins](plugins.md)
