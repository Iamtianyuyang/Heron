# Product

<!-- impeccable:product-schema 1 -->

## Reading desk priority

Start here for product decisions. The user's latest explicit requirements take precedence, followed by the [48-decision ledger](research-desk.md#decision-coverage) with its original IDs and scope. Use the 2026-12-16 desktop `2804177` as evidence of past behavior. Preserve useful workflows and correct defects when reproducing them. The [migration checklist](migration/parity.md#status-rules) tracks evidence and gaps. Only an executed check establishes coverage for the tested build.

Test these priorities in the actual desktop window, starting in [true primary-display fullscreen](visual-system.md#large-displays) and repeating at the other listed sizes.

1. **Open, edit and save reliably.** Open supported project files from the tree or search. Check Unicode input, undo, save and reopen. Keep drafts across file switches. Explain unsupported files and protect external changes on save.
2. **Navigate without losing context.** Use a compact light sidebar with a single brand mark, a hierarchical file tree, a paper outline and page shortcuts. Resize its width and individual section heights without losing the active file, selection or page.
3. **Show the current comparison.** Keep the original PDF or Markdown beside editable source. Show the selected passage, file, function and live line range together. Keep both endpoints aligned through scrolling, wrapping, zoom and divider changes.
4. **Draw and connect in place.** Draw independent blocks on either side, nest multiple levels and drag between endpoints in either direction. Support many-to-many links, visible across the divider. Move a parent with its descendants, resize without clipping them, rewire or disconnect without losing blocks, and undo or redo each gesture as a unit.
5. **Pair exact symbols.** Place matching numbers near a paper symbol and its specific code occurrence. Activating either end reveals the other with a brief cue. Preserve the parent connection and flag ambiguous or changed text for review.
6. **Annotate in the margin.** Start a note directly on the block or connection, read it in clear space and drag it to a new position. Check its text and position after restart.
7. **Resume a reproduction.** For the first end-to-end acceptance scenario, connect DDPM page 4 to the author's implementation. Edit a research copy, record the reason and next step, then leave on page 2. Reopen on page 2 and return in one action to the marked formula, code and reason. Inspect the difference and verify the original files stayed unchanged.
8. **Keep dense projects responsive.** Compare both builds on the same content. Measure input-to-paint delay, frame times and memory during repeated drawing, moving, linking, scrolling and undo at the [migration workload sizes](migration/rust-gpui-sqlite.md#acceptance-gates).

Follow the ledger's development phases in order. Phase A covers import and connection, B reproduction and recovery, C knowledge reuse and writing, and D delegation with explicit permissions. The DDPM scenario exercises A and B together. Keep experiments and Agent tools tucked away during reading. Writing, libraries, integrations, experiments and Agent workflows remain in the full migration scope. Reuse mature implementations where they meet these requirements and verify the resulting interaction in Heron.

## Platform

The native target is a Windows and Linux desktop application with GPU-backed drawing and no WebView runtime dependency. See [migration acceptance gates](migration/rust-gpui-sqlite.md#acceptance-gates) for packaging requirements.

The legacy Tauri 2 baseline uses WebView2 on Windows and WebKitGTK on Linux. Packaged builds ran on both platforms. Windows MSI checks covered the payload only.

## Stack

The target stack is **Rust + GPUI + SQLite**. GPUI owns native windows, input and rendering. Rust services manage structured workspace data in SQLite. See the [target stack](migration/rust-gpui-sqlite.md#target-stack) for component choices and open validation work.

The legacy baseline — Vue 3, TypeScript and Vite with Monaco, Markdown/KaTeX and pdf.js, plus a Tauri 2 shell — was deleted on 2026-12-25. Dockview belonged to an earlier workspace layout. The feature inventory below records migration context only.

## Users

Individual researchers and engineers who read scientific code, reproduce papers, and run experiments on their own machine. They keep source code, papers, theory notes, and experiment files in one project folder; Heron's agent conversations stay in local app storage. They are technical, skeptical of unverifiable claims, and work locally with their own Python environment and coding agents.

## Product Purpose

Heron helps readers answer two questions. Which lines implement this part of the paper, and which part of the paper explains this code? Open a PDF or Markdown document beside editable source, draw blocks on either side and connect the blocks. A block can stand alone, contain smaller blocks and participate in several connections. Capture notes at the original location and reuse them in a personal document. The reading desk is the current entry point. Historical experiment and agent surfaces described below remain outside the main navigation.

## Positioning

Associations belong to the project. The legacy registry uses `theory/links.yaml`. The native workspace stores associations in [SQLite](subsystems/storage.md), with guarded YAML import and export. Support navigation in both directions and require review of stale anchors. Keep Agent output as a draft until explicitly accepted.

## Operating Context

The following inventory describes the legacy project and its retained tools. Use the [reading desk priority](#reading-desk-priority) for native acceptance.

- A project is a real folder with a fixed top-level layout: `project.yaml`, `code/`, `papers/`, `theory/`, `experiments/`, `research/`, plus `data/`. Imported content keeps its own internal structure.
- An existing folder can be opened, a plain folder can be imported in place by adding `project.yaml`, and a new project can be scaffolded. Remote-repository cloning is not implemented. Heron never reads or stores repository passwords.
- Text PDFs support quotations. Image-only pages can use manually drawn regions bound to a page and document digest. A geometric link requires no OCR and supplies no inferred quotation.
- Experiment files under `experiments/` can be browsed in the Experiments surface. A project experiment declares its Runner, parameter schema, outputs, and validation in `experiments/experiment.yaml`; one project run can be active at a time. Run records, logs, metrics, and registered artifacts are project-scoped. Select a run to preview its PNG and GIF images and export registered files. Multi-experiment scheduling, comparisons and automatic run-to-evidence linking remain outside this flow.
- Coding agents stay outside Heron and connect over MCP (see [MCP](mcp.md)). The embedded runtime and its 11 selectable runtimes (Codex, Codex app-server, Claude Code, Pi, and the ACP adapters) retired on 2026-12-25: Heron no longer installs, launches, or records agent conversations, and the per-project conversation data was deleted with the v15 schema migration instead of being exported.
- Optional Engram long-term memory was configured from the now-retired Coding Agent settings; Heron no longer configures it.
- Heron reports Git branch, revision, and dirty state only when the project root is its own repository. It does not initialize, commit, or rewrite repositories.
- The source editor explicitly saves supported project text files. The legacy registry checks for conflicts before saving `theory/links.yaml`. Drawing and disconnecting leave source and PDF bytes untouched.
- Only one Heron instance may write a project at a time; the project lock records machine, process, and start information.

## Capabilities and Constraints

The legacy backend inventory covers Rust crates and Tauri commands.

- Plugin discovery and `plugin.yaml` validation, plugin metadata/source reads, and a run lifecycle with queued/running/succeeded/failed/canceled/interrupted states, cancellation, startup recovery, validation, artifact hashing, and a SQLite provenance store.
- Project experiment runs declared by `experiments/experiment.yaml`: validated parameters, content-addressed inputs, per-project ownership, one active run, bounded logs and artifacts, metrics/result validation, cancellation, startup recovery, and Windows Job Object/Linux systemd-scope process cleanup.
- Workspace project backend: open an existing folder, import in place, create a scaffold, read the file tree and UTF-8 text files, read PDF and image binaries, search project text, list recent projects, report Git state, index configured `code_roots`, and hold a per-project write lock.
- Theory registry backend: validate, load, atomically save, and conflict-check `theory/links.yaml`, including regions, links, evidence, colors, and schema upgrades.
- Local coding-agent discovery and unified sessions across the runtimes listed above, with fixed-message probes, model discovery, a permission broker, cancellation, Pi session continuity, and Pi file-change snapshots for diff display.
- Python and C/C++/CUDA symbol indexing through tree-sitter; theory and validation references are checked statically, not executed.
- Optional Engram memory status, start/stop, Pi-package installation, and read-only project-memory browsing.
- Go network sidecar for Skills and MCP market queries and GitHub skill installation at explicit commits. MCP installation and project-level skill enablement are not implemented.

The legacy desktop includes the reading desk and retained tools from earlier layouts.

- Opening, creating, and importing projects from the start screen, with real recent projects, project-lock errors, Git state, and a recent-project switcher.
- The earlier Dockview layout exposed project resources, algorithm modules, a Coding Agent dock and an output drawer. The December reading desk keeps those secondary tools out of the main navigation.
- A shared light navigation column switches between the outline and ordinary files. The two reading panes initially share available space equally. The user can drag their divider, collapse a side, or switch panes on small screens.
- Markdown and text-PDF reading with KaTeX, outline navigation, find, PDF bookmarks, page counter, zoom, internal citation links, external URL opening, and reading-position restoration. AI partition drafts retain the captured selection scope and document identity; duplicate or changed text requires review instead of silently moving a draft.
- Theory regions and code links backed by `theory/links.yaml`: create from selections, choose a color, edit, nest, merge, split, delete, link from code or theory, follow the active pane, review stale or muted links, attach evidence, preview image evidence, undo/redo, copy an alignment summary, and export it to a file.
- Global project search across file paths, theory regions, and file contents, with code hits opening at their line.
- An algorithm surface derived from Python files under `code_roots`, top-level functions and class methods, and `Theory:`/`Validation:` docstring references, with local filtering and static reference status.
- An MCP client panel that pairs an external agent, shows the incoming material request, lets the user pick cards, and audits what was shared. The retired Coding Agent panel (runtime/model selection, streamed replies, permission cards, diffs, per-project history) is gone with the runtime.
- An Experiments surface with experiment tabs, the manifest's parameter schema, execution control, project-scoped run history, bounded logs, validation, metrics, and artifact paths. The adapter uses the real backend commands; missing manifests or invalid configurations show a blocker instead of invented runs.

Legacy features with partial desktop access include the following.

- Plugin browsing, plugin parameter forms, plugin-run history, and plugin artifact export have backend commands but no desktop UI.
- Skills/MCP market search and skill installation have a backend sidecar but no dedicated frontend surface.
- Project experiments support execution, history, image previews and file export. Multi-experiment scheduling and automatic run-to-evidence linking remain open.
- The ACP tool cards that could not carry adapter tool parameters, outputs, or structured success/failure details were removed with the retired agent panel.
- Experiment artifacts can be attached to a link as a manual evidence path; automatic run-to-evidence linking does not exist.

Gaps recorded for earlier desktop surfaces included the following.

- Applying Agent changes, reports, commits, snapshots, and tool-log streaming from the desktop Agent panel.
- Remote-repository cloning, OCR for scanned papers, collaboration, and a plugin/market UI.
- Association tags and explicit document version checks. Current draft/confirmed state, source, muting, and stale detection are anchor-based.
- A separate experiment-link or embedded-annotation schema. Associations currently cover theory (including text PDFs) and code.
- Project-wide export/restore and automatic reproduction or validation of results.

The research examples in `examples/ddpm-2d` and `examples/flash-attention` are project folders. The DDPM paper and author's code used for recovery checks are a separate fixture.

## Brand Commitments

The [desktop visual standard](visual-system.md) sets the measurements. Keep a light, compact navigation surface beside paper and source. Reserve indigo for actions. Use the block palette consistently for the two endpoints and their curve. Emphasize the current relationship and keep the surrounding text readable.

## Evidence on Hand

- `examples/ddpm-2d`: a working NumPy DDPM 2D research project following the fixed layout; its `experiments/experiment.yaml` and Runner are exercised by the project-run tests and real desktop runs.
- Legacy desktop checks for the workspace, theory/PDF reading, associations, review/export, project experiment runs and live Agent runtimes are recorded in [the subsystem references](subsystems/README.md). The duplicate-chapter AI partition scenario was exercised in a legacy desktop window.
- `docs/plugin-spec.md` defines the plugin protocol. There are tests for link storage and anchoring, PDF bookmarks and zoom, agent transcripts and runtimes, and the algorithm index.
- Agent sessions have been exercised with real local runtimes; runtime availability still depends on what is installed and configured on the user's machine.
- There are no customers, marketing benchmarks, or release claims. Missing capabilities are labeled in the interface and in this document.

## Product Principles

1. **Local-first, user-owned.** Keep source, papers and Markdown as ordinary files. Keep the native association database local and support readable, conflict-checked exports. An alignment summary needs no cloud service.
2. **Understand before computing.** Theory and code are linked explicitly; a run is not a reproduction, validation is not scientific proof, and an agent draft is not a confirmation.
3. **User-initiated, never silent.** Analysis, agent tasks, AI drafts, repository writes, and destructive actions start only on the user's request and are recorded.
4. **Provenance over persuasion.** Backend runs record revisions, parameters, environment, and artifact hashes; associations record source and review state; unverifiable states are labeled rather than filled with mock data.
5. **Quiet, focused work.** The interface recedes behind the research artifact: one accent color, restrained surfaces, real content in the first viewport, and no invented demos.

## Accessibility & Inclusion

No product-specific accessibility conformance target is documented. The current frontend includes keyboard navigation, ARIA labels, visible focus styles, and reduced-motion CSS; assistive-technology validation is not recorded.
