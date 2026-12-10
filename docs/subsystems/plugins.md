# Plugins

## Responsibilities

Discover on-disk plugins, validate their manifests and required files, and expose plugin metadata, theory, parameter definitions, symbols, and source to the desktop shell. A plugin adds external technology to Heron; it is not a research example.

## Boundaries

- Plugin code is not imported into the Tauri process. A plugin interacts with Heron only through its manifest and Runner protocol.
- Discovery reads immediate child directories of the plugins root. A directory without `plugin.yaml` is ignored; deeper nesting is not scanned.
- Research examples under `examples/` are not plugins and are never discovered here.
- Heron reads plugin content. Any writes to a plugin directory happen through separate user or agent actions, not through discovery.

## Source of truth

- Manifest, parameter, and discovery rules: [`PluginManifest`](../../crates/heron-domain/src/manifest.rs), [`discover_plugins`](../../crates/heron-domain/src/discovery.rs), [`ParameterSpec`](../../crates/heron-domain/src/parameters.rs), [`is_safe_relative`](../../crates/heron-domain/src/paths.rs).
- Read commands and symbol summaries: [`commands/plugins.rs`](../../src-tauri/src/commands/plugins.rs).
- Plugins root resolution and state: [`default_paths`](../../src-tauri/src/lib.rs), [`AppState`](../../src-tauri/src/state.rs).
- Protocol details: [Plugin protocol](../plugin-spec.md).

## Runtime path

1. `default_paths` chooses the plugins root: `plugins/` in a debug build, `<application data>/plugins/` in a release build, or the path in `HERON_PLUGINS_DIR`. `AppState::new` creates the directory.
2. [`discover_plugins`](../../crates/heron-domain/src/discovery.rs) canonicalizes the root, scans immediate child directories containing `plugin.yaml`, validates each manifest and its required relative files, rejects paths outside the root, and groups results by plugin ID.
3. A duplicate ID is reported as an error and none of the duplicates are listed. Bad manifests become per-plugin errors while valid plugins remain available.
4. `list_plugins` merges discovery errors with summaries. `get_plugin` returns theory, assumptions, parameter views, and validation test paths that are missing from disk. It reads the theory through a confined path, requires a regular file, and reads at most 2 MiB through one opened handle.
5. `get_plugin_symbols` delegates to the indexer and attaches the current plugin revision. It returns the symbol summaries plus the indexer's diagnostics. The symbol cache is keyed by the revision when the tree is clean and by the content hash when it is dirty, so an uncommitted edit is re-indexed. The content hash walks the plugin with the same 64 directory-level and 8,192 discovered-file bounds as the indexer and returns one error naming the limit when either is exceeded. Files that cannot be resolved or read are excluded from the hash; the indexer reports them as per-file diagnostics, so one unreadable file does not fail the command. `read_plugin_source` returns a text file range after a confined-path check, a text-extension check, a regular-file check, and a 2 MiB bounded read.

## State and contracts

- A manifest uses schema version `0.1`; its ID uses lowercase letters, digits, `.`, `_`, or `-`, starting with a letter or digit. The theory path must be a safe relative Markdown path.
- The Runner is `python` or `executable`. Python entries must be safe relative `.py` paths. Python dependencies are top-level import names matching `[A-Za-z_][A-Za-z0-9_]*`; at most 256 entries are allowed. Discovery reports invalid names at `runner.dependencies[i]`. The environment check passes each name as a process argument and looks up the module without importing it. Every probe is bounded to 10 s; a probe that exceeds the deadline stops the interpreter and fails the check with `Python 环境检查超时（10 秒）`.
- Executable arguments may use only `{config}`, `{output}`, and `{plugin_root}`. Heron spawns processes directly without a shell.
- Outputs accept `npz`, `png`, `gif`, and `json`. Validation checks compare named metrics using `lte`, `gte`, `lt`, `gt`, or `eq`; ordered comparisons require numbers, and equality also accepts booleans.
- Plugin IDs are the stable identity used by runs, revisions, and symbol IDs. Renaming an ID creates a different plugin from the store and run history's perspective.
- Plugin source reading is limited to `py`, `md`, `txt`, `toml`, `yaml`, `yml`, `json`, and `cfg` files.

## Failure behavior

- An unreadable root fails the list command. An unreadable or invalid plugin becomes an entry in `errors`; other plugins still load.
- A missing required file, unsafe relative path, duplicate ID, or path escaping the root is rejected during discovery.
- A missing, escaping, oversized, or non-regular theory file makes `get_plugin` fail; missing validation test files are returned in `missing_paths` rather than making discovery fail.
- Source reads reject escapes, unsupported file types, non-regular files, reversed ranges, and files whose bytes read exceed 2 MiB.
- A plugin tree deeper than 64 directory levels or wider than 8,192 discovered files fails the symbol command with one error naming the limit, because the revision hash runs before the indexer. A source file that cannot be resolved or read is skipped by the revision hash and reported by the indexer; the remaining symbols are still returned.

## Verification

- `cargo test -p heron-domain -p heron-desktop` covers manifest validation, discovery, duplicate IDs, path confinement, plugin commands, bounded reads that reject growth after open, dirty-cache refresh, link confinement through a directory junction, the directory-depth bound before indexing, and symbols surviving an unreadable source file.
- Plugin command tests build temporary plugin directories instead of depending on a repository example.

## Related

- [Plugin protocol](../plugin-spec.md)
- [Indexing](indexing.md)
- [Execution](execution.md)
