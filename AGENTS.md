# Notes for coding agents

## Code standards

Write and review project-owned code against [code standards](docs/code-standards.md), including the untrusted-input, VCS metadata, UTF-8 tail, and UI interaction rules. Add future code standards there.

## Local test window

Keep a running desktop instance while changing the app and confirm every visible change in that window before reporting. Start Vite and the debug binary against an isolated `HERON_DATA_DIR` under `tmp/dev/` (see `tmp/dev/README.md` when present); screenshots or notes from that window are the interim evidence until the Windows Playwright run.

## Lessons

Before changing code, read [LESSONS.md](LESSONS.md): corrections that changed how this project works.

## Subsystems

Before changing a backend subsystem, read its [design reference](docs/subsystems/README.md) and verify the linked source. Update that reference when behavior or contracts change.

## Bug fixes

Follow the [bug-fix workflow](docs/bug-fix.md) for broken behavior. Start from the affected subsystem reference and add a regression test that fails without the fix.

## Architecture and plugins

Before changing a subsystem, read [architecture](docs/architecture.md) and verify the relevant source. For plugin work, also read the [plugin protocol](docs/plugin-spec.md). Plugins add external technologies; research examples under `examples/` are not plugins.

## Documentation

Write project documentation in English. Update the relevant documentation when behavior or architecture changes.
