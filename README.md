# Heron

> Understand Before You Compute.

Heron is a local-first desktop application for understanding scientific code and running reproducible experiments. It connects scientific theory, source code, experimental runs, and validation evidence. The project is at an early skeleton stage (0.0.1).

## Environment requirements

- Windows 10/11 (x64), with the WebView2 runtime
- Rust 1.99 (`x86_64-pc-windows-msvc`) and MSVC Build Tools
- Go 1.26 or later on PATH; the Tauri build compiles the network sidecar
- A user-provided Python interpreter with NumPy and Matplotlib for scientific experiments; the platform does not bundle one

Plugins live in the repository's `plugins/` directory during development, or in `<application data>/plugins/` in release builds. Set `HERON_PLUGINS_DIR` to use another directory. No plugins are bundled with this repository.

## Build and test

The frontend is being rebuilt, so the desktop application cannot start yet. The backend still builds and is tested from the repository root.

```bash
cargo build --workspace   # Rust workspace; the build script also builds the Go sidecar
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Go sidecar:

```bash
cd services/heron-network
gofmt -l .
go vet ./...
go test ./...
```

Research example:

```bash
cd examples/ddpm-2d
python -m unittest discover -s code/tests
```

The example requires NumPy and Matplotlib. There is no UI or E2E suite until the frontend is restored.

## CI

GitHub Actions on `windows-latest` runs Go formatting, vet, and tests for the sidecar, Rust formatting, Clippy, and workspace tests, and the DDPM example tests. It does not build an installer or run E2E tests.

## Coding Agent

In the previous interface, users configured an Agent program (for example, `C:\Program Files\nodejs\node.exe`) and argument template in settings, with one argument per line. `{prompt}` is replaced with the prompt; if the placeholder is absent, the prompt is passed as the final argument. The Agent panel offered two modes:

- **Single CLI invocation**: spawn the process directly and display stdout/stderr.
- **ACP session**: configure an ACP-compatible adapter and its arguments, then execute initialize → session/new → session/prompt, display text in real time, and allow cancellation. Ordinary Codex or Pi CLI arguments cannot be used directly for an ACP session. Permission requests display the action and options for the user to choose explicitly; timeout or cancellation rejects the request. File diffs attached to tool calls are displayed only and never applied automatically. The adapter's own configuration controls its tools, login, and authorization.

An npm-installed `.cmd` cannot be spawned directly; point to `node.exe` and the adapter or CLI entry script instead.

## Type bindings

`cargo run -p heron-desktop --bin export_bindings` regenerates `frontend/src/lib/bindings.ts`. The frontend directory is currently absent, so the command cannot succeed until it is restored.

## Research example

`examples/ddpm-2d` is a sample research project, not a plugin. It follows the project layout: `project.yaml`, `code/`, `papers/`, `theory/`, `experiments/`, and `research/`. Run its experiment with:

```bash
python examples/ddpm-2d/experiments/run_demo.py
```

The example is a compact NumPy reimplementation of DDPM (Ho et al., 2020) trained on an eight-Gaussian 2D distribution. It requires NumPy and Matplotlib and takes about 10 seconds on CPU. It is not the official implementation and does not claim published image-generation quality.

## Directories

```text
src-tauri/           Tauri shell and command adapters
crates/
  heron-domain/      Protocol types and shared models
  heron-index/       Python symbol index
  heron-exec/        Experiment execution state machine
  heron-store/       SQLite, provenance, and hashes
assets/brand/        Brand assets and icons
docs/                Architecture, plugin protocol, subsystem references, bug-fix workflow, and verification records
examples/ddpm-2d/    Research example project (DDPM 2D)
plugins/             Plugin workspace for external technologies
services/heron-network/  Go network sidecar
```

## Known limitations

- The research example in `examples/ddpm-2d` is a compact NumPy reimplementation of DDPM; it is not the official implementation and does not claim published image-generation quality. A default run takes about 10 seconds on CPU.
- The previous interface implemented plugin browsing, function and theory reading, parameter forms (including file selection), real experiment execution, history and previews, artifact export, settings, Python dependency checks, single-instance behavior, close confirmation, queue recovery, and C/C++/CUDA symbol indexing. The frontend has since been removed.
- Coding Agent support includes single CLI invocations and single-turn ACP sessions; permissions were selected in the interface, and file diffs were displayed without being applied automatically. Local Codex 0.167.1 and Pi 1.5.2 single CLI invocations were verified through the desktop interface; real ACP adapters and Claude have not been verified. An npm `.cmd` cannot be run directly; use `node.exe` and the corresponding entry script.
- CUDA indexing approximates CUDA with C++ syntax and may miss CUDA-specific constructs.
- The desktop UI is absent; the application cannot start and no E2E suite exists until a new frontend is added.
- The backend can open an existing project folder, read its file tree and text files, remember recent projects, hold a project write lock, and run an ACP session inside it. Project creation and import, file editing, run registration, and theory associations are not implemented.
- Building the network sidecar requires Go on PATH; the Tauri build script compiles it automatically.
- If a Tauri build reports that `rc.exe` is missing, add the Windows SDK's `bin/<version>/x64` directory to PATH.
- Only Windows backend checks have been verified. The user supplies the Python environment; it is not bundled.
- Building an installer requires downloading WiX or NSIS. Network access to GitHub download sources failed during verification, so the installer remains unverified.
- CI covers Go and Rust checks plus example tests; installer and E2E builds are not included.
