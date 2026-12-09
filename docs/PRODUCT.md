# Product

<!-- impeccable:product-schema 1 -->

## Platform

Windows and Linux desktop applications built with Tauri. Windows renders the frontend through WebView2; Linux uses WebKitGTK. Both platforms have been run as packaged desktop builds; the Windows MSI has not been installed per-machine in the current validation environment.

## Stack

delegated: Vue 3 + TypeScript + Vite in `frontend/`, with Dockview for the docked workbench, Monaco for read-only source and diff views, Markdown/KaTeX for theory, and pdf.js for PDFs. A Tauri 2 shell and Rust crates provide project, indexing, run, storage, agent, and network services; the desktop shell also integrates Engram memory. `tauri-specta` bindings live at `frontend/src/lib/bindings.ts`. A Go sidecar handles Skills and MCP market requests. There is no browser preview fixture.

## Users

Individual researchers and engineers who read scientific code, reproduce papers, and run experiments on their own machine. They keep source code, papers, theory notes, and experiment files in one project folder; Heron's agent conversations stay in local app storage. They are technical, skeptical of unverifiable claims, and work locally with their own Python environment and coding agents.

## Product Purpose

Heron is a local-first desktop research workspace for reading scientific code beside the theory that explains it. It opens a project folder, renders Markdown theory and text PDFs next to read-only source, and lets the user create explicit, project-owned associations between rendered theory passages and code ranges. Local coding agents can answer questions and draft associations; only user confirmation writes project data. The backend also records and executes project-scoped experiments from `experiments/experiment.yaml`, with parameters, bounded logs, validation, artifacts, and process cleanup.

## Positioning

The durable difference is that associations are project data, not UI state: quote anchors, code anchors, roles, notes, evidence, source, review state, and colors live in `theory/links.yaml`, and text-PDF selections use the same model. Opening a theory region locates its code, opening a code range locates its theory, and stale anchors are reviewed rather than silently rewritten. Agent output remains a draft, not proof, and Heron never applies agent-reported changes automatically.

## Operating Context

- A project is a real folder with a fixed top-level layout: `project.yaml`, `code/`, `papers/`, `theory/`, `experiments/`, `research/`, plus `data/`. Imported content keeps its own internal structure.
- An existing folder can be opened, a plain folder can be imported in place by adding `project.yaml`, and a new project can be scaffolded. Remote-repository cloning is not implemented. Heron never reads or stores repository passwords.
- Papers are text PDFs with selection support; scanned PDFs can be viewed, and linking inside them requires OCR, which is not implemented.
- Experiment files under `experiments/` can be browsed in the Experiments surface. A project experiment declares its Runner, parameter schema, outputs, and validation in `experiments/experiment.yaml`; one project run can be active at a time. Run records, logs, metrics, and registered artifacts are project-scoped. Multi-experiment scheduling, comparisons, automatic run-to-evidence linking, and artifact previews are not implemented.
- Coding agents run locally: Codex, Codex app-server, Claude Code, Pi, and ACP runtimes for OpenCode, Kimi, Gemini CLI, Qwen Code, GitHub Copilot CLI, Goose, Factory Droid, Cline, and Cursor CLI, plus a custom ACP entry for any other adapter. Detection is best effort; Heron does not install, log in to, or configure the agent. The user chooses the agent per project, and Heron keeps its conversation history locally.
- Optional Engram long-term memory is managed from the Coding Agent settings; Engram owns capture, storage, retrieval, and injection.
- Heron reports Git branch, revision, and dirty state only when the project root is its own repository. It does not initialize, commit, or rewrite repositories.
- Project files are read-only except `theory/links.yaml`, which Heron writes atomically under the project lock. The application data directory, settings, SQLite run records, and recent-project list are separate from project content.
- Only one Heron instance may write a project at a time; the project lock records machine, process, and start information.

## Capabilities and Constraints

Implemented backend capabilities (Rust crates and Tauri commands):

- Plugin discovery and `plugin.yaml` validation, plugin metadata/source reads, and a run lifecycle with queued/running/succeeded/failed/canceled/interrupted states, cancellation, startup recovery, validation, artifact hashing, and a SQLite provenance store.
- Project experiment runs declared by `experiments/experiment.yaml`: validated parameters, content-addressed inputs, per-project ownership, one active run, bounded logs and artifacts, metrics/result validation, cancellation, startup recovery, and Windows Job Object/Linux systemd-scope process cleanup.
- Workspace project backend: open an existing folder, import in place, create a scaffold, read the file tree and UTF-8 text files, read PDF and image binaries, search project text, list recent projects, report Git state, index configured `code_roots`, and hold a per-project write lock.
- Theory registry backend: validate, load, atomically save, and conflict-check `theory/links.yaml`, including regions, links, evidence, colors, and schema upgrades.
- Local coding-agent discovery and unified sessions across the runtimes listed above, with fixed-message probes, model discovery, a permission broker, cancellation, Pi session continuity, and Pi file-change snapshots for diff display.
- Python and C/C++/CUDA symbol indexing through tree-sitter; theory and validation references are checked statically, not executed.
- Optional Engram memory status, start/stop, Pi-package installation, and read-only project-memory browsing.
- Go network sidecar for Skills and MCP market queries and GitHub skill installation at explicit commits. MCP installation and project-level skill enablement are not implemented.

Implemented desktop frontend:

