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

Open a local project folder from the start screen, or choose one of the real recent projects recorded in the application data directory. The frontend requires the Tauri desktop shell; a plain browser page only shows the unavailable state.

## Current frontend

The frontend lives in `frontend/` and uses Vue 3, TypeScript, Vite, Dockview for the dockable workbench, and Monaco for the source and diff readers. The interface uses MiSans when installed and falls back to Segoe UI and the system Chinese sans stack; code and measurements use a mono stack led by JetBrains Mono and Consolas.

The workbench places three research areas and a Coding Agent into one desktop surface:

- **Global top bar** — Heron mark, a project dropdown switcher, centered 工作台 / 算法 / 实验 / 文档 navigation, and working left-nav, global-search, Coding Agent, and settings actions. The window uses native OS chrome, so the bar is not a drag region.
- **项目资源 / 算法模块** — the real project tree and the filtered `code/` module index as tabs in the 232px left dock.
- **Center surfaces** — 工作台 opens a read-only Monaco source view with an optional Markdown/KaTeX theory split; 算法 opens the real `code/` module index; 实验 opens experiment files; 文档 opens theory documents. The center keeps source selection, split state, and experiment choice when primary navigation changes.
- **实验输出** — a collapsible drawer at the bottom of the center that names the not-yet-wired project run entry.
- **Coding Agent** — a persistent 360px right-side panel that receives the project root, current file, selection range, and open theory document. It streams ACP text, applies the selected permission policy, and shows reported changes in a read-only Monaco Diff. Conversation history is stored per project in local storage and restored after closing and reopening the project.

The left and right docks can be resized; side widths normalize to 232px and 360px. The layout is saved per project and can be reset from the project menu. At narrower widths the left dock (below 1200px) and Agent (below 1000px) close automatically while primary navigation stays visible. Global search opens with `Ctrl/Cmd+K`. Agent settings expose the ACP program and arguments plus detected local commands as path suggestions.

The current slice does not apply Agent changes, write reports or commits, stream tool logs, run project experiments, edit project files, create or import projects, edit/delete theory-to-code associations (manual creation and a stored registry are implemented), read scanned (image-only) PDFs, browse plugins, or export artifacts. Those gaps are labeled rather than simulated. There is no browser preview fixture.

## Build

