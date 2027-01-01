# Design

Start with the acceptance order in the outer workspace [`QUALITY.md`](../../QUALITY.md). The [desktop visual standard](visual-system.md) sets typography, dimensions, spacing, interaction targets and review sizes. The examples below include legacy components and retained surfaces. Check that against the running GPUI implementation, not the legacy examples.

## Surface and stance

The native GPUI desktop puts one passage beside its implementation. Select a paper region, select the matching code, and connect their handles. A saved link must survive reopening the project and support navigation in both directions. When a source location needs review, show the uncertainty before offering navigation.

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

Use the shared color roles in `crates/heron-gpui/src/app/design/tokens.rs`.
Keep the table in sync with those Rust constants.

| Token | Rust constant | Value | Role |
| --- | --- | --- | --- |
| `--canvas` | `BG` | `#F6F8FC` | Window, reading panes, project rail text surface |
| `--surface` | `PANEL` | `#FFFFFF` | Menus, dialogs, notices, review drawer |
| Navigation `--rail-surface` | `SIDEBAR` | `#F5F7FA` | Project tree, navigation masthead and launcher actions |
| `--line` | `BORDER_RGBA` | `#14213D1F` | Hairlines, panel borders, dividers |
| `--overlay` | `OVERLAY_RGBA` | `#FCFDFEFA` | Menus, search and floating panels fill |
| `--ink` | `TEXT` | `#18243B` | Primary text and active labels |
| `--ink-2` | `MUTED` | `#606775` | Secondary labels, paths, menu titles |
| `--ink-3` | `DISABLED` | `#75839A` | Tertiary metadata and counts |
| `--accent` | `ACCENT` | `#334EB5` | Primary actions, selection, focus |
| `--accent-hover` | `ACCENT_HOVER` | `#263F9B` | Pressed and hovered primary actions |
| `--accent-soft` | `ACCENT_SOFT` | `#E5ECFC` | Quiet selected chrome and tinted actions |
| `--accent-line` | `ACCENT` | `#334EB5` | Focus borders, links, active chips |
| `--danger` | `DANGER` | `#AB2638` | Read failures, destructive actions |
| `--danger-soft` | `DANGER_SOFT` | `#FDECEF` | Error surfaces |

