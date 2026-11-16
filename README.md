# Heron

> Understand Before You Compute.

Heron is a local-first desktop application for understanding scientific code and running reproducible experiments. It connects scientific theory, source code, experimental runs, and validation evidence. The project is at an early skeleton stage (0.0.1).

## Environment requirements

- Windows 10/11 (x64), with the WebView2 runtime
- Rust 1.99 (`x86_64-pc-windows-msvc`) and MSVC Build Tools
- Go 1.26 or later on PATH; the Tauri build compiles the network sidecar
- Node.js 24 and npm
- A user-provided Python interpreter with NumPy and Matplotlib for scientific experiments; the platform does not bundle one

Plugins live in the repository's `plugins/` directory during development, or in `<application data>/plugins/` in release builds. Set `HERON_PLUGINS_DIR` to use another directory. No plugins are bundled with this repository.

## Installation and startup

```bash
npm install
npm run tauri dev      # Start the desktop app (Vite + Rust)
```

`npm install` installs the Tauri CLI and the frontend workspace. The debug build can open `examples/ddpm-2d` from the start screen.

To run the frontend without the desktop shell:

```bash
npm run dev
```

The browser preview uses a fixture of the DDPM example. It cannot open local folders or connect a local Agent; the interface says so. Use the desktop app for real project and Agent work.

## Current frontend

The frontend lives in `frontend/` and uses React, TypeScript, and Vite. The interface uses MiSans when it is installed and falls back to Segoe UI and the system Chinese sans stack; code and measurements use Consolas. This revision implements:

- opening a local project folder, validated by `project.yaml` and the fixed top-level layout;
- a read-only file tree and CodeMirror 6 code viewer with syntax highlighting, selection, and current-line status;
- rendering of `theory/*.md`, including LaTeX formulas through KaTeX;
- settings for a Python interpreter and an ACP adapter;
- single-turn ACP Agent sessions inside the open project, with streaming text and permission prompts. Proposed file changes are displayed and are not applied by Heron.

The interface does not yet implement project creation and import, file editing, theory-to-code associations, project experiment runs, PDF reading, or plugin browsing/parameter forms/run history/artifact export. Those gaps are labeled in the interface rather than filled with simulated data.

## Build

```bash
npm run build          # Type-check and build the frontend
npm run tauri build    # Build a desktop installer (not yet verified)
```

## Tests

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm run typecheck
npm run build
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

The previous E2E smoke test has not been restored after the frontend reset.

## CI

GitHub Actions on `windows-latest` runs Go formatting, vet, and tests for the sidecar; Rust formatting, Clippy, and workspace tests; the DDPM example tests; and frontend type checking and build. It does not build an installer or run E2E tests.

## Coding Agent

The workspace Agent panel uses the ACP path. Configure an ACP-compatible executable and its arguments in settings, one argument per line. The adapter runs with the open project folder as its working directory and handles its own tools, login, and authorization. Heron starts initialize → session/new → session/prompt, streams text, and asks the user to choose when the adapter requests permission. Timeout or cancellation rejects the request. File diffs attached to tool calls are displayed only and are never applied automatically.

The backend also retains a single CLI invocation command (`run_agent`), but the workspace panel does not expose it yet. On Windows, an npm `.cmd`/`.bat` program is launched through `cmd.exe` with quoted arguments, so a detected npm agent's path can be used as the CLI program. The backend also has Codex-native (`codex exec --json`), Codex app-server (`codex app-server --stdio`, per-token deltas), Claude-native (`claude -p --output-format stream-json`), OpenCode/Kimi ACP (`acp` subcommand), and Pi-native (`pi -p --mode json`) runtimes selected by `agent_runtime`; the workspace panel still calls the ACP command. ACP sessions resolve an npm `.cmd` shim to its `.exe` target when possible; Codex app-server resolves a `.cmd` to `node.exe` plus the Codex script.

## Type bindings

Run the following after changing a Rust command or one of its shared DTOs:

```bash
cargo run -p heron-desktop --bin export_bindings
```

It writes `frontend/src/lib/bindings.ts`. Do not edit that file by hand.

## Research example

`examples/ddpm-2d` is a sample research project, not a plugin. It follows the project layout: `project.yaml`, `code/`, `papers/`, `theory/`, `experiments/`, and `research/`. Run its experiment with:

```bash
python examples/ddpm-2d/experiments/run_demo.py
```

The example is a compact NumPy reimplementation of DDPM (Ho et al., 2020) trained on an eight-Gaussian 2D distribution. It requires NumPy and Matplotlib and takes about 10 seconds on CPU. It is not the official implementation and does not claim published image-generation quality.

## Directories

```text
frontend/            React + TypeScript + Vite workspace
src-tauri/           Tauri shell and command adapters
crates/
  heron-domain/      Protocol types and shared models
  heron-index/       Python symbol index
  heron-exec/        Experiment execution state machine
  heron-store/       SQLite, provenance, and hashes
assets/brand/        Brand assets and icons
docs/                Architecture, design, plugin protocol, subsystem references, bug-fix workflow, and verification records
examples/ddpm-2d/    Research example project (DDPM 2D)
plugins/             Plugin workspace for external technologies
services/heron-network/  Go network sidecar
```

## Known limitations

- The frontend is a first workspace slice. Project creation/import, file editing, associations, project experiment runs, PDF reading, plugin browsing, parameter forms, run history, and artifact export are not in the interface yet.
- Git state is shown only when the project folder is its own repository. The bundled example is nested inside the Heron repository, so the workspace reports that it has no project repository.
- Coding Agent support in the workspace is ACP-only and single-turn. The backend has Codex and Claude native runtimes that were probed with a real message; Claude was reached through the binary bundled with a VS Code extension. Real third-party ACP adapters have not been verified in this interface.
- CUDA indexing approximates CUDA with C++ syntax and may miss CUDA-specific constructs.
- Real plugin runs and the previous integration tests require `HERON_PYTHON` to point to an interpreter with NumPy and Matplotlib; `HERON_DATA_DIR` can isolate run data.
- The backend can open an existing project folder, read its file tree and text files, remember recent projects, hold a project write lock, and run an agent session inside it. Project creation and import, file editing, run registration, and theory associations are not implemented.
- A project lock left by a crash on another machine, or by a reused process ID, must be removed manually after confirming no other Heron is writing.
- Building the network sidecar requires Go on PATH; the Tauri build script compiles it automatically.
- If a Tauri build reports that `rc.exe` is missing, add the Windows SDK's `bin/<version>/x64` directory to PATH.
- Only Windows has been verified. The user supplies the Python environment; it is not bundled.
- Building an installer requires downloading WiX or NSIS; the installer remains unverified.
- CI covers Go, Rust, Python example, and frontend checks; E2E and installer builds are not included.