```bash
npm run build          # Type-check (vue-tsc) and build the frontend
npm run tauri build    # Build a desktop executable (installer not yet verified)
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

The previous E2E smoke test has not been restored after the frontend reset. Desktop E2E uses Playwright over CDP against a real Tauri window; see [tests/e2e](tests/e2e/README.md). Start the app with WebView2 remote debugging and an isolated data root, then run:

```bash
CDP_URL=http://127.0.0.1:9224 npm run test:e2e
```

The smoke checks the Agent runtime selector, selects `opencode/deepseek-v4.1-flash` from OpenCode's real model list, and sends a real message. It requires a local coding agent; a plain browser page is not valid evidence.

## CI

GitHub Actions on `windows-latest` runs Go formatting, vet, and tests for the sidecar; Rust formatting, Clippy, and workspace tests; the DDPM example tests; and frontend type checking and build. It does not build an installer or run E2E tests.

## Coding Agent

Choose a runtime in the Coding Agent panel settings: Codex, Codex app-server, Claude, OpenCode, Kimi, Gemini CLI, Qwen Code, GitHub Copilot CLI, Goose, Factory Droid, Cline, Cursor CLI, Pi, or `自定义 ACP` for any other adapter. Then choose an executable, one argument per line, and an optional model; the ACP runtimes add their own ACP flag, so the argument field normally stays empty. The settings dialog can scan this machine for installed agent commands, test the entered program with a fixed message (`测试连接`), and manage the local Engram memory service: it shows the `engram` binary and daemon, starts or stops the daemon, and installs the Pi memory package. Memory capture and recall stay inside Engram and its Pi package; Heron does not write its own memory. The composer also chooses a permission policy: `询问` shows each ACP permission request, `自动` selects the adapter's allow option, and `只读` selects its reject option or cancels (`只读` also uses a read-only sandbox for Codex, plan mode for Claude, and no tools for Pi). The model list is read from the selected runtime when it exposes one; otherwise the model can be typed manually, and an empty value uses the runtime default. The backend runs the selected runtime inside the open project root, streams text, and reports every permission decision in the transcript. Reported file diffs are shown in a read-only Monaco Diff and are never applied automatically by Heron.

The agent handles its own tools, login, and authorization. Heron does not install or sign in to an agent. The settings list detected local commands as path suggestions; detection does not verify that a command supports the selected runtime.

The backend also retains a single CLI invocation command (`run_agent`), but the workspace panel does not expose it yet. On Windows, an npm `.cmd`/`.bat` program is launched through `cmd.exe` with quoted arguments, so a detected npm agent's path can be used as the CLI program. The backend also has Codex-native (`codex exec --json`), Codex app-server (`codex app-server --stdio`, per-token deltas), Claude-native (`claude -p --output-format stream-json`), ACP runtimes for OpenCode (`acp` subcommand), Kimi (`acp`), Gemini CLI (`--acp`), Qwen Code (`--acp`), GitHub Copilot CLI (`--acp`), Goose (`acp`), Factory Droid (`exec --output-format acp`), Cline (`--acp`), and Cursor CLI (`acp`), and Pi RPC (`pi --mode rpc`, project session under `.heron/agent/pi`) runtimes selected by `agent_runtime`; the workspace panel dispatches the saved runtime through `run_project_agent`.

The Agent prompt includes the project root, current file, selection range, and the open theory document path. It does not send the selected code text; the Agent reads project files itself. It explicitly asks the Agent to distinguish source-provable behavior from unverified theoretical inference. The interface repeats that assistance is not validation: only source, tests, and run evidence count.

For the ACP-based runtimes, Heron resolves an npm `.cmd` shim to the `.exe` it names when possible; otherwise point to `node.exe` plus the adapter entry script.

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
frontend/            Vue 3 + TypeScript + Vite + Dockview + Monaco workspace
src-tauri/           Tauri shell and command adapters
crates/
  heron-domain/      Protocol types and shared models
  heron-agent/       Data-defined runtime adapters and the coding-agent session engine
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

- The Vue workbench is a first IDE slice. Applying Agent changes, reports, commits, snapshots, tool-log streaming, project runs and history, project creation/import, file editing, associations, scanned-PDF OCR, plugin browsing, and artifact export are not implemented.
- The Agent conversation is stored in the WebView's local storage per project; it is not yet a project-owned file or a backend record.
- Agent math explanations are assistance. The UI asks the adapter to separate source-provable behavior from unverified inference, but no automated verification exists.
- Git state is shown only when the project folder is its own repository. The bundled example is nested inside the Heron repository, so the workspace reports that it has no project repository.
- Coding Agent support in the workspace is ACP-only and single-turn. The backend has Codex and Claude native runtimes that were probed with a real message; Claude was reached through the binary bundled with a VS Code extension. Real third-party ACP adapters have not been verified in this interface.
- CUDA indexing approximates CUDA with C++ syntax and may miss CUDA-specific constructs.
- Real plugin runs and the previous integration tests require `HERON_PYTHON` to point to an interpreter with NumPy and Matplotlib; `HERON_DATA_DIR` can isolate run data.
- The backend can open an existing project folder, read its file tree and text files, remember recent projects, hold a project write lock, and run an agent session inside it. Project creation and import, file editing, run registration, and association editing/review are not implemented; `theory/links.yaml` loads, and manual region/link creation writes it.
- A project lock left by a crash on another machine, or by a reused process ID, must be removed manually after confirming no other Heron is writing.
- Building the network sidecar requires Go on PATH; the Tauri build script compiles it automatically.
- If a Tauri build reports that `rc.exe` is missing, add the Windows SDK's `bin/<version>/x64` directory to PATH.
- Only Windows has been verified. The user supplies the Python environment; it is not bundled.
- Building an installer requires downloading WiX or NSIS; the installer remains unverified.
- CI covers Go, Rust, Python example, and frontend checks; E2E and installer builds are not included.
