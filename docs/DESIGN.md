# Design

Start with the acceptance order in the outer workspace [`QUALITY.md`](../../QUALITY.md). The [desktop visual standard](visual-system.md) sets typography, dimensions, spacing, interaction targets and review sizes. The examples below include legacy components and retained surfaces. Check [native coverage](migration/parity.md#status-rules) separately.

## Surface and stance

Design the workspace around **突出当前对照** (layout option A). A light outline,
paper reader and editable source share one window. Show the current passage,
implementation and line range together. Keep project search and the card library
in the header. Keep algorithm, experiment, Agent and output tools outside the
primary reading flow.

The earlier palette review selected **工作台** (palette B) and retired **纸墨**
(palette A, warm paper, serif text and terracotta accents). The later layout
choice kept a light sidebar and emphasized the current comparison. These option
letters belong to separate design reviews. The [ledger](research-desk.md#decision-coverage)
uses A through D for product phases.

The visual reference combines:

- [Cursor DESIGN.md](https://github.com/VoltAgent/awesome-design-md/blob/main/design-md/cursor/DESIGN.md)
  for code-first reading, white paper, hairlines, and compact developer tools.
- [Linear DESIGN.md](https://github.com/VoltAgent/awesome-design-md/blob/main/design-md/linear.app/DESIGN.md)
  for precise hierarchy and restrained interface layering.

Both references describe marketing sites. Only their visual discipline is
adapted; the hero, card stack, pricing rhythm, and CTA bands are not copied.

## Color

Use shared color roles. The `Value` column is copied from
`crates/heron-gpui/src/app/design/tokens.rs`; the `Rust constant` column names the
constant that has to be used, so this table and the code cannot drift apart. A
`—` row has no constant yet: use the fallback in its note rather than inventing a
color.

| Token | Rust constant | Value | Role |
| --- | --- | --- | --- |
| `--canvas` | `BG` | `#F6F7F9` | Window, reading panes, project rail text surface |
| `--surface` | `PANEL` | `#FFFFFF` | Menus, dialogs, notices, review drawer |
| Navigation `--rail-surface` | `SIDEBAR` | `#F9FAFB` | Project tree, navigation masthead and launcher actions |
| `--line` | `BORDER_RGBA` | `#14213D1F` | Hairlines, panel borders, dividers |
| `--overlay` | `OVERLAY_RGBA` | `#FCFDFEFA` | Menus, search and floating panels fill |
| `--ink` | `TEXT` | `#181B21` | Primary text and active labels |
| `--ink-2` | `MUTED` | `#606775` | Secondary labels, paths, menu titles |
| `--ink-3` | `DISABLED` | `#939BA9` | Tertiary metadata and counts |
| `--accent` | `ACCENT` | `#245BD7` | Primary actions, selection, focus |
| `--accent-hover` | — | — | Pressed and hovered primary actions |
| `--accent-soft` | `ACCENT_SOFT` | `#E8EEFF` | Quiet selected chrome and tinted actions |
| `--accent-line` | — | — | Focus borders, links, active chips |
| `--danger` | `DANGER` | `#B42331` | Read failures, destructive actions |
| `--danger-soft` | — | — | Error surfaces |

Three roles are in this table but not in the code yet, so they must not be
invented per page: pressed and hovered accents change surface (`ACCENT_SOFT`) or
background instead of adding a darker accent; focus rings and links use `ACCENT`;
destructive surfaces keep `PANEL` with a `DANGER` border until a `DANGER_SOFT`
constant lands. `--ink-3` reuses `DISABLED`, the only tertiary gray in code — the
constant is named for the disabled state and serves both.

Navigation follows the `light rail roles`（`../frontend/src/styles/visual-system.css`）
and [color and state rules](visual-system.md#color-and-state). Use dark text on
a cool light surface. Highlight the active row and show the open document and
source with checkmarks. The dark sidebar from the earlier palette study is retired.

One indigo accent carries navigation, selection, and action. There is no warm
cream, orange, pastel timeline, gradient, glass, or decorative elevation.
Depth is a 1px hairline and white-on-canvas contrast; menus, dialogs, and
floating chips use `--shadow-float` (`0 4px 14px rgb(18 22 30 / 8%)`) or
`--shadow-popover`, both neutral, offset downward, and under 20% opacity.

### Region marks

Use a translucent background and a thin outline for each block. Related endpoints and their curve share a tone. Nested blocks can have a different tone. Indigo remains the action accent. Use location, focus, indentation and names alongside color. See [blocks and wires](visual-system.md#blocks-and-wires).

## Type

Use the [shared text roles](visual-system.md#text) in all components. The interface uses Inter with Heron Sans for Chinese. Code uses Heron Mono.

- The offline bundle is Inter variable (48,256 bytes), Noto Sans SC 400/600
  subsets (1,034,724 + 1,053,544 bytes), and JetBrains Mono 400 (21,168 bytes):
  **2,157,692 bytes (2.06 MiB)**. MiSans,
  Noto Serif SC, and the `Heron UI` / `Heron Serif` families were removed with
  the 纸墨 palette. Licenses remain in `frontend/public/fonts/NOTICE.md`.

## Layout and chrome

- Apply the [desktop geometry rules](visual-system.md#geometry). The app bar contains the Heron mark, sidebar toggle, project switcher, search and card library. Above both readers, pair the active passage with its function and live line range. Open the picker downwards. Follow the [large display sizes](visual-system.md#large-displays) for both the interface and editor.
- Display the active path once. Multiple files use the same header row as the actions. Keep the selected tab in view and leave the full path available on hover.
- Keep the zoom controls beside the PDF footer actions. Reserve the left margin for note pins and the Monaco glyph margin for connector endpoints.

- In the narrow split (below 1180px centre width) only the **active pane**
  shows its full head actions. Every other pane keeps its path and a `···`
  menu that still owns every action: region frames, link creation, document
  operations, and file operations. The active pane follows the last pointer or
  focus interaction.
- The theory head keeps **标记**, **关联**, and **⋯** at every width. The
  **⋯** menu owns 目录, 查找, AI 分区, 建区域, 关联代码, 撤销/重做, 总览, the
  region list, and 复核关联. At narrow split widths the inactive head keeps
  only its path and **⋯**. Paths ellipsize before any primary action clips.
- The split uses **one 1px hairline** between panes with a **6px drag hot
  zone**. A 3×26px grip appears only on hover, focus, or drag; there is no
  permanent colored bar. The 24px connector rail stays transparent so curves
  have room.
- Reset restores the default pane ratio, focus mode and reading navigation.
- The project name is a dropdown switcher with recent projects and real
  actions. Global search is a keyboard-first `Ctrl/Cmd+K` palette over the
  current project's text files.

## Components

- Show the Heron mark and name once in the workspace header beside the navigation toggle.
  Align the project switcher with the reading area. Group project search and
  the card library on the right.
- On launch, use a full-height left column for opening, creating and importing
  projects. The right side lists recent projects with the last document and
  remembered PDF page when available, followed by the local example.
- Reading navigation groups documents, cards in page order and linked source
  files. Place the chapter list and page shortcuts beside the paper entry. Keep
  the current card visible when the index changes. Filter cards in the current document. Preserve the query and expanded
  directories in the separate file view. Let readers resize the rail and each
  scrollable group independently. Keep experiments out of both views.
  Show one return target below the list. A pin preserves that target across
  sessions independently of the current viewport.
- Below 1150px the rail overlays the split. Ctrl+B toggles it. Escape clears
  the focused filter before dismissing the drawer. See the [navigation rules](visual-system.md#navigation-and-resume).
- **Algorithm modules:** the centre **算法** surface builds a read-only index
  from real `code/` Python files and their function docstrings. Each module shows
  its public interfaces with input/output signatures, `Theory:` and
  `Validation:` references, and an association status. References are checked
  only for file, heading, and test-function existence; the surface never claims
  a test passed. Modules without evidence are marked 待补充. Search, status
  filters, and direct source/theory/test-open actions replace the former
  file-size list.
- **Source:** Monaco uses the shared code scale, from 13/20 at the base tier to 14/22 on wide screens. File tabs carry an unsaved
  marker. Save with Ctrl/Cmd+S or the file header action. Restore requires
  confirmation. The draft stays available across file switches.
- **Mathematical principles:** a shared document tab and path header, a
  collapsible heading outline, and Markdown/KaTeX rendering from `theory/`,
  either as the **文档** surface or beside source. Each document restores its
  own scroll position. A single 32px footer summarizes region and link counts
  and shows context only when the pair navigator does not already identify the region.
- **Blocks and connectors.** Reading keeps text selectable. Use 框选 to mark a
  PDF area, a passage, lines or a symbol. Each block persists on its own.
  Draw a smaller block inside another for a closer correspondence. Drag an edge
  dot to another block in either direction, or use 连线 and choose the ends.
  Select a curve in that mode to disconnect it. The two endpoints stay in place.
  The short row above both panes shows the current pair, file and line range.
  Keep labels off the paper. Use corner grips for resizing, arrow keys to
  adjust a frame margin and Home to reset that margin. Stale targets never
  draw a confident link. Offscreen targets become edge hints.
- **Selection menus:** theory and code selections open one shared grouped
  context menu (copy, association, AI, note). The menu is a 1px `--line`
  bordered surface, 8px radius, light shadow, 13px items at 32px rows, and 6px
  item radius. Titles are 12px `--ink-2` with no colored band; disabled rows
  are 45% opaque with a reason; dangerous rows use red text only. Submenus flip
  at the viewport edge instead of clipping.
- **Coding Agent:** right panel, 320–420px wide when open; starts closed. Its
  head shows the configured runtime, settings, clear, and hide. Context chips
  show the project, current file/selection, and open theory document. Messages
  stream from the selected runtime; ACP permission requests appear as explicit
  choices. Agent changes open in a read-only Monaco Diff with a real **应用修改**
  action.
- **Experiments:** a **运行** tab splits into parameters, execution control, and
  results, with the real README and scripts kept as separate read-only tabs.
  Parameters come only from `experiments/experiment.yaml`; the control starts
  and cancels real project runs, and status, duration, metrics, logs, and
  artifacts come from backend records.
- **Output drawer:** a collapsible, height-adjustable panel inside the centre
  with **输出 / 问题 / 产物** tabs. It reads the experiment feed and is absent
  from layout while empty.
- **Global search:** a modal palette over the real project tree with keyboard
  selection and navigation to source, theory, or experiment files.
- **Status bar:** confirmed Git state or **Git 未检测**, read-only notice,
  project name, source language/encoding and cursor line when applicable,
  detected execution state or **执行 未检测**, and local mode. Exactly 24px.

## States and materials

- **Menus and popovers:** `--surface` background, 1px `--line` border, 8px
  radius, `--shadow-float`, 6px padding. Menu titles are 12px `--ink-2`, never
  a colored header band.
- **Dialogs:** `--surface`, 1px `--line`, 12px radius, light shadow, 12px
  `--ink-2` titles. The settings dialog is mounted at the workspace root and
  never resizes or opens a dock panel.
- **Review drawer:** a bottom sheet inside the reading pane on `--surface`
  with a 1px top hairline, 12px `--ink-2` title, and 8px-radius review items;
  actions are 28px buttons. Escape and the close control dismiss it and return
  focus to its trigger.
- **Agent panel:** 34px control head, quiet status dot, and real empty,
  loading, permission, error, and history-warning states. Empty states name the
  missing configuration and offer the action that fixes it.
- **Notices and toasts:** one-line inline notices use `--shell` or
  `--accent-soft` with a hairline; floating copy notices use a 1px border, 8px
  radius, and light shadow. Errors use `--danger-soft` with `--danger` text, not
  a colored band.
- **Empty, loading, and error states:** every surface states what is missing
  and what the user can do. Loading uses a quiet text line or a small spinner,
  never a full-surface skeleton flash.
- **Scrollbars:** thin, `--line-strong` thumb on a transparent track, 8px
  visual thickness; Monaco keeps its own 8px scrollbars.
- **Focus:** a 2px `--accent` ring with 1px offset on every interactive surface,
  including Dockview tabs, the split divider, and the source editor.

## Motion

Hover, selection, and expansion transitions run 150–200ms with
`cubic-bezier(0.2, 0, 0, 1)`. Menus and dialogs enter with a 150ms fade or a
small downward move; there is no panel entrance animation. No gradients, glass,
or heavy shadow. All motion is removed under `prefers-reduced-motion`.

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
- Proposed changes are display-only in the transcript but can be applied through
  the Diff's **应用修改** action when the adapter provides a change.

## Content rules

- Real project data only in the desktop app; there is no browser preview fixture.
- Label unavailable actions and missing association targets where they occur.
  Show experiment status and validation only from recorded evidence.
- Chinese interface copy; English project documentation. Errors name the action
  and recovery.

## Assets

- Use the same project-owned heron artwork from `assets/brand/icons/logo-128.png`
  in the splash, start screen (64px), and workspace header (32px). Show the
  brand only once on the start screen. Keep the original colors and aspect ratio.
- Favicon: `frontend/public/favicon.png`, copied from the logo asset.
- No generated or marketing imagery ships in this surface.

## Accessibility

- Every control has an accessible name; icon-only actions have titles.
- Check all three ink levels against the light project tree and its hover states.
- Focus-visible uses the indigo accent; Dockview tabs and the Monaco editing
  surface keep keyboard focus visible.
- Monaco supports direct project text editing. Protected metadata stays read-only.
- Agent permission choices are buttons with text labels, not color-only states.
- Selected states are never color-only: rows add a bar, frames add a label and
  a deeper border, and menu items keep their text.

## Not in this slice

The earlier design slice excluded Agent operations, project creation,
editing, experiments, inferred associations, OCR, plugin browsing, artifact
export and a dark theme. Those exclusions describe that historical slice.
The current reading desk requires editable source.
