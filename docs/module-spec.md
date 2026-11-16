# Module protocol

A module directory contains at least `module.yaml`, a theory document, and a Runner entry point.

```yaml
schema_version: "0.1"
id: generative.ddpm.2d
name: Denoising diffusion (2D)
version: "0.1.0"
science:
  theory: theory.md
  assumptions: [eight-Gaussian synthetic distribution]
runner:
  kind: python            # python | executable
  entry: src/runner.py
  timeout_seconds: 600
  dependencies: [numpy, matplotlib]
parameters:
  n_samples: { type: integer, default: 800, minimum: 100, maximum: 5000 }
  seed: { type: integer, default: 0, minimum: 0, maximum: 2147483647 }
outputs:
  - { name: samples, format: png }
  - { name: loss, format: png }
validation:
  tests: [tests/test_ddpm.py]
  checks:
    - { metric: all_finite, op: eq, value: true }
    - { metric: loss_ratio, op: lte, value: 0.9 }
```

## Parameter types

Supported types are `integer`, `number`, `boolean`, `string`, `enum`, and `file`. Numeric parameters support `minimum`/`maximum` or `exclusive_minimum`/`exclusive_maximum`. `unit` is for display only; when `required` is omitted, it is inferred from whether a `default` exists.

A `file` parameter declares a `format` (file extension). When a user selects a file, the platform stores it by SHA-256 under `inputs/<sha256>/<filename>` in the application data directory, and the interface submits `<sha256>/<filename>`. Before the run starts, the platform verifies the hash and copies the file into the run directory. In `run.json`, the parameter is `inputs/<parameter-name>-<filename>` relative to the run directory, and the hash is recorded in `provenance.json`.

## Runner invocation

```bash
python src/runner.py --config run.json --output <run_dir>
```

- An `executable` uses placeholders in `args`; only `{config}`, `{output}`, and `{module_root}` are allowed. The platform spawns it directly, without a shell.
- `run.json`: `{ "schema_version": "0.1", "parameters": {...} }`. The platform validates parameters against the manifest and fills in defaults.
- `events.jsonl`: one `{seq, ts, type, progress?, message?}` object per line. `type` is `progress|message|warning|error`, and `seq` increases consecutively from 0.
- `result.json`: `{ "metrics": {...}, "artifacts": [{"name","path"}] }`. Paths must be relative to the run directory.
- Exit code 0 only indicates that the process ended normally. The platform validates `result.json` and artifact existence, format, and hashes; a failed check marks execution as failed.
- Cancellation or interruption preserves logs and events, but neither events nor artifacts are registered as available results; validation status is `not_run`.

## Link validation

Core function docstrings use `Theory: theory.md#anchor` and `Validation: tests/test_ddpm.py::test_name`. Anchors match English headings using GitHub slug rules. The test function must exist; otherwise the link is marked as unlinked and no explanation is generated.
