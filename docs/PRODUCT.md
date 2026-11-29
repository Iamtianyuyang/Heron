# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

delegated: Vue 3 + TypeScript + Vite in `frontend/`, with Dockview for the dockable workbench and Monaco for source and diff reading; tauri-specta bindings live at `frontend/src/lib/bindings.ts`. Rendered by the Tauri desktop shell on Windows 10/11 through WebView2. There is no browser preview fixture.

## Users

Individual researchers and engineers who read scientific code, reproduce papers, and run experiments on their own machine. They keep source code, papers, theory notes, experiment records, and agent conversations in one project folder. They are technical, skeptical of unverifiable claims, and work locally with their own Python environment and coding agents.

## Product Purpose

Heron is a continuous research space: a local-first desktop app that connects scientific theory, source code, experiment runs, and validation evidence in one project. Users can start from a paper and reproduce it, or import existing code and understand the theory behind it. Local coding agents participate in the work without replacing the researcher's judgment. Success means a researcher can trace any claim back to its code, theory source, run, and report.

## Positioning

Theory, code, and experiment evidence stay linked in project files the user owns: theory documents attach to code selections and paper regions, runs record parameters, environment, and artifact hashes, and every agent modification produces a report committed with its code. A neighboring note-taking or code-reading tool could not truthfully copy this because the links, provenance, and review trail are persisted project data, not UI decoration.

## Operating Context

- A project is a real folder with a fixed top-level layout: `project.yaml`, `code/`, `papers/`, `theory/`, `experiments/`, `research/`, plus `data/`. Imported content keeps its own internal structure.
- Imported local Git repositories keep their history; remote repositories are cloned with the user's existing credentials. Heron never reads or stores passwords.
- Papers are text PDFs with selection support; scanned PDFs can be viewed, and linking inside them requires OCR, which is not implemented.
- Experiments are user-registered run entries, plugin-protocol runners, or scripts; environment tools (Python, CUDA, coding agents) are detected on the current machine and never assumed from another machine.
- Coding agents run locally: Codex, Codex app-server, Claude Code, Pi, and ACP runtimes for OpenCode, Kimi, Gemini CLI, Qwen Code, GitHub Copilot CLI, Goose, Factory Droid, Cline, and Cursor CLI, plus a custom ACP entry for any other adapter. The user chooses the agent per project and can switch it; Heron's conversation history stays with Heron.
- A project is a Git repository of its own; nested code repositories are registered and committed separately. Large data and papers stay out of Git by default.
- Only one Heron instance may write a project at a time; the project lock records machine, process, and start information.

## Capabilities and Constraints

Implemented backend capabilities (Rust crates and Tauri commands):

- Plugin discovery and `plugin.yaml` validation; run lifecycle with queued/running/succeeded/failed/canceled/interrupted states, run gate, cancellation, and startup recovery.
- Workspace project backend: open an existing project folder with `project.yaml`, read its file tree and UTF-8 text files, list recent projects, hold a per-project write lock, and run an ACP session inside the open project.
- Local coding-agent discovery: a built-in registry of known CLI agents resolved from PATH, common user tool directories, and IDE-bundled Claude Code on an explicit scan from the settings dialog (development builds scan on open, and `HERON_AGENT_SCAN` forces it); detection does not install or configure an agent. The settings dialog can test the entered program with a fixed message before saving.
- Unified agent sessions: one session command dispatches ACP, Codex-native (exec or app-server), Claude-native, OpenCode, Kimi, or Pi; `probe_agent` sends a fixed message before onboarding calls an agent usable.
- Artifact validation with SHA-256 hashes; export verification; SQLite provenance store.
- Python and C/C++/CUDA symbol indexing via tree-sitter (static checks only).
- Go network sidecar for Skills and MCP market queries and GitHub skill installation at explicit commits.

Implemented frontend capabilities (0.0.1, `frontend/`):

