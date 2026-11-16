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

The previous frontend and its npm configuration have been removed. The following commands describe the earlier setup and will not work until a new frontend is configured.

```bash
npm install
npm run tauri dev      # Start the desktop app (Vite + Rust)
```

## Build

```bash
npm run build          # Type-check and build the frontend
npm run tauri build    # Build a desktop installer (not yet verified)
```

## Tests

```bash
cargo test --workspace   # Rust unit tests
npm run typecheck        # Frontend type checking
```

The previous E2E smoke test used the real application and WebDriver:

```bash
cargo build -p heron-desktop
npm run dev                                  # Terminal 1: Vite dev server
"$HOME/.cargo/bin/tauri-driver" --native-driver .tools/msedgedriver/msedgedriver.exe   # Terminal 2
npm run test:e2e                             # Terminal 3
```

`msedgedriver` must match the installed Edge major version and be placed in `.tools/` (gitignored). Full E2E testing requires `HERON_PYTHON` to point to an interpreter with numpy and matplotlib, for example `.tools/pyenv/Scripts/python.exe`.

## CI

The existing GitHub Actions workflow runs formatting, Clippy, Rust tests, frontend type checking, and a frontend build on `windows-latest`; it does not run E2E tests or build installers. Its npm steps require the removed frontend configuration and must be updated before they can pass.

## Coding Agent

In the previous interface, users configured an Agent program (for example, `C:\Program Files\nodejs\node.exe`) and argument template in settings, with one argument per line. `{prompt}` is replaced with the prompt; if the placeholder is absent, the prompt is passed as the final argument. The Agent panel offered two modes:

- **Single CLI invocation**: spawn the process directly and display stdout/stderr.
- **ACP session**: configure an ACP-compatible adapter and its arguments, then execute initialize → session/new → session/prompt, display text in real time, and allow cancellation. Ordinary Codex or Pi CLI arguments cannot be used directly for an ACP session. Permission requests display the action and options for the user to choose explicitly; timeout or cancellation rejects the request. File diffs attached to tool calls are displayed only and never applied automatically. The adapter's own configuration controls its tools, login, and authorization.

An npm-installed `.cmd` cannot be spawned directly; point to `node.exe` and the adapter or CLI entry script instead.

## Generating type bindings

The previous frontend generated bindings after Rust command changes using the command below. The npm script and its output directory have been removed with the frontend.

```bash
npm run bindings         # Regenerate frontend/src/lib/bindings.ts (do not edit by hand)
```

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
docs/                Architecture, plugin protocol, and verification records
examples/ddpm-2d/    Research example project (DDPM 2D)
plugins/             Plugin workspace for external technologies
```

## Known limitations

- The research example in `examples/ddpm-2d` is a compact NumPy reimplementation of DDPM; it is not the official implementation and does not claim published image-generation quality. A default run takes about 10 seconds on CPU.
- The previous interface implemented plugin browsing, function and theory reading, parameter forms (including file selection), real experiment execution, history and previews, artifact export, settings, Python dependency checks, single-instance behavior, close confirmation, queue recovery, and C/C++/CUDA symbol indexing. The frontend has since been removed.
- Coding Agent support includes single CLI invocations and single-turn ACP sessions; permissions were selected in the interface, and file diffs were displayed without being applied automatically. Local Codex 0.167.1 and Pi 1.5.2 single CLI invocations were verified through the desktop interface; real ACP adapters and Claude have not been verified. An npm `.cmd` cannot be run directly; use `node.exe` and the corresponding entry script.
- CUDA indexing approximates CUDA with C++ syntax and may miss CUDA-specific constructs.
- Real E2E runs require `HERON_PYTHON` to point to an interpreter with numpy and matplotlib; `HERON_DATA_DIR` can isolate run data.
- If a Tauri build reports that `rc.exe` is missing, add the Windows SDK's `bin/<version>/x64` directory to PATH.
- The previous debug build loaded `devUrl`, so its E2E test required the Vite dev server to be running first.
- Only Windows has been verified. The user supplies the Python environment; it is not bundled.
- Building an installer requires downloading WiX or NSIS. Network access to GitHub download sources failed during verification, so the installer remains unverified.
- CI covers builds and unit tests only; E2E and installer builds are not included.
