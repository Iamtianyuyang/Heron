# Plugin protocol (archived)

> This is the former runner contract. Research examples have their own tests and require no desktop plugin.

Plugins add external technologies to Heron. A plugin directory contains at least `plugin.yaml`, a theory document, and a Runner entry point. `plugin.yaml` is untrusted input: it is limited to 256 KiB, an oversized manifest is reported as a plugin load error, and YAML anchors and aliases are rejected from the parser event stream before deserialization. No plugins are bundled with the repository.

Manifest IDs use lowercase letters, digits, `.`, `_`, or `-`, starting with a letter or digit, and are at most 80 characters. `runner.timeout_seconds` must be greater than zero and at most 604800 (7 days); the desktop computes a deadline for it on every platform. Duplicate mapping keys keep the last value rather than failing the load; Heron's own writers never emit them, and rejecting them is deferred hardening.


```yaml
schema_version: "0.1"
id: example.numeric
name: Example numeric plugin
version: "0.1.0"
science:
  theory: theory.md
  assumptions: [external numeric package]
runner:
  kind: python            # python | executable
  entry: src/runner.py
  timeout_seconds: 600
  dependencies: [numpy]
parameters:
  iterations: { type: integer, default: 100, minimum: 1, maximum: 100000 }
  seed: { type: integer, default: 0, minimum: 0, maximum: 2147483647 }
outputs:
  - { name: result, format: png }
validation:
  tests: [tests/test_numeric.py]
  checks:
    - { metric: all_finite, op: eq, value: true }
```

## Parameter types

Supported types are `integer`, `number`, `boolean`, `string`, `enum`, and `file`. Numeric parameters support `minimum`/`maximum` or `exclusive_minimum`/`exclusive_maximum`. `unit` is for display only; when `required` is omitted, it is inferred from whether a `default` exists.

A `file` parameter declares a `format` (file extension). When a user selects a file, the platform stores it by SHA-256 under `inputs/<sha256>/<filename>` in the application data directory, and the interface submits `<sha256>/<filename>`. Before the run starts, the platform verifies the hash and copies the file into the run directory. In `run.json`, the parameter is `inputs/<parameter-name>-<filename>` relative to the run directory, and the hash is recorded in `provenance.json`.

## Runner invocation

```bash
python src/runner.py --config run.json --output <run_dir>
```

- `runner.dependencies` lists top-level Python import names such as `numpy`. Each name must match `[A-Za-z_][A-Za-z0-9_]*`. Dotted submodules and pip distribution names that differ from their import names are outside this contract. The environment check looks for each module without importing it. A manifest may declare at most 256 dependencies; discovery rejects a longer list.
- An `executable` uses placeholders in `args`; only `{config}`, `{output}`, and `{plugin_root}` are allowed. The platform spawns it directly, without a shell.
- `run.json`: `{ "schema_version": "0.1", "parameters": {...} }`. The platform validates parameters against the manifest and fills in defaults.
- `events.jsonl`: one `{seq, ts, type, progress?, message?}` object per line. `type` is `progress|message|warning|error`, and `seq` increases consecutively from 0: a non-empty file starts at `seq: 0`, and the snapshot reader rejects any other start. The live tail keeps its own continuity across file truncation, where earlier events may already be gone.
- `result.json`: `{ "metrics": {...}, "artifacts": [{"name","path"}] }`. Paths must be relative to the run directory.
- Exit code 0 only indicates that the process ended normally. The platform validates `result.json` and artifact existence, format, and hashes; a failed check marks execution as failed.
- Cancellation or interruption preserves logs and events, but neither events nor artifacts are registered as available results; validation status is `not_run`.

## Link validation

Core function docstrings use `Theory: theory.md#anchor` and `Validation: tests/test_numeric.py::test_name`. Reference paths are project-relative with `/` separators only; a backslash is unlinked rather than normalized. Anchors match English headings using GitHub slug rules for the subset documented in [Indexing](subsystems/indexing.md#reference-and-slug-contract), including the heading's inline text (a link keeps its label and an empty heading has no anchor), duplicate-heading `-1` suffixes, closed ATX headings, and setext headings, with fenced code ignored. A `.pdf` theory reference is linked by existence only and its anchor is not checked. The test function must exist as a Python function definition and its name is matched verbatim; aliases and names only mentioned in strings or comments do not count. Otherwise the link is marked as unlinked and no explanation is generated.
