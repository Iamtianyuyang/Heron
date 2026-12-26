# Plugins (archived)

> This page records the retired desktop plugin and runner integration.

## Responsibilities

Discover on-disk plugins, validate their manifests and required files, and expose plugin metadata, theory, parameter definitions, symbols, and source to the desktop shell. A plugin adds external technology to Heron; it is not a research example.

## Boundaries

- Plugin code is not imported into the Tauri process. A plugin interacts with Heron only through its manifest and Runner protocol.
- Discovery reads immediate child directories of the plugins root. A directory without `plugin.yaml` is ignored; deeper nesting is not scanned.
- Research examples under `examples/` are not plugins and are never discovered here.
- Heron reads plugin content. Any writes to a plugin directory happen through separate user or agent actions, not through discovery.

## Source of truth

- Manifest, parameter, and discovery rules: [`PluginManifest`](../../crates/heron-domain/src/manifest.rs), [`discover_plugins`](../../crates/heron-domain/src/discovery.rs), [`ParameterSpec`](../../crates/heron-domain/src/parameters.rs), [`is_safe_relative`](../../crates/heron-domain/src/paths.rs).
- Read commands and symbol summaries: the Rust plugin service in `crates/heron-app`; the Tauri command module `commands/plugins.rs` was removed.
- Plugins root resolution and state: the data-directory resolution in `heron-app` and the GPUI shell's session state; the legacy `default_paths` in the removed Tauri `lib.rs` is gone.
- Protocol details: [Plugin protocol](../plugin-spec.md).

## Runtime path

1. `default_paths` chooses the plugins root: `plugins/` in a debug build, `<application data>/plugins/` in a release build, or the path in `HERON_PLUGINS_DIR`. `AppState::new` creates the directory.
2. [`discover_plugins`](../../crates/heron-domain/src/discovery.rs) canonicalizes the root, scans immediate child directories containing `plugin.yaml`, validates each manifest and its required relative files, rejects paths outside the root, and groups results by plugin ID. A symlinked or junctioned child directory is followed; its canonical target must still be inside the plugins root. The manifest is read once through a bounded handle (256 KiB), its parser event stream is walked to reject YAML anchors and aliases, and only then is it deserialized.
3. A duplicate ID is reported as an error and none of the duplicates are listed. Bad manifests become per-plugin errors while valid plugins remain available. A directory entry that cannot be read, inspected, or followed becomes one error entry and scanning continues.
4. `list_plugins` merges discovery errors with summaries. `get_plugin` returns theory, assumptions, parameter views, and validation test paths that are missing from disk. It reads the theory through a confined path, requires a regular file, and reads at most 2 MiB through one opened handle.
5. `get_plugin_symbols` delegates to the indexer and attaches the current plugin revision. It returns the symbol summaries plus the indexer's diagnostics. The symbol cache is keyed by plugins root and plugin id and holds at most 16 indexes, evicting the least recently used. A cache hit validates the plugin tree with a cheap signature — the number of walked files, the newest modification time, the largest file size, and a digest over each walked file's relative path and metadata — compares the repository `HEAD` commit through a reference read, and runs no plugin discovery, Git status query, or content hash. The signature walks every file outside the runtime directories, so an edit to a Git-ignored `.py` file the index reads produces a fresh index even though the Git dirty flag ignores it; a theory reference that points inside a runtime directory is not covered. When the signature changed or `HEAD` moved, a dirty Git tree or a non-Git tree is compared by content hash before re-indexing, while a clean Git tree re-indexes because its commit does not cover ignored files. The head comparison refreshes the revision embedded in `stable_id` after a commit, which changes no walked file. The content hash walks the plugin with the same 64 directory-level bound and with 8,192 discovered-file and 8,192 discovered-directory bounds, and returns one error naming the limit when any is exceeded. It skips the same runtime directories as the index (`.git`, `__pycache__`, `target`, `node_modules`, `.venv`, `venv`, matched case-insensitively) plus the runtime `.heron.lock`; `tests/` stays in the hash. Each file is hashed as its relative path, a frame tag, and its own digest, so a file that is present but unreadable or over the 2 MiB per-file cap keeps its path with a skip tag instead of hashing like an absent file. Only `.py` source candidates that the index reads produce index diagnostics; a hash-skipped Markdown or data file appears in the revision but not in `diagnostics`, so one unreadable source file does not fail the command. Exceeding the 64 MiB total content cap fails the command with one error naming the limit. `stable_id` is `plugin_id::relative_path::qualified_name::start_line::revision`, so two definitions of one name in a module keep distinct ids. `read_plugin_source` percent-decodes the indexer's path, re-checks the decoded value as a safe relative path, then applies the confined-path check, a text-extension check, a regular-file check, and a 2 MiB bounded read; a manifest theory path is resolved literally because manifests are not percent-encoded.

