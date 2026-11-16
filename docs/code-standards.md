# Code standards

This document is the source of project-wide code standards. Add future standards here, with their scope and any references. Write project documentation in English.

## Scope and principles

These rules apply to project-owned code in every language. Third-party code and research materials retain their original structure and license; do not rewrite them solely to match these standards. A research example is not a Heron plugin. Plugins add external technologies and live under `plugins/`; examples live under `examples/`.

- Organize code around a clear responsibility. Keep related implementation and its tests close enough to find; separate source, configuration, tests, and generated artifacts by purpose.
- Define explicit interfaces between components. Keep implementation details private and dependencies directed toward the code they use; avoid cycles and unrelated cross-component imports.
- Put domain logic in its owning component. Keep entry points and transport adapters thin; avoid moving one-off logic into shared utilities.
- Add shared code only when it is genuinely shared. Make side effects, external dependencies, and ownership clear at component boundaries.
- Add a language-specific section here when the project adopts another language. Until then, apply these cross-language rules without imposing a framework or directory template.
- Check relevant architecture and protocol documentation before changing a subsystem. Update the documentation when the change makes it inaccurate.

## Rust

References: [Cargo](https://github.com/rust-lang/cargo) and [Rust API Guidelines](https://github.com/rust-lang/api-guidelines).

- Use the Cargo workspace for related crates. Keep each crate focused and declare its dependencies in Cargo; do not introduce circular dependencies.
- `heron-domain` is the shared core and must not depend on internal crates. `heron-index`, `heron-exec`, and `heron-store` may depend on `heron-domain`; `src-tauri` assembles and adapts them. Maintain dependency direction, not reverse dependencies.
- Keep Tauri commands thin: deserialize input, call the appropriate crate, and map errors. Keep business logic out of the command layer.
- Define shared DTOs and protocol types in `heron-domain` using serde and specta. Do not duplicate them for IPC.
- Default crate-internal modules and items to the narrowest appropriate visibility, typically `pub(crate)`. Expose the public API explicitly from `lib.rs`; do not use glob re-exports.
- Treat public APIs as commitments. Hide implementation details unless consumers need them, and expose fields when a type is intentionally a passive data structure.
- Each crate defines its own error enum using thiserror. Reserve `anyhow` for binary entry points.
- Do not block the UI thread with file I/O, SQLite, or subprocess waits; use async commands and `spawn_blocking` where applicable.

## Python

References: [Python Packaging User Guide](https://github.com/pypa/packaging.python.org) and [PyPA sample project](https://github.com/pypa/sampleproject).

- Group related functions and types into focused modules. Keep imports explicit, avoid circular imports, and separate reusable computation from CLI, I/O, and plotting entry points.
- For a distributable Python package, place importable code under `src/<package>/`, declare package metadata and dependencies in `pyproject.toml`, and keep tests separate. Test the installed package so local imports do not conceal packaging errors.
- Small research examples and standalone scripts do not need packaging or a forced `src/` layout. Keep code, experiments, and tests identifiable within their own project; do not couple examples to Heron's plugin protocol unless explicitly requested.
- Declare dependencies and provide a repeatable way to run tests or experiments. Do not make network downloads or accelerator hardware implicit requirements.

## Boundaries and execution

- APIs that accept file paths must take a restricted root and a relative path, canonicalize the result, and verify it stays inside the root.
- Do not execute commands through a shell or provide a general-purpose command execution interface. Spawn processes directly; Runner arguments must come from registered plugin protocols.

## Validation

Run checks appropriate to the changed code. For Rust workspace changes, use `cargo fmt --all -- --check`, `cargo test --workspace`, and `cargo clippy --workspace --all-targets -- -D warnings` when the environment supports them. Run Python tests for the affected package or example. Report any check that could not be run.
