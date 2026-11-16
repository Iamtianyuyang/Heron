# AGENTS.md — Modular Architecture

Project documentation must be written in English, including new and updated documentation.

## Rust

```text
src-tauri/              # Thin shell: windows, command registration, state assembly
crates/
├── heron-domain/       # Protocol types, parameter models, and errors (shared core)
├── heron-index/        # tree-sitter indexing
├── heron-exec/         # Run state machine and Runner subprocesses
└── heron-store/        # SQLite, provenance, and hashes
```

**Dependency direction (enforced by Cargo at compile time)**

```text
src-tauri → heron-index ─┐
          → heron-exec ──┼→ heron-domain
          → heron-store ─┘
```

**Rules**

- `heron-domain` must not depend on internal crates; reverse and circular dependencies are forbidden.
- `src-tauri` commands are thin adapters: deserialize, call a crate, and map errors. Business logic belongs outside the command layer.
- Keep DTOs and protocol types in `heron-domain` (serde + specta); do not create duplicate models for IPC.
- Modules within a crate default to `pub(crate)`; explicitly `pub use` the public API in `lib.rs`, with no glob re-exports.
- Each crate defines its own error enum with thiserror; `anyhow` is allowed only in binary entry points.
- Blocking operations (file I/O, SQLite, and subprocess waits) must not block the UI thread: use async commands and `spawn_blocking`.
- APIs accepting file paths must take a restricted root and relative path, canonicalize the result, and verify that it remains inside the root.
- Never execute commands through a shell or provide a general-purpose command execution interface. Spawn processes directly and obtain Runner arguments only from registered module protocols.