## State and contracts

- A manifest uses schema version `0.1`; its ID uses lowercase letters, digits, `.`, `_`, or `-`, starting with a letter or digit, and is at most 80 characters. The theory path must be a safe relative Markdown path.
- YAML anchors and aliases are not supported in `plugin.yaml`; a document that uses them is rejected with the file, marker, line, and column from the parser event stream, before serde sees it.
- The Runner is `python` or `executable`. Python entries must be safe relative `.py` paths. Python dependencies are top-level import names matching `[A-Za-z_][A-Za-z0-9_]*`; at most 256 entries are allowed. Discovery reports invalid names at `runner.dependencies[i]`. The environment check passes each name as a process argument and looks up the module without importing it. Every probe is bounded to 10 s; a probe that exceeds the deadline stops the interpreter and fails the check with `Python 环境检查超时（10 秒）`. `runner.timeout_seconds` must be at most 604800 (7 days); a larger value is a validation error.
- Executable arguments may use only `{config}`, `{output}`, and `{plugin_root}`. Heron spawns processes directly without a shell.
- Outputs accept `npz`, `png`, `gif`, and `json`. Validation checks compare named metrics using `lte`, `gte`, `lt`, `gt`, or `eq`; ordered comparisons require numbers, and equality also accepts booleans.
- Plugin IDs are the stable identity used by runs, revisions, and symbol IDs. Renaming an ID creates a different plugin from the store and run history's perspective.
- Plugin source reading is limited to `py`, `md`, `txt`, `toml`, `yaml`, `yml`, `json`, and `cfg` files.

## Failure behavior

- An unreadable root fails the list command. An unreadable or invalid plugin, including one whose linked directory cannot be followed, becomes an entry in `errors`; other plugins still load.
- A missing required file, unsafe relative path, duplicate ID, path escaping the root, or a YAML anchor/alias is rejected during discovery.
- A missing, escaping, oversized, or non-regular theory file makes `get_plugin` fail; missing validation test files are returned in `missing_paths` rather than making discovery fail.
- Source reads reject escapes, unsupported file types, non-regular files, reversed ranges, and files whose bytes read exceed 2 MiB.
- A plugin tree deeper than 64 directory levels or wider than 8,192 discovered files or 8,192 discovered directories fails the revision hash with one error naming the limit, because the revision hash runs before the indexer. A source file that cannot be resolved or read, or that is over the 2 MiB per-file cap, contributes its path and a skip tag to the revision; when it is a `.py` source candidate the indexer reports it as a per-file diagnostic, so the remaining symbols are still returned. A plugin whose readable files exceed the 64 MiB total content cap fails the revision with one error naming the limit.

## Verification

- `cargo test -p heron-domain -p heron-desktop` covers manifest validation, discovery, duplicate IDs, path confinement, plugin commands, bounded reads that reject growth after open, dirty-cache refresh, ignored-file refresh, commit refresh, index reuse after a metadata-only touch, cache eviction, percent-encoded and invalid-byte source paths, duplicate-definition stable IDs, link confinement through a directory junction, the directory-depth bound before indexing, and symbols surviving an unreadable source file. `cargo test -p heron-store` covers the revision bounds, including the discovered-directory, per-file byte, and total-byte limits, the shared runtime-directory exclusions, and that a file which is present but unreadable hashes differently from an absent one.
- Plugin command tests build temporary plugin directories instead of depending on a repository example.

## Related

- [Plugin protocol](../plugin-spec.md)
- [Indexing](indexing.md)
- [Execution](execution.md)
