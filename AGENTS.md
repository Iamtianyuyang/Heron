# Notes for coding agents

## Governance boundary

Product direction, roadmap, quality gates and functional areas are owned by the
outer workspace (`../ORIGIN.md`, `../ROADMAP.md`, `../QUALITY.md`,
`../areas/MAP.md`). This repository no longer carries product-level rules; the
sections below keep only what a change inside this repository must know.

`maintainer/ROADMAP.md` is a historical planning record. The current plan lives
in the outer workspace. See `../discovery/002-框架迁移/README.md` for the
migration record and the retirement list.

## Migration target

Start with the [reading desk priority](docs/PRODUCT.md#reading-desk-priority) for product requirements and acceptance order, and use the migration checklist for evidence of coverage.

Heron is migrating its desktop client to **Rust + GPUI + SQLite**. The canonical target architecture, ownership, migration order, and acceptance gates are in [the migration reference](docs/migration/rust-gpui-sqlite.md). New desktop UI, application services, and workspace persistence use Rust, GPUI, and SQLite through `rusqlite`; do not add Vue, TypeScript, Vite, Tauri, or WebView UI features to the target desktop app.

The legacy migration baseline has been removed. The Vue 3 + TypeScript frontend, the Tauri 2 shell, the root Node package and the Node MCP server no longer exist in this repository; the desktop client is Rust + GPUI only. Do not reintroduce a web frontend, a WebView shell, a Node build step or a TypeScript protocol implementation.

Before changing UI, follow [the visual standard](docs/visual-system.md). Reuse shared metrics, run the visual contract and inspect the desktop in true fullscreen on the primary display first, then at the listed larger and windowed sizes. The [local MCP server](docs/mcp.md) also exposes this document at `heron://design/standards`.

## Adding a feature

Start with the [feature guide](docs/feature-guide.md). Identify the user action, the code that owns its state and the test that will prove it works. Follow the linked example for the layers you need. For visible changes use [Design](docs/DESIGN.md).

## Code standards

Write and review project-owned code against [code standards](docs/code-standards.md), including [project layout and code placement](docs/code-standards.md#project-layout-and-code-placement), the untrusted-input, VCS metadata, UTF-8 tail, and UI interaction rules. Add future code standards there.

## Local test window

Keep a running desktop instance while changing the app and confirm every visible change in that window before reporting. Run the GPUI desktop binary against an isolated `HERON_DATA_DIR` under `tmp/dev/` and keep its screenshots/logs as interim evidence; see `tmp/dev/README.md` when present.

## Lessons

Before changing code, read [LESSONS.md](LESSONS.md): corrections that changed how this project works.

## Subsystems

Before changing a backend subsystem, read its [design reference](docs/subsystems/README.md) and verify the linked source. A subsystem page that still names Tauri, Vue or WebView is describing the removed legacy baseline; the Rust + GPUI implementation is the only source of truth. Update the relevant reference when behavior or contracts change.

## Bug fixes

Follow the [bug-fix workflow](docs/bug-fix.md) for broken behavior. Start from the affected subsystem reference and add a regression test that fails without the fix.

## Architecture and plugins

Before changing a subsystem, read [architecture](docs/architecture.md) and verify the relevant source. For plugin work, also read the [plugin protocol](docs/plugin-spec.md). Plugins add external technologies; research examples under `examples/` are not plugins.

## Documentation

Write project documentation in English. Update the relevant documentation when behavior or architecture changes.
