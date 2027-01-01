# Notes for coding agents

This repository holds code, its own architecture and its verification rules.
Product workflow is not duplicated here.

## Governance boundary

Product direction, roadmap, quality gates and functional areas are owned by the
outer workspace: `../ORIGIN.md`, `../ROADMAP.md`, `../QUALITY.md`,
`../areas/MAP.md`. Acceptance is ranked by the 验收顺序 section of
`../QUALITY.md`. Migration records are under `../discovery/`.

## Environment

- Windows and Linux desktop. Windows is the primary verification platform;
  Linux is covered by CI and [the Linux CI note](docs/linux-ci.md).
- Rust 1.100.1, pinned by `rust-toolchain.toml` with `rustfmt` and `clippy`.
- No Node, TypeScript, Vite, Tauri or WebView toolchain: no root
  `package.json`, no frontend install or build step. `node` only runs
  `tools/maintainer/scripts/`.
- Go 1.26+ (the `services/heron-network` module directive; the local toolchain
  is 1.27.4) builds the network sidecar. CI uses Python through `uv` for
  the standalone DDPM example tests.
- Linux also needs a CJK font (for example `fonts-noto-cjk`).
- `HERON_DATA_DIR` relocates application data; use it to keep a development or
  test run away from real user data.

## Real commands

Only commands that exist here are listed. Do not add a command you have not run.

- `cargo run -p heron-gpui` — start the desktop app.
- `cargo build --release -p heron-gpui` — build the release binary.
- `cargo test` — Rust tests; CI and `verify.mjs` run `cargo test --workspace`.
- `cargo clippy --workspace --all-targets` and `cargo fmt --check` — lint and
  format.
- `node tools/maintainer/scripts/verify.mjs` — maintainer gate: mirrors CI plus local
  checks, and runs the full Rust suite.
- `go test ./...` in `services/heron-network` — last run: 31 passed, exit 0.
- `uv run --python 3.13 --with numpy --with matplotlib python -m unittest
  discover -s code/tests -v` in `examples/ddpm-2d` — last run: 5 tests, OK.

The cargo rows and `verify.mjs` were not run while this file was rewritten.
Real-window verification is not a CI job: run the desktop against an isolated
`HERON_DATA_DIR` under `tmp/dev/`, walk the scenario in the actual GPUI window,
and keep the screenshots and logs as evidence.

## Technical structure

- Entry: `crates/heron-gpui` — native shell, reading desk, all interaction.
- `crates/`: `heron-gpui`, `heron-app` (project session, file I/O, services),
  `heron-pdf` (parsing, raster, text location), `heron-domain` (project manifests,
  paths, link registration), `heron-index` (Python and C/C++/CUDA symbols),
  `heron-editor`, `heron-markdown`, `heron-exec` (file identity, link counts, bounded reads),
  `heron-process` (containment), `heron-store` (SQLite, project Git state),
  `heron-mcp` (local MCP server), `heron-network` (Go sidecar client).
- Also `services/heron-network/` (Go sidecar), `plugins/` (nothing bundled),
  `examples/` (research examples, not plugins), `scripts/e2e/` (real-window E2E
  harness), `tests/fixtures/` (committed test inputs), `tests/local/`
  (uncommitted real papers; keep them out of git), `tools/` (`layers-check`
  architecture gate, `perf` and `perf-check` migration performance harnesses,
  `maintainer/` records and automation).
- Storage: `rusqlite` through `heron-store`. `WORKSPACE_SCHEMA_VERSION` in
  `crates/heron-store/src/workspace.rs` is **15**; a schema change needs a
  migration and proof that an existing project still opens.
- Must hold: the desktop client is Rust + GPUI + SQLite only. No Vue,
  TypeScript, Vite, Tauri, WebView shell, Node build step or TypeScript
  protocol. No third-party API relay or proxy services.

## Changing the app

- Read [the migration reference](docs/migration/rust-gpui-sqlite.md) for the
  target architecture and acceptance gates, [the feature guide](docs/feature-guide.md)
  for the layers a change touches, and [LESSONS.md](LESSONS.md) before changing
  code.
- UI: follow [the visual standard](docs/visual-system.md) — shared metrics, the
  visual contract, then true fullscreen on the primary display first and the
  listed larger and windowed sizes after. The [local MCP server](docs/mcp.md)
  exposes it at `heron://design/standards`. For visible changes read
  [Design](docs/DESIGN.md) and confirm each one in a running desktop instance.
- Code: [code standards](docs/code-standards.md), including
  [project layout and code placement](docs/code-standards.md#project-layout-and-code-placement)
  and its untrusted-input, VCS metadata, UTF-8 tail and UI interaction rules.
- Subsystems: read [the subsystem references](docs/subsystems/README.md) and
  [architecture](docs/architecture.md), and verify the linked source. A page that
  still names Tauri, Vue or WebView describes the removed legacy baseline; the
  Rust + GPUI implementation is the only source of truth.
- Broken behavior: [the bug-fix workflow](docs/bug-fix.md), starting from the
  affected subsystem reference with a regression test that fails without the fix.
- Plugins: [the plugin protocol](docs/plugin-spec.md). Plugins add external
  technologies; the examples under `examples/` are not plugins.
- Documentation: write project docs in English and update them when behavior or
  architecture changes.

## Delivery report

Report what changed, the commands actually run, their real output, the precise
commit and every unverified item. Never claim a behavior that was not executed.
