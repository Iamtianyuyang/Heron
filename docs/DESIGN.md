# Design

## Surface and stance

Heron's frontend is a research IDE and Coding Agent workbench, not a
single-purpose scientific calculator. A local project opens into one dockable
desktop surface with three core areas — algorithm modules, source beside
mathematical principles, and research experiments — plus a persistent Coding
Agent panel that works across all three.

The owner selected **B 工作台** as the final direction. The earlier **A 纸墨**
candidate (warm paper, serif body, terracotta accent, theme switch) is retired:
the token layer and one B value set remain, and there is no second skin, no
`?theme=` switch, and no serif reading face.

The visual reference combines:

- [Cursor DESIGN.md](https://github.com/VoltAgent/awesome-design-md/blob/main/design-md/cursor/DESIGN.md)
  for code-first reading, white paper, hairlines, and compact developer tools.
- [Linear DESIGN.md](https://github.com/VoltAgent/awesome-design-md/blob/main/design-md/linear.app/DESIGN.md)
  for precise hierarchy and restrained interface layering.

Both references describe marketing sites. Only their visual discipline is
adapted; the hero, card stack, pricing rhythm, and CTA bands are not copied. The
previous `assigned.html` workspace is historical for this branch.

## Color

The values below are locked. Components use the variables, never literal
colors, so a future change touches one layer.

| Token | Value | Role |
| --- | --- | --- |
| `--canvas` | `#FBFBFC` | Window, reading panes, project rail text surface |
| `--surface` | `#FFFFFF` | Menus, dialogs, notices, review drawer |
| `--rail` | `#171A21` | Dark project tree and module navigation |
| `--line` | `#E6E7EB` | Hairlines, panel borders, dividers |
| `--ink` | `#14161A` | Primary text and active labels |
| `--ink-2` | `#5C626C` | Secondary labels, paths, menu titles |
| `--ink-3` | `#9AA0AA` | Tertiary metadata and counts |
| `--accent` | `#3157D5` | Primary actions, selection, focus |
| `--accent-hover` | `#2746B0` | Pressed and hovered primary actions |
| `--accent-soft` | `#EBEFFB` | Quiet selected chrome and tinted actions |
| `--accent-line` | `#C7D3F4` | Focus borders, links, active chips |
| `--danger` | `#A33B33` | Read failures, destructive actions |
| `--danger-soft` | `#FBF1EF` | Error surfaces |

The dark rail maps its own ink levels: primary text `#E7E9EE`, secondary
`#98A0AF`, tertiary `#7F8796`, line `#2A2F3A`, accent `#8EA6FF`. Selected rows
use a 10% accent tint over the rail plus a 2px accent bar on the left; text
contrast reaches WCAG AA at every level.

One indigo accent carries navigation, selection, and action. There is no warm
cream, orange, pastel timeline, gradient, glass, or decorative elevation.
Depth is a 1px hairline and white-on-canvas contrast; menus, dialogs, and
floating chips use `--shadow-float` (`0 4px 14px rgb(18 22 30 / 8%)`) or
`--shadow-popover`, both neutral, offset downward, and under 20% opacity.

### Region tones

Every region keeps one tone on both sides of its pair: the theory frame, the
code frame, the connector, the row bar, and the line highlight all use the same
`--region-N`. Tones are never chosen per side.

| Tone | Value | Soft |
| --- | --- | --- |
| slate | `#5B7A9E` | `#E9EEF4` |
| teal | `#4E8C82` | `#E6F0EE` |
| violet | `#7A6FA8` | `#EC EAF4` |
| amber | `#A88343` | `#F3EDE1` |
| rose | `#A8657A` | `#F4E8EC` |
| 6 | `#6B7F96` | `#E9EDF1` |
| 7 | `#4F7A66` | `#E5EFEA` |
| 8 | `#8A7080` | `#F1E9ED` |

A region's tone comes from its stored color index or a stable hash of its id, so
the pairing survives reloads. A mixed-tone group uses one neutral dot with a
count instead of picking an arbitrary colour.

## Type

- Interface: **Inter** first, then **Noto Sans SC / 思源黑体** (declared as
  `Heron Sans`), then PingFang SC, Microsoft YaHei, and the system sans stack.
- Code, paths, and measurements: **JetBrains Mono**, then Consolas and
  Cascadia Mono.
- Theory body: 15.5px/1.75 in the sans stack, letter-spacing 0; headings use
  weight 600 and scale (h1 25px, h2 19px, h3 16px). No serif reading face.
- UI text 13px; tree and explorer rows 13px; panel labels, menu titles, and
  secondary controls 12px; status and metadata at least 11px; menu items 13px;
  file and Dockview tabs 12.5px; code 12.5px/1.65 (Monaco line height 21px);
  the docs reader 14.5px/1.75 with a 70ch cap.
- The offline bundle is Inter variable (48,256 bytes), Noto Sans SC 400/600
  subsets (1,034,724 + 1,053,544 bytes), and JetBrains Mono 400 (21,168 bytes):
  **2,157,692 bytes (2.06 MiB)**. MiSans,
  Noto Serif SC, and the `Heron UI` / `Heron Serif` families were removed with
  A. Licenses remain in `frontend/public/fonts/NOTICE.md`.

## Layout and chrome

- Chrome is exactly three persistent bands: **44px global top bar**, **32px
  panel head**, **24px status row**. There is no other permanent horizontal
  bar; file tabs appear only when a pane has two or more files, and the output
  drawer is zero-height while empty.
- The global top bar holds the Heron mark, project switcher, centered primary
  navigation (**工作区 / 算法 / 实验**), and working actions for navigation,
  search, Coding Agent, and settings. Every visible control has an action; the
  former theme toggle (sun) is gone with A.
- The dark project tree is visible at **≥1280px**. Below 1280 it hides and the
  top bar's **导航** action opens it; the action shows its text label at those
  widths. A manually opened tree stays until the user closes it or the window
  crosses the breakpoint again.
- The centre aims for 400px theory + 24px rail + 480px code. **At 960px the
  navigation yields and both panes stay visible**; a single pane or focus mode
  is only an explicit user choice (collapsed rail or the narrow fallback below
  896px), never the 960 default.
- In the narrow split (below 1180px centre width) only the **active pane**
  shows its full head actions. Every other pane keeps its path and a `···`
  menu that still owns every action: region frames, link creation, document
  operations, and file operations. The active pane follows the last pointer or
  focus interaction.
- The theory head keeps **区域框**, **关联**, and **⋯** at every width. The
  **⋯** menu owns 目录, 查找, AI 分区, 建区域, 关联代码, 撤销/重做, 总览, the
  region list, and 复核关联. At narrow split widths the inactive head keeps
  only its path and **⋯**. Paths ellipsize before any primary action clips.
- The split uses **one 1px hairline** between panes with a **6px drag hot
  zone**. A 3×26px grip appears only on hover, focus, or drag; there is no
  permanent colored bar. The 24px connector rail stays transparent so curves
  have room.
- Dockview handles only the left/right dock and remembers per project width and
  visibility. The Agent starts closed; navigation starts open at 220px.
  Reset clears split ratio, pane collapse, and work mode. The Agent closes below
  1000px; the navigation closes below 1280px.
- The project name is a dropdown switcher with recent projects and real
  actions. Global search is a keyboard-first `Ctrl/Cmd+K` palette over the
  current project's text files.

## Components

- **Global top bar:** Heron mark, project switcher (open another project,
  recent projects, refresh, reset layout, close), centered primary navigation
  with a persistent 1px active underline, and icon actions for navigation,
  search, Coding Agent, and settings. Icons are 16px, 28px hit targets.
- **Start screen:** a quiet anchor at the top of a 560px column — a 16px
  monochrome **Heron** wordmark with a 12px 本地科研工作区 line — then one open
  field and the real recent-project list. The column starts near the top
  (clamped 72–120px) instead of floating in the vertical centre; there is no
  marketing hero and no large empty band above or below the list.
- **Project resources:** the dark project tree with expandable folders and
  selection; code opens source, `theory/` opens the docs surface, `experiments/`
  opens experiments. Binary files are non-previewable and labeled. Selected
  rows use the 10% accent tint and 2px left bar.
- **Algorithm modules:** the centre **算法** surface builds a read-only index
  from real `code/` Python files and their function docstrings. Each module shows
  its public interfaces with input/output signatures, `Theory:` and
  `Validation:` references, and an association status. References are checked
  only for file, heading, and test-function existence; the surface never claims
  a test passed. Modules without evidence are marked 待补充. Search, status
  filters, and direct source/theory/test-open actions replace the former
  file-size list.
- **Source:** file tabs, a 32px path head with read-only, language, cursor,
  selection, and **分栏** chips, and a read-only Monaco editor with line
  numbers, Python/Markdown syntax, and 12.5px/1.65 code. Open tabs, scroll, and
  selection are kept per tab and restored per project.
- **Mathematical principles:** theory-document tabs, a 32px path head, a
  collapsible heading outline, and Markdown/KaTeX rendering from `theory/`,
  either as the **文档** surface or beside source. Each document restores its
  own scroll position. A single 32px footer summarizes region and link counts
  and the current context.
- **Region frames and connectors:** an optional **区域框** layer outlines each
  current region and its linked code range with the pair's shared tone: a 7%
  fill (9% when active), a 1px border at 35% (80% when active), and a 10px
  radius. Frames never carry page shadow and never cross the connector rail.
  Frames reserve an 18px top band so their label always sits inside the
  top-left corner: an 11.5px tone-colored region/file name, followed on code
  frames by a mono `L105–L123` in `--ink-2`. There is no white pill and no dot;
  the label never covers a code line, a paragraph, or a scrollbar. When another
  frame's content already occupies that band, the name stays quiet until the
  pair is hovered or focused, so two names never stack on the same line. Curves use
  the same tone and stay inside the 24px rail. Offscreen ends become round edge
  hints. Stale pairs are dashed outlines without a code frame or line.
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
- **Dialogs:** `--surface`, 1px `--line`, 10px radius, light shadow, 12px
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
  including Dockview tabs, the split divider, and the read-only editor.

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
- The dark project tree meets AA contrast at all three ink levels.
- Focus-visible uses the indigo accent; Dockview tabs and the Monaco read-only
  surface keep keyboard focus visible.
- Monaco content is read-only with `readOnly`/`domReadOnly`; selection and copy
  remain available. Dockview provides keyboard navigation for tabs and groups.
- Agent permission choices are buttons with text labels, not color-only states.
- Selected states are never color-only: rows add a bar, frames add a label and
  a deeper border, and menu items keep their text.

## Not in this slice

Applying Agent changes outside the Diff action, reports, commits, snapshots,
tool-log streaming, project runs and run history, project creation/import,
editing, automatic or validated theory-to-code inference beyond explicit
Markdown links, scanned-PDF OCR, plugin browsing, artifact export, and a dark
application theme (the dark rail is a navigation surface, not a theme).
