# Product

<!-- impeccable:product-schema 1 -->

## Platform

web (Tauri desktop shell, Windows 10/11, WebView2)

## Stack

delegated: React + TypeScript + Vite. Chosen for its fit with the existing tauri-specta generated bindings, the npm-based CI, and long-term maintenance of a desktop WebView frontend. No frontend currently exists in the repository.

## Users

Individual researchers and engineers who read scientific code, reproduce papers, and run experiments on their own machine. They keep source code, papers, theory notes, experiment records, and agent conversations in one project folder. They are technical, skeptical of unverifiable claims, and work locally with their own Python environment and coding agents.

## Product Purpose

Heron is a continuous research space: a local-first desktop app that connects scientific theory, source code, experiment runs, and validation evidence in one project. Users can start from a paper and reproduce it, or import existing code and understand the theory behind it. Local coding agents participate in the work without replacing the researcher's judgment. Success means a researcher can trace any claim back to its code, theory source, run, and report.

## Positioning

Theory, code, and experiment evidence stay linked in project files the user owns: theory documents attach to code selections and paper regions, runs record parameters, environment, and artifact hashes, and every agent modification produces a report committed with its code. A neighboring note-taking or code-reading tool could not truthfully copy this because the links, provenance, and review trail are persisted project data, not UI decoration.

## Operating Context

- A project is a real folder with a fixed top-level layout: `project.yaml`, `code/`, `papers/`, `theory/`, `experiments/`, `research/`, plus `data/`. Imported content keeps its own internal structure.
- Imported local Git repositories keep their history; remote repositories are cloned with the user's existing credentials. Heron never reads or stores passwords.
- Papers are text PDFs with selection support; scanned PDFs can be viewed and region-linked with a clear limitation notice.
- Experiments are user-registered run entries, plugin-protocol runners, or scripts; environment tools (Python, CUDA, coding agents) are detected on the current machine and never assumed from another machine.
- Coding agents (Codex, Claude Code, Pi, or ACP adapters) run locally. The user chooses the agent per project and can switch it; Heron's conversation history stays with Heron.
- A project is a Git repository of its own; nested code repositories are registered and committed separately. Large data and papers stay out of Git by default.
- Only one Heron instance may write a project at a time; the project lock records machine, process, and start information.

## Capabilities and Constraints

Implemented backend capabilities (Rust crates and Tauri commands):

- Plugin discovery and `plugin.yaml` validation; run lifecycle with queued/running/succeeded/failed/canceled/interrupted states, run gate, cancellation, and startup recovery.
- Workspace project backend: open an existing project folder with `project.yaml`, read its file tree and UTF-8 text files, list recent projects, hold a per-project write lock, and run an ACP session inside the open project.
- Artifact validation with SHA-256 hashes; export verification; SQLite provenance store.
- Python and C/C++/CUDA symbol indexing via tree-sitter (static checks only).
- Go network sidecar for Skills and MCP market queries and GitHub skill installation at explicit commits.

Removed and to be rebuilt:

- The entire frontend, including plugin browsing, function and theory reading, parameter forms, run history and previews, artifact export, settings, and the agent panel (single CLI invocation and single-turn ACP sessions).

Confirmed but not yet implemented product flows:

- Project creation and import (paper, local repository, remote repository) and empty-project entry points.
- Workspace layout: a desktop code editor with a navigation bar at the top and a coding-agent interface on the left, alongside access to the real project file tree. The central work area supports editing code and viewing papers; theory is associated with code selections. The remaining panel arrangement is being designed.
- Theory-to-code and theory-to-paper associations with automatic colors, tag entries, version checks, and draft states; user-initiated agent analysis only.
- Modification tasks: agent edits, reports with facts locked by Heron, per-repository commits, experiment linkage, review status, snapshots.
- Approval modes (ask, auto-approve in-project, full access) stored per project; one agent write task per repository at a time.

No demo plugins are bundled. The repository ships one research example at `examples/ddpm-2d`.

## Brand Commitments

The user provisionally accepted the workspace design shown in `.impeccable/mocks/decision/assigned.html` on 2026-11-16. It uses a predominantly white interface, the actual Heron logo, and blue accents drawn from the logo; the user did not like the earlier green emphasis. The workspace follows a desktop code-editor layout with navigation at the top, a coding-agent conversation and project file tree on the left, a central editor, and related theory on the right. The design is a static mockup; its simulated data and controls are not evidence of implemented features.

## Evidence on Hand

- `examples/ddpm-2d`: a working NumPy DDPM 2D research project following the fixed layout; runs in about 10 seconds on CPU.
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
