# Design

## Surface and stance

Heron's current frontend is a research IDE and Coding Agent workbench, not a
single-purpose scientific calculator. A local project opens into one dockable
desktop surface with three core areas — algorithm modules, source beside
mathematical principles, and research experiments — plus a persistent Coding
Agent panel that works across all three.

The visual reference combines:

- [Cursor DESIGN.md](https://github.com/VoltAgent/awesome-design-md/blob/main/design-md/cursor/DESIGN.md)
  for code-first reading, white paper, hairlines, and compact developer tools.
- [Linear DESIGN.md](https://github.com/VoltAgent/awesome-design-md/blob/main/design-md/linear.app/DESIGN.md)
  for precise hierarchy and restrained interface layering.

Both references describe marketing sites. Only their visual discipline is
adapted; the hero, card stack, pricing rhythm, and CTA bands are not copied. The
previous `assigned.html` workspace is historical for this branch.

## Color

| Token | Value | Role |
| --- | --- | --- |
| `--app-bg` | `#f7f7f4` | Window, global top bar, status, output bar |
| `--canvas` | `#ffffff` | Panels, editor, menus, dialogs |
| `--shell` | `#f4f5f6` | Dock tab bars, context strips, quiet fields |
| `--shell-strong` | `#eceef0` | Hover on quiet controls |
| `--ink` | `#24272d` | Primary text and active labels |
| `--ink-strong` | `#1a1d22` | Headings |
| `--body` | `#24272d` | Running text |
| `--muted` | `#737985` | Secondary labels, paths |
| `--faint` | `#9a9ea6` | Counts, hints, disabled metadata |
| `--line` | `#e5e7eb` | Hairlines and panel borders |
| `--line-strong` | `#d8dadf` | Inputs and stronger borders |
| `--accent` | `#08466d` | Primary actions, active navigation, focus |
| `--accent-strong` | `#063650` | Pressed primary actions |
| `--accent-soft` | `#eef3f7` | Quiet hover and selected chrome |
| `--accent-line` | `#c9d9e4` | Links, focus borders, active chips |
| `--danger` | `#a33b33` | Read failures, permission requests |
| `--danger-soft` | `#fbf1ef` | Error surfaces |

One deep-blue accent carries navigation, selection, and action; teal is no longer
a separate interface identity. No warm cream, orange, pastel timeline, gradients,
glass, or decorative elevation. Depth is a 1px hairline and white-on-warm-white
contrast; menus, dialogs, and floating chips use `--shadow-popover` or
`--shadow-float`, both neutral, offset downward, and under 20% opacity.

## Type

- Interface: `MiSans`, then `Segoe UI`, `PingFang SC`, `Microsoft YaHei`,
  `Noto Sans SC`, and the system sans stack.
- Code, paths, and measurements: `JetBrains Mono`, `Consolas`,
  `SFMono-Regular`, `Cascadia Mono`, `Courier New`.
- Start heading 28px/600; primary navigation 13px; body 14px; tree and
  explorer rows 13px; panel labels, secondary controls, and counts are at least
  11px; file and Dockview tabs are 12.5px; Monaco code
  13px/22px; the docs reader 14.5px/1.75 with an 800px reading cap; other
  Markdown surfaces keep 13.5px/1.7.
- The references keep large display at weight 400. In the workbench, short
  headings use 600 for scanability while hierarchy comes from scale, spacing, and
  hairlines.

## Layout

- Global top bar 54px; workspace dock fills the middle; status bar 26px.
  Primary panel toolbars use a shared 36px height, the Agent control header
  34px, tab strips 32px, and secondary source/theory path rows 30px.
- The first layer is always the global top bar: Heron mark, project switcher,
  centered primary navigation (**工作区 / 算法 / 实验**), Git state when
  space allows, navigation toggle, global search, Coding Agent toggle, settings.
  The window uses native operating-system chrome, so no custom drag region
  competes with these controls.
- The project switcher shows the current project name with its truncated root
  path. Its menu is a single 322px column: open-another-project action, a recent
  list with name and path on separate lines, and refresh/reset/close actions.
  Unavailable folders are labeled and disabled; an empty list states that no
  other recent project exists. The menu closes on outside pointerdown, Tab, or
  Escape; arrow keys, Home, and End move between actions, and Escape returns
  focus to the switcher.
- Below it, the default dock opens with project navigation and the centre; the
  **Coding Agent** starts closed and opens from the top-bar toggle:
  - left 220px group with **项目资源** and **算法模块** as tabs;
  - centre **工作区** with the theory document and read-only source side by side
    as two resizable panels, each with its own tab row.
  A fresh or reset layout records Agent-closed explicitly; a saved layout with an
  open Agent is restored as saved.
- The centre owns the working surfaces: **工作区** (theory/source split),
  **算法** (a real `code/` module index), and **实验** (experiment files). Only
  one is visible at a time; the others stay cached so source scroll, selection,
  split state, theory document state, and experiment selection survive
  navigation.
- The centre aims for 400px theory + 24px rail + 480px code. Theory can yield
  up to 8px to keep code and the rail visible. The fresh split starts at 50/50
  and clamps to those widths while keeping the saved ratio intact. With the
  Agent open, the project navigation column hides when that makes both panes
  fit. It returns with its previous tabs and width when there is room. A fresh
  or reset layout uses the 220px navigation width; an older saved 232px width
  can still yield at 1440 with the Agent open because it leaves less than the
  reading budget. An explicit navigation open always wins: the column stays
  visible and the reading area falls back to one pane until the split fits,
  Agent closes, or navigation is closed again.
- If the remaining centre is below 1024px, it shows one pane with an accessible
  **理论 / 代码** switch. The per-mode ratio, manual collapse, file selection,
  and scroll are retained for when the split returns.
- The theory path row keeps **总览**, **区域**, **关联代码**, **复核**, and
  **更多** visible at 1440 and 960. The path ellipsizes before any primary action
  clips; directory, find, AI partition, create-region, undo, and redo live in the
  keyboard-accessible **更多** menu.
- A 30px **实验输出** drawer sits at the bottom of the centre and expands to
  150px. It names the missing project-run entry instead of occupying source space
  permanently.
- Dockview handles only the left/right dock and remembers per project width and
  visibility. The Agent starts closed on a fresh or reset layout; navigation
  starts at 220px and remains open by default at wide widths. Reset also clears
  the per-mode split ratio, pane collapse, and work-mode choice, so the reading
  area returns to the expanded 50/50 split. Automatically hidden panels return
  with their saved widths when space permits, including after reloading a narrow
  window; panels explicitly hidden by the user remain hidden. A panel manually
  reopened below its breakpoint stays open through small resizes and reloads
  until the threshold is crossed again. At widths below 1200px the left group
  closes; below 1000px an open Agent closes. The global navigation remains
  visible and uncramped.
- The project name is a dropdown switcher with recent projects and real actions;
  it is not plain text or a `Heron / Project` breadcrumb. Global search is a
  keyboard-first `Ctrl/Cmd+K` palette over the current project's text files.

## Components

- **Global top bar:** Heron mark, project switcher dropdown (open another
  project, recent projects, refresh, reset layout, close), centered primary
  navigation with a persistent active underline, Git chip when width allows, and
  working icon actions for left navigation, search, Agent visibility, and
  settings. Every control has a real action; there is no fake window chrome.
- **Start screen:** real recent projects from the backend, open project, and a
  quiet map of the workspace areas. No marketing hero.
- **Project resources:** the full project tree with expandable folders and
  selection; code opens source, `theory/` opens the docs surface, `experiments/`
  opens experiments. Binary files are non-previewable and labeled.
- **Algorithm modules:** the centre **算法** surface builds a read-only index
  from real `code/` Python files and their function docstrings. Each module shows
  its public interfaces with input/output signatures, `Theory:` and `Validation:`
  references, and an association status. References are checked only for file,
  heading, and test-function existence; the surface never claims a test passed.
  Modules without evidence are marked 待补充, and non-Python or package-init files
  are listed separately as unregistered. Search, status filters, and direct
  source/theory/test-open actions replace the former file-size list. The left
  **算法模块** tab remains the Explorer's navigation view.
- **Source:** file tabs, a path line with read-only, language, cursor, selection,
  and **分栏** chips, and a read-only Monaco editor with line numbers,
  Python/Markdown syntax, and a comfortable line height. Duplicate basenames add
  their parent folder to the tab label. Open tabs, scroll, and selection are kept
  per tab and restored per project. The split adds the theory reading column with
  a 400px minimum width and can be resized by pointer or keyboard; when the
  centre is too narrow for both columns it degrades to **源码 / 数学原理** tabs
  instead of squeezing formulas.
- **Mathematical principles:** theory-document tabs, a path line, a collapsible
  heading outline, and Markdown/KaTeX rendering from `theory/`, either as the
  **文档** surface or beside source. Each document restores its own scroll
  position. A single 32px footer summarizes region and link counts and the
  current context; long labels, secondary actions, and the full region or link
  lists open in a viewport-constrained disclosure with an accessible name and
  count, Escape/outside dismissal, and focus return. Relative Markdown links
  into `code/` remain explicit associations; the footer says **尚未建立关联**
  when no link exists and marks targets that are missing. No association is
  inferred.
- **Region frames and connectors:** an optional **区域框** layer outlines each
  current region and its linked code range with the region tone at a 4% tint,
  a 1px border at 48%, and a 10px radius; the active pair deepens to 9% and a
  full-tone border. Frames never carry page shadow, never cross the connector
  rail, and their tabs and 10px corner handles are the only pointer targets.
  Curves use the same tone and stay inside the 24px rail. Offscreen ends become
  round edge hints; a mixed-tone group uses one neutral dot with a count
  instead of picking an arbitrary colour. Stale pairs are dashed outlines
  without a code frame or line.
- **Selection menus:** theory and code selections open one shared grouped
  context menu (copy, association, AI, note) with the same 322px column,
  hairline separators, and 28px rows as other menus. AI actions and multi-link
  unlinking open a one-level submenu that flips at the viewport edge instead of
  clipping; hover opens after a short delay, and ArrowRight/ArrowLeft plus
  Enter/Space operate it from the keyboard. Disabled rows name their reason.
  The menu never writes on its own: link and note actions reuse the existing
  review and editing flows, and AI actions fill a read-only prompt or Agent
  draft.
- **Coding Agent:** right panel, 320–420px wide when open; a fresh or reset
  layout starts with it closed. The Dockview tab
  carries the panel title; the internal control header shows only the configured
  runtime, settings, clear, and hide, without a duplicate title. Settings select the runtime
  (ACP, Codex, Codex app-server, Claude, OpenCode, Kimi, or Pi) plus the program
  and arguments. Context chips show the project, current file/selection, and the
  open theory document. Messages stream from the selected runtime; ACP
  permission requests appear as explicit choices, while native runtimes follow
  their own sandbox policy. Agent changes open in a read-only Monaco Diff with
  an **应用修改** action that is disabled because apply, report, and commit are
  not implemented yet. Conversation history is stored per project in local
  storage and restored after closing and reopening the project.
- **Experiments:** a **运行** tab splits into parameters, execution control, and
  results, with the real README and scripts kept as separate read-only tabs.
  Parameters come only from the project's `experiments/experiment.yaml`; the
  control starts and cancels real project runs, and status, duration, metrics,
  logs, and artifacts come from backend records. Missing or invalid
  configurations show a blocker instead of an invented run.
- **Output drawer:** a collapsible, height-adjustable panel inside the centre
  with **输出 / 问题 / 产物** tabs. It reads the experiment feed; while the run
  entry is missing it names the blocker instead of inventing logs. Collapse,
  height, and tab persist per project.
- **Global search:** a modal palette over the real project tree with keyboard
  selection and navigation to source, theory, or experiment files.
- **Dockview:** only the left and right regions are groups; the centre header is
  hidden so the working surface begins directly with its own tabs. Default close
  actions are hidden; the Agent has an explicit hide/reopen path.
- **Status bar:** confirmed Git state or **Git 未检测**, read-only notice, project
  name, source language/encoding and cursor line when applicable, detected
  execution state or **执行 未检测**, and local mode.

## Agent behavior

- Context is explicit and inspectable: current project, current file, selected
  line range and selected text, and the open theory document. The Agent context
  labels the theory document as open; explicit code associations shown in the docs
  reader are not sent to the Agent in this slice.
- The prompt instructs the Agent to separate behavior directly provable from
  source from unverified theoretical inference. The interface repeats that help
  is not validation; only source, tests, and run evidence are evidence.
- Tool permissions are the adapter's explicit requests. Tool logs are not yet
  piped into the output panel.
- Proposed changes are display-only. Heron does not apply them, write a report,
  or commit them in this slice.

## Motion

Dockview supplies drag, resize, and tab transitions. Menus, dialogs, and their
veils enter over 150ms with `--ease-out` or a plain fade; frame tint, connector
activation, and control hovers transition over 160ms. There is no panel entrance
animation. The Agent streaming caret is the one authored loop. All motion is
removed under `prefers-reduced-motion`.

## Content rules

- Real project data only in Tauri mode; there is no browser preview fixture.
- Label absent capabilities where they occur: apply/commit, tool logs, project
  runs, missing association targets, editing. Do not invent experiment status or
  validation.
- Chinese interface copy; English project documentation. Errors name the action
  and recovery.

## Assets

- Logo: `assets/brand/icons/logo-128.png`, project-owned.
- Favicon: `frontend/public/favicon.png`, copied from the logo asset.
- No generated or marketing imagery ships in this surface.

## Accessibility

- Every control has an accessible name; icon-only actions have titles.
- Focus-visible uses the deep blue accent; Dockview tabs and the Monaco read-only
  surface keep keyboard focus visible.
- Monaco content is read-only with `readOnly`/`domReadOnly`; selection and copy
  remain available. Dockview provides keyboard navigation for tabs and groups.
- Agent permission choices are buttons with text labels, not color-only states.

## Not in this slice

Applying Agent changes, reports, commits, snapshots, tool-log streaming, project
runs and run history, project creation/import, editing, automatic or validated
theory-to-code inference beyond explicit Markdown links, scanned-PDF OCR, plugin
browsing, and artifact export.