Use the [color and state rules](visual-system.md#color-and-state) for navigation. Selected rows retain a visible indicator. Keep the annotation palette independent of the chrome.

One indigo accent carries navigation, selection, and action. There is no warm
cream, orange, pastel timeline, gradient, glass, or decorative elevation.
Depth is a 1px hairline and white-on-canvas contrast; menus, dialogs, and
floating chips use `--shadow-float` (`0 4px 14px rgb(18 22 30 / 8%)`) or
`--shadow-popover`, both neutral, offset downward, and under 20% opacity.

### Region marks

Use a translucent background and a thin outline for each block. Related endpoints and their curve share a tone. Nested blocks can have a different tone. Indigo remains the action accent. Use location, focus, indentation and names alongside color. See [blocks and wires](visual-system.md#blocks-and-wires).

## Type

Use the [shared text roles](visual-system.md#text). The native interface uses 12px metadata, 13px controls and 16px headings. Source uses 12.5px type on a 20px line. Keep the gutter and connection handles aligned with the editor baseline.

## Layout and chrome

- The 48px project bar orders 文档, 算法, 快照, 写作 and 设置. Search, MCP and 文件/项目 stay on the right. The custom title bar reserves space for the system controls. The system title bar omits those controls.
- With no project open, welcome and settings each offer one 打开项目 button. An active project adds search, MCP and 文件/项目 with project switching, YAML import, export and refresh. Quick Open lives on the filename button or the empty document surface. Other views put this command in 文件/项目. Use arrows to select, Enter to confirm and Escape to return focus. Ctrl+P opens files. Ctrl+Shift+F searches the current project.
- Each view returns a [Workspace](../crates/heron-gpui/src/app/shell/workspace.rs). The same renderer places optional tools, the object list, the work surface and any details. The project bar stays in place when a file opens. Settings has a group list and the selected group only. Empty snapshot history and unavailable draft actions take no space.
- The 40px document toolbar sits below the project bar. The paper target returns to the passage and the code target reveals the verified line range. The association count opens the inspector. **⋯** holds only commands for the open document.
- At 960px keep the file and both location targets usable. Show the full path on hover. When a page has no space for a note, show **批注** and reveal its complete text on hover. An unresolved location takes precedence.

- The split uses **one 1px hairline** between panes with a **6px drag hot
  zone**. A 3×26px grip appears only on hover, focus, or drag; there is no
  permanent colored bar. The 24px connector rail stays transparent so curves
  have room.
- Reset restores the default pane ratio, focus mode and reading navigation.
## Components

- The welcome view offers **打开项目** and explains the first connection. Project-dependent actions become available after opening a project. Settings remain available without one.
- The project name is available in the shell header. Open files from the tree or with Ctrl+P. Keep project and reading actions in separate menus.

- Native PDF pairs put **对照**, **文件**, **符号** and **目录** in the same rail. Each paper heading carries its page. Each implementation gets its own file and line range. The file tree and its refresh action use the full Files view.
- Legacy reading navigation groups documents, cards in page order and linked source
  files. Place the chapter list and page shortcuts beside the paper entry. Keep
  the current card visible when the index changes. Filter cards in the current document. Preserve the query and expanded
  directories in the separate file view. Let readers resize the rail and each
  scrollable group independently.
  Show one return target below the list. A pin preserves that target across
  sessions independently of the current viewport.
- Below 1150px the rail overlays the split. Ctrl+B toggles it. Escape clears
  the focused filter before dismissing the drawer. See the [navigation rules](visual-system.md#navigation-and-resume).
- **Algorithm modules:** the centre **算法** surface builds a read-only index
  from real `code/` Python files and their function docstrings. Each module shows
  its public interfaces with input/output signatures, `Theory:` and
  `Validation:` references, and a reference status. 引用完整 counts modules with the required references. The document page counts saved paper links separately. References are checked
  only for file, heading, and test-function existence; the surface never claims
  a test passed. Modules without evidence are marked 待补充. Search, status
  filters, and direct source/theory/test-open actions replace the former
  file-size list.
- **Source:** The native editor uses the shared code scale. File tabs carry an unsaved
  marker. Save with Ctrl/Cmd+S or the file header action. Restore requires
  confirmation. The draft stays available across file switches.
- **Mathematical principles:** a shared document tab and path header, a
  collapsible heading outline, and Markdown/KaTeX rendering from `theory/`,
  either as the **文档** surface or beside source. Each document restores its
  own scroll position. A single 28px footer summarizes region and link counts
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
- **Snapshots** keep capture, comparison and recovery local. With no snapshot yet, offer one capture action that explains the YAML export.
- **Writing** lists Markdown drafts next to the editor and preview. Preserve unsaved work when changing views.
- **Global search** supports keyboard selection and navigation to files, text and symbols. Escape restores the previous editor focus.
- **MCP** opens a separate drawer with connection status and requests. Keep request details available for review.
- **Settings** uses a dedicated page with 通用, 窗口, 数据 and 关于. Keep the content within an 840px column and allow scrolling.
- **Status** uses a 28px row. Keep the action result and association count visible. Closing guards unsaved edits and pending writes.

## States and materials

- **Menus and popovers:** `--surface` background, 1px `--line` border, 8px
  radius, `--shadow-float`, 6px padding. Menu titles are 12px `--ink-2`, never
  a colored header band.
- **Dialogs:** `--surface`, 1px `--line`, 12px radius, light shadow, 12px
  `--ink-2` titles. Return focus to the invoking surface after dismissal.
- **Review drawer:** a bottom sheet inside the reading pane on `--surface`
  with a 1px top hairline, 12px `--ink-2` title, and 8px-radius review items;
  actions are 28px buttons. Escape and the close control dismiss it and return
  focus to its trigger.
- **MCP drawer** distinguishes pending decisions, connection status and recent messages.

- **Notices and toasts:** one-line inline notices use `--shell` or
  `--accent-soft` with a hairline; floating copy notices use a 1px border, 8px
  radius, and light shadow. Errors use `--danger-soft` with `--danger` text, not
  a colored band.
- **Empty, loading, and error states:** every surface states what is missing
  and what the user can do. Loading uses a quiet text line or a small spinner,
  never a full-surface skeleton flash.
- **Scrollbars:** thin, `--line-strong` thumb on a transparent track, 8px
  visual thickness.
- **Focus:** a 2px `--accent` ring with 1px offset on every interactive surface,
  including tabs, the split divider, and the source editor.

## Motion

Hover, selection, and expansion transitions run 150–200ms with
`cubic-bezier(0.2, 0, 0, 1)`. Menus and dialogs enter with a 150ms fade or a
small downward move; there is no panel entrance animation. No gradients, glass,
or heavy shadow. All motion is removed under `prefers-reduced-motion`.

## External tools

External clients connect through the local MCP server. Show the requested operation and its effect before approval. Keep the project and selection visible while reviewing requests.

## Content rules

- Real project data only in the desktop app; there is no browser preview fixture.
- Label unavailable actions and missing association targets where they occur.
  Show validation only from recorded evidence.
- Chinese interface copy; English project documentation. Errors name the action
  and recovery.

## Assets

Use the full-color heron from `assets/brand/icons` beside the application name on the native project bar and on the welcome screen. Embed the PNG so the mark is available when the executable is launched outside the repository.

## Accessibility

- Every control has an accessible name; icon-only actions have titles.
- Check all three ink levels against the light project tree and its hover states.
- Focus-visible uses the indigo accent; workspace tabs and the source editing
  surface keep keyboard focus visible.
- The native editor supports direct project text editing. Protected metadata stays read-only.
- MCP permission choices are buttons with text labels, not color-only states.
- Selected states are never color-only: rows add a bar, frames add a label and
  a deeper border, and menu items keep their text.

## Not in this slice

The earlier design slice excluded Agent operations, project creation,
editing, inferred associations, OCR, plugin browsing, artifact
export and a dark theme. Those exclusions describe that historical slice.
The current reading desk requires editable source.
