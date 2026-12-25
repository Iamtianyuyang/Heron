# Workspace project

## Responsibilities

Open and close an existing research project, validate its `project.yaml`, expose its file tree and supported text files for reading and guarded edits, remember recent project folders, and hold a per-project write lock while Heron has the project open.

## Boundaries

- Folders with a valid `project.yaml` open as projects, and a plain folder can be imported in place through the 导入文件夹 dialog: the internal `import_at` creates a minimal `project.yaml` (name from the folder) only when none exists and then opens it. Creation is exclusive and rejects a dangling manifest symlink or a path created concurrently. Import never moves, copies, or scaffolds anything, so an existing repository keeps its layout. The path-taking `import_project_at` and `create_project_at` IPC commands are compiled and registered in debug builds only, so the E2E harness can drive them without exposing them in release. Creating a new scaffolded project is supported. A library attachment writes a PDF only after confirmation. The project text writer validates the expected root and prior contents on each edit. See [Research desk](../research-desk.md).
- Project browsing commands are read-only. The desktop can save verified PDF copies, associations, edited source, Markdown, reference sidecars and approved change groups. See [MCP](../mcp.md) for the review and recovery protocol. The application never commits. An agent adapter may write through its own tools.
- The application data directory is separate from the project. The legacy desktop keeps recent projects in `config.json`. Ordinary dotfiles are visible in the tree. Internal state and runtime directories are filtered as described under [large source repositories](#large-source-repositories).
- The lock prevents a second Heron writer; it is not a security sandbox and does not control what a coding agent can write.

## Returning to a PDF

After a successful source choice, save or explicit **返回**, the [reading desk](../../crates/heron-gpui/src/app/reading_pair/resume/mod.rs) remembers the [per-PDF preference](storage.md#reading-pair-preferences) once the document digest is available. Reading positions still determine the page. With no preference, the existing selection and link rules apply. A matching paper-only choice takes priority over a saved link. Paper notes remain anchored to the verified PDF and page.

A paired choice can reopen a source without a region, link or code block. The reader checks the PDF digest and verifies the saved source path and byte hash. A valid selected link targeting a different source can take precedence after its own anchor check. Invalid identities require a fresh choice. The `two-restart check`（`../../tests/migration/reading-desk/windows/workbench/stickies/README.md`） exercises both choices independently.

## Independent sticky notes

SQLite workspace schema v10 adds `workspace_stickies` keyed by project and a 32-character lowercase hexadecimal ID. The [store](../../crates/heron-store/src/workspace/stickies/storage.rs) generates the ID from 16 random bytes. Each row contains one nonblank UTF-8 body of up to 4,096 bytes without NUL and one tagged JSON anchor. The byte limit applies to each body. Project open, reload and import read the full collection in ID order. Earlier margin positions, including page zero, retain their coordinate system. Independent notes require no region or link and leave source files, PDFs and `links.yaml` untouched.

Both [anchor variants](../../crates/heron-store/src/workspace/stickies/mod.rs) require a canonical encoded project-relative path of up to 32 KiB and a SHA-256 digest of the original bytes. Supply verified document information to the matching helpers. Missing verification or a mismatch hides the note at that location.

- `paper_v1` uses a PDF path, 64 lowercase hexadecimal digest digits, a one-based page within the verified page count and `x_ppm` and `y_ppm` in the inclusive range 0–1,000,000. Measure right and down from the page's top left in millionths of its width and height. The PDF reader supplies the page count. The session checks the header and digest and compares counts for moves within the same PDF.
- `source_v1` uses the editor's `sha256:`-prefixed lowercase hash and a one-based logical line and UTF-16 cursor column. The end of a line is valid, including an empty line. A position inside a surrogate pair is invalid. Local offsets measure thousandths of one line height, positive right and down, with absolute limits of 1,024,000 for `dx_milli` and 1,024 for `dy_milli`. Pass a clean verified hash to `matches_source` and pass `None` for dirty or unverified text.

Capture [`ProjectSession::sticky_stamp`](../../crates/heron-app/src/session/stickies/mod.rs) when a gesture starts. Use that same project, generation and registry revision for `prepare_sticky_change`. Run the prepared write off the UI thread. The [endpoint checks](../../crates/heron-app/src/session/stickies/verify.rs) read up to 16 MiB per source or 128 MiB per PDF and recheck file identity, metadata and session liveness before commit. Create, edit, move and delete each commit the row and its [registry history](storage.md#registry-undo-and-redo) together. A move between a PDF and source preserves the ID and body in one undoable step. Failed validation rolls back the write. Apply a successful receipt through `finish_sticky_write` only in the originating session at the expected revision. Reload committed state if a receipt has gone stale.

The [storage regressions](../../crates/heron-store/src/workspace/stickies/tests.rs) cover the v9 upgrade, page-zero history, rollback and access to a 4,097th note. The [session regressions](../../crates/heron-app/src/session/tests/stickies.rs) cover moves across surfaces after reopening, UTF-16 boundaries, changed files and stale receipts.

## Native project editor

The GPUI [single-file and paired readers](../../crates/heron-gpui/src/app/editor/mod.rs) share [`EditorDocument::open_project`](../../crates/heron-editor/src/document.rs). Pass the tree's encoded relative path, not a path assembled by the UI. The [directory context](../../crates/heron-app/src/files/directory/editor.rs) checks session lifetime, root, every component, runtime exclusions and the opened file handle. A reparse point, symlink, special file or link count other than one fails closed. Unix uses `O_NOFOLLOW | O_NONBLOCK`; Windows opens the reparse point itself for inspection. A single bounded read (16 MiB) supplies the decoded text, SHA-256 of the **original bytes**, length and encoding. Supported encodings are UTF-8 with or without BOM, BOM-marked UTF-16LE/BE and GBK. Do not reconstruct a file hash by re-encoding a preview.

[Content search](../../crates/heron-app/src/search.rs) and block verification share the [source decoder](../../crates/heron-app/src/files.rs). Like the editor, it consumes exactly one leading UTF-8, UTF-16LE or UTF-16BE signature from disk. A second U+FEFF is content. Search uses unsaved buffers verbatim, including any leading U+FEFF. This keeps zero-based character columns aligned with the editor when it checks the matched text before navigation.

`byte_len()` and `contains_crlf()` describe the last successful load or save. `snapshot()` shares the current Rope for background work; check document identity and revision before applying results. The [LF adapter](../../crates/heron-editor/src/document/lf/mod.rs) converts zero-based UTF-8 byte columns to scalar positions, rejecting byte splits and positions inside line endings. A full IME replacement can require scanning matching prefixes and suffixes; ordinary deltas need only the affected range. Never rebuild the whole LF view in a per-key handler.

For a component-owned editing session, call [`enable_component_mirror()`](../../crates/heron-editor/src/document/mirror/mod.rs) on a clean buffer with no history. A mixed LF/CRLF file, lone CR, VT, FF, NEL, line separator or paragraph separator stays on the original editor: a single LF view cannot round-trip those line boundaries across deletion and undo. Initialize the view from `lf_text()` once. Send one `apply_component_edits` batch per committed event, in application order, using zero-based `(row, byte column)` pairs against each preceding result and LF-only replacements. Invalid coordinates or unsupported separators roll back the entire batch. Resynchronize the view on rejection. Composition previews must not reach the file buffer.

The component alone owns undo/redo in this mode. The mirror keeps original line endings, a shared saved Rope and the bounds of the region that can differ. Equal length alone never marks the document clean. A save updates the comparison point, not the component history; keep the session's original CRLF policy even after deleting and saving the last line break. Reload retires the mirror and requires a fresh compatibility check. See [mirror regression cases](../../crates/heron-editor/tests/project/mirror.rs).

Save and reload use the original session context again. Save checks the original byte hash, syncs a temporary sibling and rechecks path, handle identity, length and modification time before atomic replacement. On Windows, close the checked target handle before replacing it. Only matching read-back bytes advance the saved marker. A conflict, closed session, redirected path or encoding error leaves the buffer available for recovery. These checks do not exclude a hostile concurrent writer between the final check and replacement. Verify with `cargo test -p heron-editor` ([project fixtures](../../crates/heron-editor/tests/project/mod.rs), [LF and selection fixtures](../../crates/heron-editor/src/document/lf/tests.rs)).

### Project sidebar

Read `ProjectSession::sidebar_layout()` for the latest requested sizes. When resizing or resetting one dimension, keep the other value from that layout and pass the result to `request_sidebar_layout`. A `None` dimension restores its default. The [shared preference queue](storage.md#reading-preferences) persists the request with wire and split choices outside the project directory. Only start a background write when the request returns one.

### Quick PDF links and parameter pairs

For independent blocks, connections, rewiring and quick links, [block verification](../../crates/heron-app/src/session/blocks/mod.rs) checks the raw file hash before decoding or testing the selection. An external edit therefore reports a stale file rather than an invalid variable name. The file hash includes every original byte, including the BOM. [Selection checks](../../crates/heron-app/src/session/blocks/selection.rs) normalize line breaks after decoding. See [first-line and rewiring tests](../../crates/heron-app/src/session/tests/pdf_area/blocks.rs).

For a new link from a PDF box to a clean editor selection, pass the region, link and editor's original file hash to [`ProjectSession::plan_region_link`](../../crates/heron-app/src/session/blocks/mod.rs). The region ID, paper path, heading and quote must agree. Run `BlockEdit::verify` on a worker. It checks the PDF digest, raw source hash and normalized selection text and hash at the recorded one-based UTF-16 columns. A preview may end at a UTF-8 boundary within 4,000 bytes; the hash still covers the full trimmed selection. New quick links reject a selection crossing or following VT, FF, NEL, U+2028 or U+2029: Ropey and LF-based anchors disagree on subsequent line numbers, even if the text repeats.

The [editor picker](../../crates/heron-editor/src/document/parameters/identifier.rs) and [verification](../../crates/heron-app/src/session/blocks/selection.rs) share Unicode `ID_Start` and `ID_Continue` rules, with `$` and `_` allowed throughout and ZWNJ and ZWJ allowed after the first character. A new explicit parameter needs both columns on one line and a complete name, not the next-line sentinel. [Existing anchors](../../crates/heron-editor/src/document/parameters/tests.rs) still accept `end_column: 1` for the remainder of the last line. Ordinary column selections can cover part of a name.

On reopening a single-line selection, [parameter resolution](../../crates/heron-editor/src/document/parameters/mod.rs) checks the full UTF-16 range, not the length of its saved preview. A truncated preview must be the longest UTF-8 prefix fitting 4,000 bytes. The editor hashes the full trimmed range in rope chunks, so changes beyond the preview invalidate the anchor without copying the line. A preview cannot stand in for an explicit variable name. Whole-line selections retain their wires; partial selections keep their paired numbers.

[`ProjectSession::plan_unpair`](../../crates/heron-app/src/session/blocks/wire.rs) requires a verified inline parameter. Ordinary disconnect and rewire plans still reject parameters. Verification checks legacy column selections and explicit identifier boundaries against the saved source, plus PDF identity and checkpoint references. The existing `disconnect_blocks` transaction transfers attached content only on confirmation. Removing the last reference preserves the exact anchor as one independent code block in the paper region's color unless that block already exists. Other links and the paper hierarchy stay intact. See [unpair and history tests](../../crates/heron-app/src/session/tests/pdf_area/blocks/wire/unpair.rs) and [checkpoint race coverage](../../crates/heron-app/src/session/tests/research_copy/checkpoint.rs).

`commit_block_edit` rechecks the session generation, project lock, registry revision and both files' lengths and modification times. This final metadata check cannot detect a concurrent replacement that preserves both values. A successful write groups the box, link and any reparented children into one undoable transaction. A rejected edit leaves the registry, nesting and history untouched. The lower-level `create_region_link` remains available for existing records without live file verification. See [quick-link regression cases](../../crates/heron-app/src/session/tests/pdf_area/blocks/quick_link.rs).

## Working copies

### Rust desktop: independent research copy

`ProjectSession::research_copy_context()` provides a background-safe [copy context](../../crates/heron-app/src/session/research_copy.rs). `preview()` returns a read-only plan with the destination, file count and byte count. Canceling creates neither a folder nor a snapshot. After confirmation, call `create(&plan)` on the current session's context. A closed or different session, changed registry revision, reading selection or file inventory, redirected folder, nested destination or occupied name blocks publication. Only switch sessions after success; creating the copy does not close the source.

The [copy publisher](../../crates/heron-store/src/workcopy/snapshot/research_copy.rs) uses the bounded working-copy walk below. It writes the accepted bytes to a new `<profile>/research-copies/copy-<timestamp>-<generation>` directory and records the same bytes in the copy's project-scoped snapshot database. The [workspace transaction](../../crates/heron-store/src/workspace/research_copy.rs) seeds a new project key with current regions, code blocks, links, evidence, margin geometry, document positions and selection, including unexported edits. Neither source nor copy YAML is rewritten. History, run records and permissions are not inherited. The transaction publishes `project.yaml` last; a write failure rolls back the recent-project entry. A partial directory or scoped database can remain for inspection.

Reopen the copy with the same profile. `research_copy_baseline()` looks up the project-bound marker; `ResearchCopyContext::baseline()` validates the original `entries` manifest and returns a `ProjectSnapshot` for `SnapshotContext::compare` and `read_pair`. Later checkpoints never replace the baseline. [Session tests](../../crates/heron-app/src/session/tests/research_copy.rs) verify carry-over, independent edits, stale confirmation and failed publication. [Store tests](../../crates/heron-store/src/workcopy/snapshot/research_copy/tests.rs) reject corrupted entries and foreign markers.

### Rust desktop: manual research checkpoints

Only explicit saves in a research copy append a [manual checkpoint](../../crates/heron-app/src/session/research_copy/checkpoint/mod.rs). Pass the displayed paper, one-based page, selected link, paired source path, clean editor's disk hash, reason and next step to `ResearchCopyContext::save_checkpoint` on a worker. Both text fields must contain 1–4096 UTF-8 bytes after trimming. The service checks the live project generation and registry revision, confirmed region and link, PDF digest, and saved file bytes. It never changes the link, note, reading position, source files or YAML.

Preview, save and resume use the [source block decoder](../../crates/heron-app/src/session/blocks/selection.rs) for the baseline, current file and saved checkpoint. It consumes one encoding signature and normalizes line endings before matching text. This keeps [first-line anchors and UTF-16 columns](../../crates/heron-app/src/session/tests/research_copy/checkpoint/bom.rs) aligned with the editor. File hashes and snapshots retain the original bytes, including any BOM and CRLF.

The [scoped SQLite store](../../crates/heron-store/src/workcopy/snapshot/research_copy/checkpoint.rs) appends a `research_checkpoints` row in the same transaction as the verified post-edit project snapshot. Each row retains its page and digest, region/link IDs, source path and post-edit line range, anchor fingerprint, reason, next step, baseline and snapshot IDs. Content hashes reuse identical files. Failed saves roll back both row and snapshot. Turning pages or capturing a regular snapshot does not change the latest manual checkpoint. `ProjectSession::has_research_checkpoint` checks existence without walking files. `resume_checkpoint` runs in the background and verifies the latest row, its saved source and the live paper and association, independently of the last-read page.

The [range resolver](../../crates/heron-app/src/session/research_copy/checkpoint/range.rs) adapts the legacy `researchResume.ts` saved range and `researchHistory.ts` resume logic. When saving, a change confined to the linked block takes precedence over searching for the old text elsewhere. This matters for DDPM, whose original lines 194 and 218 are identical. On return, unchanged file bytes keep the explicit range even if duplicated. Otherwise only an exact whole-line block unique in **both** versions can relocate. Only `Located` carries a range and current file hash; check that hash against the reloaded editor before highlighting. `Changed`, `Ambiguous`, `Unavailable` and `Stale` never authorize a code jump; `Stale` also blocks the paper jump. [Session tests](../../crates/heron-app/src/session/tests/research_copy/checkpoint.rs) cover edited lines, restart, relocation, duplicates, and invalidated associations.

### Legacy desktop: folder picker

The native `import_source_commit` command accepts a project identity, public repository and pinned commit. The [network sidecar](network.md) supplies filtered text and never writes the directory. Store validates every component, directory count, size and case collision before publishing into a new folder beneath the canonical project `code/` directory. Repeating an import leaves the existing copy alone, including after edits. The manifest in the local research profile tracks successful downloads separately from user-selected pins.

The native `research_copy` command uses a folder picker for each external directory. After the picker closes the command checks the active project under its transition lock. [The local copier](../../crates/heron-store/src/workcopy.rs) prepares bounded contents before creating an exclusive directory. It skips dot-prefixed entries, runtime folders, dist and build folders, rejects links or redirected paths during traversal and never runs Git hooks or scripts. It copies file contents without VCS history or permissions. The project manifest is published last in a fork. An interruption can leave a partial destination. The original is untouched. Review local data before sharing. This is a working copy, not a backup tool, filesystem snapshot or sandbox against a hostile concurrent writer.

## Documents and portable projects

- Knowledge libraries (the Tauri `knowledge.rs`, removed) are independent of project roots. Native pickers register a canonical directory and its catalog identity, or a single original PDF and its digest, in a profile-local registry. Data commands take the returned identifier. Each access rechecks the enrolled root, the bounded version-1 `heron-library.json` (16 MiB) or an exact `papers/<sha256>.pdf` (64 MiB), and file identity. Writes lock and compare the catalog version before atomic replacement. `Directory routing`（`../../frontend/src/lib/researchStore.ts`） scopes library papers, PDF bytes, notebooks, edition history and project sharing baselines to the selected library. Project-local work and the default library remain in place. Directory enrollment grants no external client access.
- [Writing media](../../crates/heron-store/src/paper.rs) verifies bounded raster bytes against their digest and derives the destination under `theory/media`. The desktop checks the project identity and holds the transition lock. The writer publishes media first, then a versioned reference index, then a guarded Markdown write. A failed write may leave unreferenced immutable files.
- [Project transfer](../../crates/heron-store/src/workcopy/snapshot/transfer.rs) compares the freshly scanned tree with the accepted preview. It copies those same bytes to a fresh destination and publishes `project.yaml` last. The renderer supplies a single component. The parent comes from a native folder picker or the profile's copy area. A stale tree or previous archive checksum aborts before publication.
- Metadata uses fixed paths in `.heron-archive`. The three lines of `manifest.txt` identify format, project tree and SHA-256 of `records.json`. The reader bounds each file and refuses symlinks and redirects. The archive reader never executes, follows or restores a path from JSON. The writer imports selected archive data only as read-only reference material. A divergent tree prompts review. A checksum failure blocks adoption. Local grants and rollback databases stay outside the archive.
- Check with `cargo test -p heron-store transfer_` and the isolated desktop scenarios `writing-assets` and `writing-transfer`.

## Source of truth

- Manifest schema, fixed directories, and validation: [`parse_project_manifest`](../../crates/heron-domain/src/project.rs).
- Open, close, tree, and file reading: the Rust project service in `crates/heron-app`; the Tauri command module `commands/project.rs` was removed.
- Project Git summary: [`project_git_state`](../../crates/heron-store/src/lib.rs); it uses git2 and never spawns `git`.
- Project session, lock record, recent list, and configuration persistence: the `heron-app` session; the legacy Tauri `AppState` is gone.
- Association registry load/save and conflict checks: the Rust links service in `crates/heron-app` (the Tauri `links.rs` was removed); schema and validation: [`heron-domain/links.rs`](../../crates/heron-domain/src/links.rs).
- Command registration and development example shortcut: the GPUI shell and `heron-app`; the legacy Tauri `lib.rs` and command registry were removed.

## Runtime path

1. `open_project` shows a folder dialog. `open_project_at` accepts a canonical entry in the recent-project list. `open_example_project` takes no path. On first use it stages the embedded `examples/ddpm-2d` files and four confirmed example associations together under the application data directory, then renames the complete directory to `ddpm-2d`. Subsequent opens reuse that writable copy in both debug and release builds. A redirected root, an unknown marker or a missing manifest fails without overwriting the directory. Each path ends in `open_at`. Opening the example never starts a run.
1a. `import_project` uses a native picker, confirms the canonical write location with branch, HEAD, modified and untracked status when available, then calls the internal `import_at`, which canonicalizes the folder, refuses non-directories, writes `schema_version: "0.1"` with the folder name when `project.yaml` is missing (keeping any existing manifest untouched), and opens it through `open_at`. The generated manifest records `code_roots` inferred from top-level folders: `code/` when present, otherwise every top-level directory (skipping docs, tests, build/vendor folders) that contains a source file within four levels. Individual top-level scripts also qualify by exact name, after eligible directories and within the 16-entry limit. Inferring a root-level file does not expose the entire folder as source. The start screen's 导入文件夹 button uses this path. The path-taking `import_project_at` IPC command exists only in debug builds.
1a.1. **从 Git 提交开始** is available before entering a project. A native selection (the removed Tauri `commands/checkout.rs`) identifies one primary, non-bare local repository for up to 20 minutes. It returns at most 40 revisions from HEAD and accepts a full local commit object ID. The parent directory requires a second picker. The native dialog identifies the new local branch, revision, source and destination. Cancellation adds no ref or directory. [Preflight](../../crates/heron-store/src/workcopy/checkout.rs) runs again after confirmation. It caps the selected commit at 10,000 entries, 48 directory levels, 64 MiB per file and 256 MiB total. Links, submodules, alternate object stores and incompatible names stop creation. [Git worktrees](https://git-scm.com/docs/git-worktree) share repository history. We supply a new branch to [libgit2](https://docs.rs/git2/0.20.4/git2/struct.WorktreeAddOptions.html) and do not invoke a Git executable, run [Git hooks](https://git-scm.com/docs/githooks), fetch missing objects, install dependencies or copy pending edits. Verify the checked-out branch and revision before importing. Metadata is shared, the main checkout remains independent. A write failure after creating the branch can leave a partial worktree. Inspect Git before retrying. Use local repositories you trust. Preflight cannot isolate concurrent filesystem changes. See `Windows smoke test`（`../../tests/e2e/research-worktree.mjs`）.
1b. `create_project` asks for the project name in the start screen, shows a folder dialog for the parent location, and calls the internal `create_at`, which validates the name (non-empty, at most 80 characters, no path separators or Windows-reserved characters, no control characters), refuses an existing target directory or a missing parent, creates the project folder with `code/`, `papers/`, `theory/`, `experiments/`, `research/`, and `data/`, writes a minimal `project.yaml`, and opens it through `open_at`. The path-taking `create_project_at` IPC command exists only in debug builds.
2. The folder is canonicalized, `project.yaml` is read through one opened handle with a 64 KiB cap on the read itself, and the manifest must use schema version `0.1` with a non-empty name. Missing `code/`, `papers/`, `theory/`, `experiments/`, `research/`, or `data/` directories are reported but do not prevent opening.
3. `AppState::open_project` takes `.heron.lock` (an OS advisory lock, falling back to the pid scheme on filesystems without locks), replaces the previous session (releasing its lock), and records the project at the front of the recent list. Opening the same folder again is a no-op that refreshes its recent entry. Run-marker resolution and lock acquisition happen before the in-memory project mutex is taken, so a slow database, filesystem, or process probe does not block project lookups.
4. `get_project_tree` runs on a blocking worker, so opening a project never waits on the folder walk. It walks the folder depth-first, listing directories before files in a deterministic name order: case-insensitive, with the original name in its encoded form as a case-sensitive tiebreaker for names that differ only by case. Each directory is scanned incrementally with a bounded selection: at most 4,000 entries are retained in display order and the rest are compared and discarded, so a whole directory is never collected or sorted, and the walk stops descending once the budget is full. The walk descends at most 8 levels. An entry kept in the bounded selection is canonicalized and must stay inside the project root before it is listed or descended into, so a link that resolves outside is skipped. Symlinks and runtime directories (`.git`, `.heron`, `.heron-ref`, `node_modules`, `__pycache__`, `.venv`, `.uv`, `target`, `dist`) are skipped; ordinary dotfiles and dot-directories such as `.gitignore`, `.github`, `.vscode` and `.env` are listed, while internal `.heron*` state and `.heron.lock` stay hidden. Truncation is reported instead of failing when entries are dropped, when a depth-limited directory still has listable children, or when a directory cannot be read. Every listed path is the entry's project-relative path joined with `/` and percent-encoded: `%` becomes `%25` and each byte of a name that is not valid UTF-8 becomes an uppercase `%XX`, so two operating-system names that differ only in invalid bytes stay distinct rows instead of collapsing to one replacement character.
5. `read_project_file` accepts the project-relative path in that encoded form (an ordinary unencoded path works too, because decoding leaves a `%` that is not followed by two hex digits literal). The path is percent-decoded before it is joined: a valid `%XX` escape becomes one byte, `%2F` and `%5C` are refused because they would introduce a separator, and empty, absolute, parent (`..`), and backslash components are refused. The decoded path is then canonicalized inside the project, and the command rejects escapes, non-files, binary content (NUL bytes or a high control-byte ratio), and files over 16 MiB. There is no extension allowlist: unknown, extensionless and dot-prefixed names open when their bytes are text. Text decoding lives in `text_file.rs` in the removed Tauri shell (its behavior now lives in the Rust project service): UTF-8, UTF-8 BOM, UTF-16 LE/BE BOM and legacy encodings detected by chardetng and decoded by encoding_rs are supported. `read_project_binary_file` reads PDF (64 MiB cap) and png/jpg/jpeg/webp/gif/bmp/ico images (20 MiB cap) with the same path contract and returns base64 over IPC. Paths that come from an agent suggestion are not re-encoded: an ordinary name decodes to itself, and a literal `%XX` sequence in an agent-supplied name is read as the encoded form. Both commands run on a blocking worker. Each read opens the file once, inspects the opened handle, and bounds the read itself (`take(cap + 1)`), so a file that grows after the check is rejected instead of being read to its new end and a file exactly at the cap is accepted. On Unix the open is non-blocking, so a FIFO swapped in after the check cannot block it; the opened handle is rejected as non-regular.
6. `get_open_project` re-reads the manifest and Git state. If the folder or manifest is no longer valid, the session is closed and the error is returned.
7. `apply_agent_change` holds the project transition lock across validation and writing, requires the displayed project root to match, checks the proposed old text, and publishes one file only after canonical parent/target checks. Paths with `.git`, `.heron*`, `.heron-ref`, `.heron.lock`, and any `project.yaml` component (including case and Windows alias forms) are refused; ordinary dotfiles such as `.gitignore` and `.github/workflows/ci.yml` are writable. Existing text is decoded with the shared text helper and saved with the same detected encoding and BOM, so UTF-16 or legacy files keep their encoding; unrepresentable edits are refused. Writes are capped at 16 MiB. Existing content equal to the proposed new text is an idempotent success.
8. `close_project` releases the lock and forgets the session. Desktop shutdown releases it after active-run cleanup is confirmed. See [Desktop shell](desktop-shell.md).

## Verification

- Rust tests create a project in a temporary parent, assert the six directories and a parseable `project.yaml`, and reject empty names, path separators, `..`, Windows-reserved characters, existing targets, and missing parents. An import test opens a plain folder (refused by `open_at` first), asserts the manifest is named after the folder and no scaffold directories appear, keeps an existing manifest, infers `src` as a code root while skipping an empty docs folder, keeps `code/` as the default when it exists, and rejects a file path. Domain tests parse and reject malformed `code_roots`.
- A real Linux window created `tmp/dev/created-check` through the debug-only `create_project_at` IPC, showed the six directories after reload, and opened the project automatically.
- The start screen form opened the native folder picker with the requested name; canceling the picker returned to the form without an error. Typing a path into the GTK picker could not be automated on this machine, so the dialog-driven creation is covered by the backend path above and the Windows checklist.
- Rust search tests cover case-insensitive hits with line numbers, short-query
  rejection, hidden-text inclusion, binary-content exclusion, unknown and
  legacy-encoded text files, and the hit limit. File tests cover
  extensionless and dot-prefixed reads/writes, UTF-16 and GBK round trips, the
  16 MiB cap, and internal path protection. In the real window, searching `noise`
  listed `code/ddpm.py:48`;
  clicking that row closed the palette and left the code pane with the line chip
  and Monaco cursor on line 48.
- Rust path tests cover the encoded form on Unix (an invalid byte in a file name
  is listed as `a%FF.py`, opens through `read_project_file`, and search reports
  the same path once; a literal `100%.py` lists as `100%25.py` and stays
  distinct from the invalid-byte name) and on Windows (an unpaired surrogate
  round-trips through `%XX`). Decoded `..` and `%2F` payloads, empty components,
  and backslash components are refused before the containment checks.

## Search

`search_project(query, limit)` scans project text files case-insensitively in a
background thread. It enumerates one directory at a time, inspecting files as
they are yielded and queueing subdirectories, so a wide directory is not
materialized. Every inspected text file that is not excluded by policy counts
against the 1,200-file budget before its bytes are read or decoded, so
undecodable files still use the budget.
It skips internal `.heron*` state, VCS/build directories, symlinks, files over
16 MiB, binary content, and `theory/links.yaml`, whose registry metadata
repeats theory text; ordinary hidden files and unknown extensions are searched.
The 16 MiB limit is a metadata fast path and also the bound of the read itself,
so a file that grows after the check is skipped instead of being read whole.
Text bytes are decoded with the shared text helper before matching. Each entry
is canonicalized and must stay inside the project root
before it is read or descended into. Hits stop at `limit` (default 60, capped at
200) or after 1200 inspected files and return `{path, line, text}` with the
matching line trimmed to 300 characters. `path` is the same percent-encoded
project-relative form the tree returns, so a hit can be passed back to the read
commands. Hits are returned in filesystem
enumeration order, not a sorted path order: children are not sorted, files in a
directory are inspected as the filesystem yields them, and queued subdirectories
are visited after the current directory in last-in-first-out order. The query
must be 2–200 characters. The global palette debounces queries, lists 内容 rows
after regions and before path matches, and `navigation.openCode(path, line)`
opens the file and reveals the line through the theory panel's jump path.

## Large source repositories

### Rust desktop: directory pages

On project open, GPUI prefers `HERON_DOCUMENT`, then the saved selection. Only when the selection row is absent does it [check the four newest reading positions](../../crates/heron-gpui/src/app/reading_progress/mod.rs). Candidates must be readable, independent project files within the reader's size limit. PDFs need a matching path and `%PDF-` header. Other candidates are Markdown, `.txt` and recognized source files. The normal reader still validates the content. If no candidate qualifies, try `theory/*.md`, then the initial root listing. This lets a paper reopen without an annotation or a synthetic selection.

[`ProjectSession::directory_context()`](../../crates/heron-app/src/session.rs) gives background workers a read-only root, session generation and weak session token. Call [`page(relative, cursor, cancelled)`](../../crates/heron-app/src/files/directory/mod.rs) with an empty path for the root and no cursor for a fresh listing. Each page has up to 1,000 direct children. `next` belongs to one directory and session. A missing cursor means the end. Closing the session, canceling a request or reusing a cursor across projects prevents that result from being applied. The UI also checks its request generation before displaying a response.

The [selector](../../crates/heron-app/src/files/directory/entries.rs) scans one directory, retaining at most 20,000 children in a bounded heap. Directories precede files. Lowercase name, original name and encoded path resolve ties. Pages share the sorted window, which stores only child names. A cursor past that window scans again for the next ordered range strictly after the last key. This reaches later entries without retaining an entire wide directory. A refresh starts a fresh scan after filesystem changes. `buffered_len()` reports the retained window size for cache eviction. The initial root scan tracks `preferred_file` across all candidates, preferring `README.md` regardless of case, then the first file without a `.yaml` suffix.

`child(relative, cancelled)` checks a known path directly, so revealing a deep selection needs no sibling scans. Paths use `/` and the [project encoding](../../crates/heron-domain/src/paths.rs). The service checks each component, rejects symbolic links and Windows reparse points, and verifies canonical containment. `skipped` counts failed entry reads for the current window, excluding normal filters such as runtime folders and the project lock. An unreadable directory returns an error. The synchronous compatibility listing for automatic pairing still accepts 5,000 valid entries and reports an incomplete listing on errors or overflow.

[Directory tests](../../crates/heron-app/src/files/directory/tests.rs) exercise a 20,001-file root, exact page boundaries, a cached page after a directory change, deep Unicode paths, cancellation, partial failures, redirection and project isolation.

### Legacy Tauri desktop

The reading desk's **全部文件** view uses `get_project_directory`.
The command lists only one real directory at a time,
in pages of at most 1,000 entries after a bounded 20,000-entry selection, with
no repository depth limit beyond the operating system's. Both it and the
legacy flat tree skip internal `.heron*` state, runtime folders and links while
listing ordinary dotfiles and hidden configuration directories.
Paths use the existing project-relative encoded form, so a directory row and a
search result can be passed directly to the project readers.

The frontend keeps loaded directory pages per scope and virtualizes rows at
28 px. A directory with exactly one directory child is drawn as a compact
chain, but every real segment remains a clickable breadcrumb. When multiple
children exist, indentation shows the branch. The renderer inspects only
folders represented near the viewport, with at most six queued inspection
reads at once; it does not walk the unopened repository to find chains.

`search_project_paths` walks project files on disk for quick open (`Ctrl+P`)
without building or persisting a full-repository index. It ranks exact names,
name prefixes, substrings, path substrings and subsequences; the existing
content search remains separate. The walk skips links and runtime directories,
includes hidden files and unknown extensions, stops after 30,000 files, and
reports that truncation rather than
silently presenting the result as exhaustive. A directory scope is optional.
Search visits file metadata without reading file contents. The reader's size
and text-format limits still apply when a result is opened.

Text files open regardless of extension or dot-prefix, including extensionless
files such as `Dockerfile` and `Makefile` and hidden files such as
`.gitignore` or `.github/workflows/ci.yml`. Known binary image formats open in a
read-only preview in the source pane; PDFs continue to use the theory reader.
Monaco loads its built-in language registrations (Python, C/C++/CUDA, Java,
JavaScript/TypeScript, Go, Rust, Ruby, PHP, SQL, and others) plus common editor
features: find and replace, folding, bracket matching, comment toggling, word
and line operations, and the JSON language worker. The editor still opens one
file at a time; it does not add a multi-root workspace or extensions (see
`Editor files verification`（`../../tests/e2e/README.md#code-structure-and-codebase-memory-mcp`）).

The **代码结构** view (`Ctrl+T`) shows the declaration outline of the open
source file. Its default provider is the local
[codebase-memory-mcp integration](code-memory.md), which covers Python,
TypeScript/JavaScript, Rust, Go, C/C++/CUDA and other languages through the
external index; the local indentation, keyword and syntax parser for Python,
TypeScript/JavaScript, Rust and Go remains the fallback while the index starts,
when the tool is unavailable, for files outside the index and for unsaved
editor text. The sidebar caption names the source (`结构来自 codebase-memory-mcp`
or `本地解析`). Names that do not fit the narrow navigation keep their complete
qualified name and source line in the row tooltip and accessible label. After a
jump the active declaration scrolls back into the outline. Unsupported
languages show an explanatory empty state; C/C++/CUDA explains the external
tool when it is unavailable.

The opt-in desktop check is documented under
`Large source repositories`（`../../tests/e2e/README.md#large-source-repositories`）.

## State and contracts

- `project.yaml` holds `schema_version`, `name`, an optional `description`, and an optional `code_roots` list (at most 16 safe relative directories or individual files, no duplicates, `code/` when omitted); unknown fields and unsupported schema versions are rejected. `schema_version` is compared exactly, so a whitespace-padded value is rejected, and YAML anchors and aliases are rejected from the parser event stream before deserialization. A created project starts with `schema_version: "0.1"` and an escaped quoted name.
- `ProjectView.code_roots` always carries the effective roots. `missing_dirs` keeps reporting the six scaffold directories but stops listing `code/` when the project's roots do not include it.
- A created project folder must not already exist; the parent must exist. Creation is not transactional beyond removing nothing it did not create: an interrupted creation can leave a partial folder that the user can delete and retry.
- The Git summary reports branch, short revision, and dirty state only when the project folder is the root of its own repository. A project nested inside another repository reports no revision. An unborn repository reports its symbolic branch (for example `main`) with no revision. It is read through libgit2 in `heron-store`, so repository-configured programs such as `core.fsmonitor`, which `git status` executes, never run when a project opens. Dirty means tracked modifications, matching `git status --porcelain --untracked-files=no`; untracked files do not make a project dirty.
- The project lock file is `.heron.lock` in the project root. Heron opens it and holds an OS advisory lock for the session (`flock` on Unix, `LockFileEx` on Windows); while holding it, it writes machine name, process ID, and start time in Unix seconds into the file. The OS lock decides ownership; the JSON record only describes the holder, and project content hashing ignores the lock file. Opening the lock path refuses a symlink, a file with more than one hard link, and any non-regular file such as a FIFO: the record is written through the opened handle, so it must not follow a planted link, share another inode, or block on a special file. On Unix the open is non-blocking for the same reason.
- A dead process's lock is released by the OS, so the next open simply locks the leftover file and overwrites its record; the primary path has no stale-takeover step. Before trusting an acquired handle, Heron verifies it still names the path (device and inode on Unix, volume serial and file index on Windows) and retries, bounded at 20 attempts with a 10 ms pause, when another process removed or replaced the file between open and lock. On close the file is removed while the lock is still held, then the lock is released; a removal failure is returned from `release_project` instead of hidden. Windows byte-range locks are mandatory, so another process cannot read the record while the lock is held and a blocked opener reports unknown holder details there; Unix `flock` leaves the record readable.
- On a filesystem without advisory locks (`ENOTSUP`/`EOPNOTSUPP` on Unix, `ERROR_INVALID_FUNCTION`/`ERROR_NOT_SUPPORTED` on Windows), the fallback publishes an exclusive record by writing a temporary file beside the lock, syncing it, and hard-linking it into place, so `.heron.lock` only ever names a complete record; a filesystem that also lacks hard links uses an exclusive create-and-write instead. It takes over a same-machine record when its process is gone (the Windows probe compares the `tasklist` image name with this executable, Linux compares `/proc/<pid>/comm`, and macOS and other Unix use `kill(pid, 0)`, so a reused pid can still look alive) and adopts a record naming this machine and this process. An empty or unparseable lock is refused, never removed, because it may be another process's record mid-publication; after a crash that leaves one, the user removes it by hand. That fallback still has a check-then-unlink window when two processes take over the same stale record at once, and its same-pid adoption cannot distinguish two openers that share one process; the advisory path does not have either limitation.
- Run recovery markers live under `<data_dir>/run-markers/`, keyed by a SHA-256 of the canonical root string already stored on the run row (no filesystem canonicalization), so startup and cleanup never depend on project write access and a deleted project root can still be recovered. A project run first persists its `queued` row, then writes and flushes the pending marker. The worker marks the row `running` before it launches a process. This order makes crash recovery unambiguous: a `queued` row never has a live process, while a `running` row with a pending marker may. Confirmed process cleanup writes a `.cleaned` receipt and then removes the pending marker; the receipt closes the crash window between "cleanup confirmed" and "marker removed". The pending marker is JSON naming the run ID and, on Linux, the transient scope unit that owns the process tree. Startup stops that unit and releases the marker only after the final unit state is inactive or absent with an empty control group; an unconfirmed stop leaves the marker in place, appends the reason to `recovery-error.log`, and marks the run `interrupted`. The marker, not the run row, is then the only blocker: opening the project is refused until the operator resolves it. At startup, only active rows returned by `active_project_runs` (queued or running) are visited: a `queued` row is settled by removing its pending marker, and a matching `.cleaned` receipt also settles the row. On open, any active row for the root blocks opening with the manual-cleanup message, and a pending marker without a matching receipt blocks even when no row matches it, so a marker whose run row is missing or terminal without a receipt stays blocking until the operator removes it.
- Startup processes each active project row independently and does not fail the application because a project root is missing, read-only, or the marker directory cannot be written. When a marker cannot be established, the row is deliberately left `running` rather than interrupted without evidence, and opening that project is refused by the active-row check. When startup could not establish the marker at all, the error names the run ID and the marker path: restore write access to the data directory and restart so Heron records the marker and interrupts the row. Then stop any remaining processes, delete the named file under `<data_dir>/run-markers/`, and remove the stale `.heron.lock` if present. Heron cannot prove cleanup of processes started outside its containment by external services.
- Recent projects are persisted newest first in `config.json`, deduplicated by path, and capped at 10. `list_recent_projects` adds `available`, which is true only when `project.yaml` still exists. A failed recent-list write does not fail opening the project; it emits one bounded log warning.
- `ProjectView` reports name, description, root, Git state, and missing fixed directories. Tree and search paths use `/` separators and the percent-encoded form described above; the read commands accept that form.

## Failure behavior

- A missing or invalid manifest, a folder that is not a directory, or a lock held by another live process fails the open command and leaves the previous session untouched. A leftover record without a live OS lock is not a conflict: the next open takes the lock and overwrites it.
- Tree and file commands fail with `请先打开一个项目` when no project is open.
- A file that escapes the project, is not a regular file, exceeds its cap (including a file that grows past the cap after the check), or contains binary/undecodable data returns an error rather than a partial preview.
- An Agent proposal fails without writing when the project switched, the old text does not match, a missing file was proposed as an edit, the parent is missing or escapes, or the target is protected. New files are published without replacing a concurrently created target. Immediately before replacing an existing file, Heron re-reads it and aborts if it changed. An external editor can still change a file after that final re-read; that residual TOCTOU window is not a security sandbox.
- A lock conflict message names the holding machine, process, and start time when the platform lets the blocked opener read the record, and otherwise says the holder details are unknown; it always names the lock path. Removing a foreign or malformed lock is a manual user action.

## Verification

- `cargo test -p heron-domain` covers manifest parsing and rejection.
- `cargo test -p heron-desktop` covers opening, tree limits, path confinement, text limits, Git state, recent ordering and availability, lock conflicts, switching projects, and release on close and drop. Text, image, and manifest reads accept a file exactly at the cap and reject cap+1 with the cap message; a handle opened small and then grown past the cap is rejected by the read, which never serves more than cap+1 bytes; search skips an over-cap file; and the unsupported-extension message no longer claims PDF reading is unavailable. A Unix fixture opens a FIFO without blocking. Lock tests cover a second acquisition while an advisory lock is held, reacquisition after close, takeover of a dead-pid record without an OS lock, a record left by this process, identity mismatch retries after a replaced or unlinked path, the legacy foreign and fail-closed empty/malformed refusals, same-process adoption, the unsupported-lock branch leaving another process's empty lock in place, a non-regular (FIFO) lock file that must not block, the reported recent-write warning, a release that returns a lock-removal failure and does not block the next open, and the Windows image-name comparison (skipped when the fixture cannot spawn). Its Git state test opens a project with a marker-writing `core.fsmonitor` configured and asserts that opening it does not create the marker.
- `cargo test -p heron-store` covers tracked versus untracked changes, nested projects, detached and unborn HEAD, bare repositories, and missing folders; its `core.fsmonitor` fixture proves the script runs under the `git` CLI but not through `project_git_state`.
- Tests use temporary folders and isolated data directories; they do not open the user's live projects.

## Related

- `Agent`（`agent.md`）
- [Desktop shell](desktop-shell.md)