- Opening a local project folder validated by `project.yaml`, with real recent projects and the backend project lock.
- A global 54px top bar with a project dropdown switcher, centered primary navigation (工作台/算法/实验/文档) and working search, navigation, Agent, and settings actions.
- A three-region workbench: project resources and algorithm modules as tabs on the left; one center panel that switches between source, algorithm index, experiments, and theory docs (with an optional source/math split); a persistent Coding Agent on the right; and a collapsible experiment-output drawer at the bottom of the center.
- Global project-file search with `Ctrl/Cmd+K` and keyboard navigation. Source tabs, per-file cursor/scroll/selection, split state, and experiment selection survive primary navigation; open tabs and scroll restore after reopening the project.
- Source reading reserves a readable theory width in the split and degrades to `源码 / 数学原理` tabs when the centre is too narrow, labels files as read-only, and shows when no formal code-to-theory mapping exists.
- The Coding Agent panel receives the current file, Monaco selection, and open theory document; streams ACP text; asks explicit adapter permission questions; shows reported changes in a read-only Monaco Diff; stores conversation history per project in local storage; exposes ACP program/arguments settings and detected local commands as path suggestions.
- Per-project layout persistence with fixed 232px/360px side widths, responsive left/Agent auto-hide, Agent hide/reopen, layout reset, honest empty/error states, and labeled gaps for apply/commit, tool logs, associations, editing, and project runs.

Removed and to be rebuilt:

- Applying Agent changes, reports, commits, snapshots, tool-log streaming, plugin browsing, parameter forms, run history and previews, artifact export, project creation/import, file editing, association editing/review, project experiment runs, and PDF reading.

Confirmed but not yet implemented product flows:

- Project creation and import (paper, local repository, remote repository) and empty-project entry points. The project lock and recent-project list now exist in the backend.
- Workspace layout: the Vue slice implements a global primary navigation, project resources, algorithm modules, source, mathematics, experiments/output, global search, and a persistent Coding Agent panel; editing, run-history panels, and the remaining research surfaces are still to be built.
- Theory-to-code and theory-to-paper associations with automatic colors, tag entries, version checks, and draft states; user-initiated agent analysis only.
- Modification tasks: Agent changes are shown as a Diff, but Heron does not apply them or produce reports, commits, and snapshots. The Agent prompt asks the adapter to separate source-provable behavior from unverified inference.
- Project-level approval modes (ask, auto-approve in-project, full access); the Agent panel currently exposes the ACP adapter's own permission choices for individual tool requests.

No demo plugins are bundled. The repository ships one research example at `examples/ddpm-2d`.

## Brand Commitments

The current frontend direction is a user-directed research IDE and Coding Agent workbench. Its visual language is adapted from [Cursor's DESIGN.md](https://github.com/VoltAgent/awesome-design-md/blob/main/design-md/cursor/DESIGN.md) for code-first reading and from [Linear's DESIGN.md](https://github.com/VoltAgent/awesome-design-md/blob/main/design-md/linear.app/DESIGN.md) for precise, restrained hierarchy: a warm-white app ground (`#f7f7f4`), white paper panels, thin hairlines, compact controls, and one scarce deep-blue accent (`#08466d`). The marketing hero, card stack, and CTA rhythm of those references are deliberately not copied. The Coding Agent is a persistent, dockable panel on the right that serves the research surfaces rather than a separate module. The earlier `assigned.html` direction is historical for this branch; the actual Heron logo and project-owned brand assets remain.

## Evidence on Hand

- `examples/ddpm-2d`: a working NumPy DDPM 2D research project following the fixed layout; runs in about 10 seconds on CPU.
- The Vue workbench in `frontend/`, exercised in the real Tauri desktop window with the DDPM example, including Dockview layout, Monaco selection, Agent streaming, permission choices, display-only Diff review, settings, and conversation restore. Agent behavior was exercised with the project's fake ACP fixture; real vendor ACP adapters were not verified.
- `docs/plugin-spec.md`: the plugin protocol contract.
- Real run artifacts, provenance files, and hashed outputs produced by the backend during development; no marketing claims, customers, or benchmarks exist.

## Product Principles

1. **Local-first, user-owned.** Project files are readable and migratable; the database is only a rebuildable index. Export and restore are always available.
2. **Understand before computing.** Theory, code, and evidence are linked explicitly; a run is not a reproduction, and a confirmation is not scientific proof.
3. **User-initiated, never silent.** Analysis, agent tasks, repository writes, and destructive actions start only on the user's request and are recorded.
4. **Provenance over persuasion.** Hashes, reports, commits, and snapshots make results auditable; unverifiable states are labeled, not hidden.
5. **Quiet, focused work.** The interface recedes behind the research artifact: one accent color, restrained surfaces, real content in the first viewport, no invented demos.

## Accessibility & Inclusion

No product-specific standard has been established beyond standard desktop keyboard navigation and readable text sizes.
