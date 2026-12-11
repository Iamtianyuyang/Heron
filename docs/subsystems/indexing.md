# Indexing

## Responsibilities

Turn plugin source into symbols that the desktop shell can browse, and resolve theory and validation references written in function docstrings. The indexer is read-only and performs static checks; it does not execute plugin code.

## Boundaries

- Python symbols come from tree-sitter parsing. Line ranges are display locations, not stable identity.
- Theory and validation checks verify that a referenced file, heading, or test function exists. They do not prove that the theory describes the code or that the test covers the behavior.
- C/C++/CUDA indexing is a library capability. No current Tauri command consumes it.
- One unreadable, undecodable, oversized, or unparsable source file is skipped and reported as a diagnostic; it does not fail the index for that plugin. Directory-enumeration errors and exceeded count, total-byte, depth, or AST bounds fail the index with one error that names the limit and path.

## Source of truth

- Walk bounds, bounded reads, and file discovery: [`walk`](../../crates/heron-index/src/walk.rs). Percent-encoded relative paths, shared with the project tree/search and the content hash: [`paths`](../../crates/heron-domain/src/paths.rs).
- Python symbols and link resolution: [`index_plugin`](../../crates/heron-index/src/symbols.rs).
- GitHub-style heading slugs: [`heading_slugs`](../../crates/heron-index/src/slug.rs).
- C-family functions: [`index_c_family`](../../crates/heron-index/src/c_family.rs).
- Command-facing stable IDs and caching: [`commands/plugins.rs`](../../src-tauri/src/commands/plugins.rs).

## Runtime path

1. `index_plugin` canonicalizes the plugin root and discovers Python files (`.py` matched case-insensitively) with an explicit worklist. It skips the runtime and build directories shared with the revision hash — `.git/`, `__pycache__/`, `target/`, `node_modules/`, `.venv/`, and `venv/`, matched case-insensitively — plus `tests/`, which is index-only: the revision hash still covers `tests/` because a validation reference may read a test file there. Discovery enforces a directory-depth bound and a discovered-file bound. A candidate is canonicalized, must stay inside the plugin root, and must be a regular file before any read, so a FIFO or a directory link named like a source is reported and skipped. Results are sorted and deduplicated by canonical path. The desktop project tree in [`commands/project.rs`](../../src-tauri/src/commands/project.rs) applies the same containment rule to every entry it lists or descends into.
2. Each source file is read through one opened handle with `Read::take(2 MiB + 1)`; a file over the per-file cap is skipped with a diagnostic. Files that are not valid UTF-8 or fail to parse are also skipped with a diagnostic. Exceeding the total-source-byte cap fails the plugin with a bounded error naming the limit.
3. Parsed files are walked with an explicit worklist over module bodies and class bodies. Functions and methods are collected; nested class names are prefixed as `Class.method`. An AST-nesting or AST-node bound fails the index with a bounded error naming the path.
4. For each function, the first docstring expression is parsed for lines beginning with `Theory:` and `Validation:`. Multiple references are comma-separated. At most 32 references per symbol are resolved; the surplus is reported once per symbol.
5. A theory reference is split into path and optional `#anchor`. The file is canonicalized, must stay inside the plugin root (link targets included), must be a regular file, and is read with a 2 MiB byte cap. An anchor must match a heading slug or the literal anchor. Reads and slug sets are memoized by canonical path for one `index_plugin` call.
6. A validation reference is split into path and optional `::function`. The test file is resolved canonically, must stay inside the plugin root (link targets included), must be a regular file, and is read with a 2 MiB byte cap. When a function is named, it must appear as a function definition in that file. Reads and parsed function-name sets are memoized by canonical path.
7. `commands::plugins::symbols` caches the result per plugins root and plugin id, holding at most 16 indexes and evicting the least recently used. A cache hit validates the plugin tree with a cheap signature — the number of walked files, the newest modification time, the largest file size, and a digest over each walked file's relative path and metadata — compares the repository `HEAD` commit through a reference read (no status walk), and returns without plugin discovery, a Git status query, or a content hash. The signature walks every file outside the runtime directories, so it covers Git-ignored files and files under `tests/` that the index reads as references; a theory or validation reference that points inside a runtime directory is not covered. A changed signature or `HEAD` commit runs discovery and revision again: a dirty Git tree or a non-Git tree is compared by content hash before re-indexing, while a clean Git tree re-indexes because its commit does not cover ignored files. The head comparison is required because a commit changes no walked file and the signature excludes `.git/`, so without it the cached index would keep the previous revision in `stable_id`. The content hash walks the plugin with the same 64 directory-level bound plus 8,192 discovered-file and 8,192 discovered-directory bounds, and skips the same runtime directories as the index plus the runtime `.heron.lock`; `tests/` stays in the hash. A file the hash cannot resolve or read, or one over the 2 MiB per-file cap, keeps its path and a skip tag in the hash; only `.py` source candidates that the indexer actually reads produce index diagnostics, so a hash-skipped Markdown or data file appears in the revision but not in `diagnostics`. A plugin whose readable files exceed the 64 MiB total content cap fails the revision with one error naming the limit. `stable_id` is `plugin_id::relative_path::qualified_name::start_line::revision`.