- Opening, creating, and importing projects from the start screen, with real recent projects, project-lock errors, Git state, and a recent-project switcher.
- A Dockview workbench with project resources and algorithm modules as left tabs, a center surface, a persistent Coding Agent dock on the right, and a collapsible output drawer. Side widths default to 220px and 320px; layout is stored per project and adapts by hiding the left and Agent docks on narrower windows.
- A unified theory/code workspace with draggable 55/45 and 45/55 reading modes, collapsible panes, per-file source tabs, read-only Monaco, per-file cursor/selection/scroll restoration, and per-project layout restoration. The code editor context menu can copy a project-relative location such as `code/ddpm.py:L3-L5`; native Monaco Copy remains a documented WebView2 limitation while Ctrl+C works.
- Markdown and text-PDF reading with KaTeX, outline navigation, find, PDF bookmarks, page counter, zoom, internal citation links, external URL opening, and reading-position restoration. AI partition drafts retain the captured selection scope and document identity; duplicate or changed text requires review instead of silently moving a draft.
- Theory regions and code links backed by `theory/links.yaml`: create from selections, choose a color, edit, nest, merge, split, delete, link from code or theory, follow the active pane, review stale or muted links, attach evidence, preview image evidence, undo/redo, copy an alignment summary, and export it to a file.
- Global project search across file paths, theory regions, and file contents, with code hits opening at their line.
- An algorithm surface derived from Python files under `code_roots`, top-level functions and class methods, and `Theory:`/`Validation:` docstring references, with local filtering and static reference status.
- A Coding Agent panel with runtime/model selection, connection states, permission choices, streamed replies, tool cards, read-only Monaco diffs, per-project history, detected-agent suggestions, settings, and Engram memory controls.
- An Experiments surface with experiment tabs, the manifest's parameter schema, execution control, project-scoped run history, bounded logs, validation, metrics, and artifact paths. The adapter uses the real backend commands; missing manifests or invalid configurations show a blocker instead of invented runs.

Backend-only or not connected in the desktop UI:

- Plugin browsing, plugin parameter forms, plugin-run history, and plugin artifact export have backend commands but no desktop UI.
- Skills/MCP market search and skill installation have a backend sidecar but no dedicated frontend surface.
- Project experiment execution is implemented; multi-experiment scheduling, automatic run-to-evidence linking, and artifact previews remain absent.
- ACP tool cards receive notices and diffs but not adapter tool parameters, outputs, or structured success/failure details.
- Experiment artifacts can be attached to a link as a manual evidence path; automatic run-to-evidence linking does not exist.

Not implemented:

- Applying Agent changes, reports, commits, snapshots, and tool-log streaming from the desktop Agent panel.
- File editing, remote-repository cloning, OCR for scanned papers, collaboration, and a plugin/market UI.
- Association tags and explicit document version checks. Current draft/confirmed state, source, muting, and stale detection are anchor-based.
- A separate experiment-link or embedded-annotation schema. Associations currently cover theory (including text PDFs) and code.
- Project-wide export/restore and automatic reproduction or validation of results.

No plugins are bundled. The repository ships one research example at `examples/ddpm-2d`.

## Brand Commitments

The frontend is a light, paper-like desktop research IDE: white panels, a pale cool shell (`#f6f8f8`), dark blue-green ink (`#132a31`), thin hairlines (`#e3ebec`), compact controls, and one deep-blue accent (`#08466d`). The Coding Agent is a persistent right-hand dock serving the research surfaces rather than a separate module. There is no marketing hero, card stack, invented demo content, or second brand color.

## Evidence on Hand

- `examples/ddpm-2d`: a working NumPy DDPM 2D research project following the fixed layout; its `experiments/experiment.yaml` and Runner are exercised by the project-run tests and real desktop runs.
- Real desktop checks for the workspace, theory/PDF reading, associations, review/export, project experiment runs, and live Agent runtimes are recorded in [the subsystem references](subsystems/README.md). The duplicate-chapter AI partition scenario was exercised in a real desktop window. Windows and Linux packaged builds have both been launched; the Windows MSI remains payload-checked only.
- `docs/plugin-spec.md` defines the plugin protocol. There are tests for link storage and anchoring, PDF bookmarks and zoom, agent transcripts and runtimes, and the algorithm index.
- Agent sessions have been exercised with real local runtimes; runtime availability still depends on what is installed and configured on the user's machine.
- There are no customers, marketing benchmarks, or release claims. Missing capabilities are labeled in the interface and in this document.

## Product Principles

1. **Local-first, user-owned.** Project content and `theory/links.yaml` are plain files; app state and run provenance stay outside the project. Exporting an alignment summary does not require a cloud service.
2. **Understand before computing.** Theory and code are linked explicitly; a run is not a reproduction, validation is not scientific proof, and an agent draft is not a confirmation.
3. **User-initiated, never silent.** Analysis, agent tasks, AI drafts, repository writes, and destructive actions start only on the user's request and are recorded.
4. **Provenance over persuasion.** Backend runs record revisions, parameters, environment, and artifact hashes; associations record source and review state; unverifiable states are labeled rather than filled with mock data.
5. **Quiet, focused work.** The interface recedes behind the research artifact: one accent color, restrained surfaces, real content in the first viewport, and no invented demos.

## Accessibility & Inclusion

No product-specific accessibility conformance target is documented. The current frontend includes keyboard navigation, ARIA labels, visible focus styles, and reduced-motion CSS; assistive-technology validation is not recorded.
