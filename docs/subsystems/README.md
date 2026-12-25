# Subsystem design references

These pages describe current backend responsibilities, runtime paths, state, and contracts. The target desktop stack is Rust + GPUI + SQLite; see [the migration reference](../migration/rust-gpui-sqlite.md). During migration, pages that name Tauri, Vue, or WebView describe the legacy baseline until their subsystem is ported. Start with the subsystem relevant to your task, then follow its source links to verify the implementation you change.

| Subsystem | Reference |
| --- | --- |
| Workspace project opening, file tree, text reading, recent projects, write lock | [Workspace project](project.md) |
| Plugin discovery, manifests, validation, and read commands | [Plugins](plugins.md) |
| Python and C-family symbol indexing, evidence links, stable IDs | [Indexing](indexing.md) |
| Theory regions, code anchors, bidirectional associations, AI draft partition (selection-scoped and duplicate-text review) | [Theory and code binding](theory-code.md) |
| Run lifecycle, Runner contract, cancellation, validation | [Execution](execution.md) |
| Project experiment manifests, project-scoped runs, run markers, recovery | [Project experiment runs](project-runs.md) |
| SQLite records, migrations, revisions, hashes, artifacts | [Storage](storage.md) |
| Local CLI and ACP agent integration | [Agent](agent.md) |
| Cross-agent long-term memory through Engram | [Memory](memory.md) |
| codebase-memory-mcp code structure and AI code location lookup | [Code memory](code-memory.md) |
| Go network sidecar, market search, skill library | [Network](network.md) |
| Desktop shell, window lifecycle, state, settings, close behavior (target: GPUI; current page: legacy Tauri baseline) | [Desktop shell](desktop-shell.md) |

A subsystem can span several crates, the desktop shell (GPUI after migration; Tauri in the legacy baseline), and the Go sidecar. Its reference describes the behavior those parts provide together; it does not need to list every function.

## Maintain a reference

Update the owning reference in the same change when a change alters a documented responsibility, interface, state transition, runtime path, compatibility rule, or failure behavior. An internal refactor that preserves these contracts does not require a prose change.

Keep each fact in one reference and link to it from agent instructions or other pages. Link to source files and named symbols rather than copying implementation details that change frequently. Explain field meanings and constraints that signatures alone do not express.

For a new reference, include the responsibilities and boundaries, source of truth, main runtime paths, state transitions, important constraints, and existing verification commands. Include failure and compatibility behavior where relevant. Document current behavior separately from proposed changes; the proposal belongs in its issue or commit description.

## Change and review notes

For each affected subsystem, explain the observable change with its trigger and before/after behavior. Include changes to interfaces, state, compatibility, and failure behavior when relevant. Link the affected reference, implementation, and verification evidence. State when a refactor preserves the documented behavior.

When reviewing a change, identify the affected runtime path, compare the claimed behavior with the base and head implementation, trace callers and state transitions beyond the changed lines, and check that the reference and source links still resolve. Report checks that were not run. A documentation update alone does not prove the implementation; tests and runtime evidence remain necessary for behavior changes.