## State and contracts

- `index_plugin` and `index_c_family` return `IndexResult` with `symbols` and `diagnostics`. A diagnostic carries the plugin-relative path and a reason.
- A symbol records its relative path, qualified name, start and end lines, docstring, theory links, and validation links.
- Relative paths use `/` separators. `%` and non-UTF-8 bytes in a file name are percent-encoded (`%25`, `%XX`) so distinct operating-system names stay distinct and stable; `read_plugin_source` percent-decodes the path and re-checks it before opening the file. The project tree and search return the same encoded form, the project read commands decode it, and the content-hash framing uses it.
- A link is `linked` or `unlinked` with a reason. Unsafe paths, missing files, non-regular files, and missing anchors or test functions produce `unlinked`; they do not fail the whole plugin.
- `stable_id` changes when the plugin ID, source path, qualified name, start line, or revision changes. Two definitions of one name in a module keep distinct ids because the start line is part of the id. A moved function keeps its line-based display range but not its identity.
- The symbol cache is in-process and holds at most 16 indexes, evicting the least recently used. It is keyed by plugins root and plugin id; an entry is reused only while the plugin tree signature matches and the repository `HEAD` commit is unchanged. The signature covers every walked file outside the runtime directories, including files Git ignores; a theory or validation reference that points inside a runtime directory is not covered. A hit runs no plugin discovery, Git status query, or content hash. A poisoned mutex is recovered rather than failing the command.
- The content hash that keys a dirty tree is computed by `heron_store::content_hash`. It skips the runtime directories with the same rule as the index (`heron_domain::exclusions`, matched case-insensitively), keeps `tests/` in the hash, and bounds its walk to 64 directory levels, 8,192 discovered files, and 8,192 discovered directories. Each file is framed as its encoded relative path, a tag, and its own digest, so a file that is unreadable or over the 2 MiB per-file cap keeps its path with a skip tag and the same tree hashes deterministically; two names that differ only in an invalid byte frame differently; exceeding the 64 MiB total content cap fails with one error naming the limit.
- Default bounds are 2 MiB per source or reference file, 8,192 discovered files, 64 MiB of total source per index, 32 references per symbol, 64 directory levels, 1,024 AST levels, and 4,000,000 AST nodes. Values live in `Limits` in `walk.rs`.
- C-family indexing recognizes function definitions in `.c`, `.h`, `.cpp`, `.cc`, `.cxx`, `.hpp`, `.cu`, and `.cuh` files using C or C++ grammar. CUDA uses the C++ grammar approximation.

## Failure behavior

- A source file that is oversized, not valid UTF-8, not a regular file, or unparsable is skipped with a diagnostic; the rest of the plugin is still indexed.
- A directory-enumeration error, or exceeding the discovered-file, total-source-byte, directory-depth, AST-nesting, or AST-node bound, fails the index with one error naming the limit and the plugin-relative path; no absolute plugin path is returned to the WebView.
- A missing or unsafe theory/test path, a reference that escapes the plugin root through a link, one over 2 MiB, a missing anchor, or a missing named test becomes `unlinked` with a reason; the symbol remains visible.
- An empty docstring or absent `Theory:`/`Validation:` lines produces no links.

## Verification

- `cargo test -p heron-index` covers heading slugs, linked symbols, missing anchors and tests, excluded test directories and their case variants, runtime-directory exclusions, class methods, C-family parsing, confined reference resolution, the 2 MiB reference limit, per-file skip diagnostics, file-count/total-byte/depth/AST bounds with plugin-relative error paths, reference caps and memoization, percent-encoded names, deduplication, directory-link confinement, plugin signatures, and FIFO reads under a bounded wait on Unix.
- `cargo test -p heron-store` covers the content hash: the 64-level directory bound returns a bounded error instead of overflowing a small thread stack, the discovered-directory, per-file byte, and total-byte bounds each fail with an error naming the limit, runtime directories are skipped case-insensitively, a present-but-unreadable file hashes differently from an absent one, and the project budget accepts a tree above the plugin file limit.
- `cargo test -p heron-desktop` covers command-facing symbol summaries and stable IDs (including duplicate definitions in one module), diagnostics with plugin-relative paths, bounded reads that reject growth after open, dirty-cache refresh, ignored-file refresh, commit refresh, no re-hash on an unchanged tree, index reuse after a metadata-only touch, cache eviction, percent-encoded and invalid-byte source paths, poisoned-cache recovery, link confinement through a directory junction, the depth bound before indexing, and symbols surviving an unreadable source file.

## Related

- [Plugins](plugins.md)
- [Plugin protocol](../plugin-spec.md)
