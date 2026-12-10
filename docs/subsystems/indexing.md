# Indexing

## Responsibilities

Turn plugin source into symbols that the desktop shell can browse, and resolve theory and validation references written in function docstrings. The indexer is read-only and performs static checks; it does not execute plugin code.

## Boundaries

- Python symbols come from tree-sitter parsing. Line ranges are display locations, not stable identity.
- Theory and validation checks verify that a referenced file, heading, or test function exists. They do not prove that the theory describes the code or that the test covers the behavior.
- C/C++/CUDA indexing is a library capability. No current Tauri command consumes it.
- A parse failure fails the index for that plugin; it is not silently skipped.

## Source of truth

- Python symbols and link resolution: [`index_plugin`](../../crates/heron-index/src/symbols.rs).
- GitHub-style heading slugs: [`heading_slugs`](../../crates/heron-index/src/slug.rs).
- C-family functions: [`index_c_family`](../../crates/heron-index/src/c_family.rs).
- Command-facing stable IDs and caching: [`commands/plugins.rs`](../../src-tauri/src/commands/plugins.rs).

## Runtime path

1. `index_plugin` canonicalizes the plugin root, walks Python files while excluding `tests/`, `__pycache__/`, and `.git/`, parses each file, and collects functions and methods. Nested class names are prefixed as `Class.method`.
2. For each function, the first docstring expression is parsed for lines beginning with `Theory:` and `Validation:`. Multiple references are comma-separated.
3. A theory reference is split into path and optional `#anchor`. The file is resolved canonically, must stay inside the plugin root (symlink targets included), be at most 2 MiB, and exist; an anchor must match a heading slug or the literal anchor.
4. A validation reference is split into path and optional `::function`. The test file is resolved canonically, must stay inside the plugin root (symlink targets included), be at most 2 MiB, and exist; when a function is named, it must appear as a function definition in that file.
5. `commands::plugins::symbols` caches the result by plugin root and revision, and builds `stable_id` as `plugin_id::relative_path::qualified_name::revision`.

## State and contracts

- A symbol records its relative path, qualified name, start and end lines, docstring, theory links, and validation links.
- A link is `linked` or `unlinked` with a reason. Unsafe paths, missing files, and missing anchors or test functions produce `unlinked`; they do not fail the whole plugin.
- `stable_id` changes when the plugin ID, source path, qualified name, or revision changes. A moved function keeps its line-based display range but not its identity.
- The symbol cache is in-process and keyed by root plus revision; a changed plugin revision produces a fresh index.
- C-family indexing recognizes function definitions in `.c`, `.h`, `.cpp`, `.cc`, `.cxx`, `.hpp`, `.cu`, and `.cuh` files using C or C++ grammar. CUDA uses the C++ grammar approximation.

## Failure behavior

- A file-system or parser error fails `index_plugin` for that plugin.
- A missing or unsafe theory/test path, a reference that escapes the plugin root through a link, one over 2 MiB, a missing anchor, or a missing named test becomes `unlinked` with a reason; the symbol remains visible.
- An empty docstring or absent `Theory:`/`Validation:` lines produces no links.

## Verification

- `cargo test -p heron-index` covers heading slugs, linked symbols, missing anchors and tests, excluded test directories, C-family parsing, confined reference resolution, and the 2 MiB reference limit.
- `cargo test -p heron-desktop` covers command-facing symbol summaries and stable IDs through a temporary plugin fixture.

## Related

- [Plugins](plugins.md)
- [Plugin protocol](../plugin-spec.md)
