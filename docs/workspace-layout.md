# Workspace layout

A reader should be able to select a passage, connect it to a source range, and explain the connection without leaving the document. Moving to another page leaves the project and the current pair in place. Returning to 文档 restores the reading context.

## Window regions

The [window](../crates/heron-gpui/src/app.rs) draws the global bar, one workspace, the status strip and any overlays. The [workspace renderer](../crates/heron-gpui/src/app/shell/workspace.rs) lays out the current page. Missing regions consume no space or divider.

| Region | Responsibility | Placement rule |
| --- | --- | --- |
| Global bar | Product, page tabs, project name, project search, MCP, file menu and window controls | Fixed 48 px. Keep the tabs in the same order on every page. Shorten the project name first and expose the full name on hover. Leave a drag target in custom chrome. |
| Task toolbar | Current file or filter, selection, navigation and actions on the current material | At least 40 px when present. Single-file reading and editing share one row. Settings needs no toolbar. |
| Object list | The items that the user can select or create on this page | Default 224 px. The document tree retains its own resize and narrow-window behavior. Hide empty snapshot history. Keep the writing form available without a draft. |
| Work surface | Reading, source, module details, differences, writing or the selected group of settings | Fill the remaining space. In a pair, align the tops of the paper and source. The split surface owns the seam, anchors and wire overlay so that they share one coordinate system. |
| Details | Evidence, notes and actions for the current selection | The document inspector uses 288 px when docked. Use the association count to inspect a pair and 检视 for a single PDF. The MCP dock belongs to the window and can stay open across pages. |
| Status strip | Save results, recovery, warnings and errors | Fixed 28 px. Show project counts only on 文档. Clear completed actions on page changes. Keep unresolved warnings accessible. |

## Pages

| Page | Object list | Work surface | Main action |
| --- | --- | --- | --- |
| 文档 | 对照, 文件, 符号 and 目录 in a PDF pair | Paper, source or the aligned pair | Select a passage to follow its implementation. Drag between two block handles to create a link. |
| 算法 | Filtered modules | Implementation, interfaces, references and missing information | Select a module to inspect its implementation. |
| 快照 | Recent snapshots in this session | Empty state, saved files or a comparison | Save the first snapshot, then compare changes against the selected snapshot. |
| 写作 | New draft form and existing drafts | Markdown editor or preview | Create the first draft, then save edits to the open draft. |
| 设置 | 通用, 窗口, 数据 and 关于 | Only the selected group | Change the setting in place. Indicate when restarting the window is necessary. |

## Returning to the document

The first page button stays in the same place. On another page it reads **返回对照** when a paper and source are open together, or **返回文档** for a single document. Compact windows use a back arrow and the destination.

**画布** keeps the current document open. Use **← 返回论文与代码** above the canvas, the sidebar's **返回**, or the **文档** page button. A single document has **← 返回文档**. On a single PDF, **对照** opens the source comparison. Escape dismisses an active interaction or a new selection before it leaves the canvas. Save or cancel unfinished edits first.

## Reading across columns

The layout uses the project’s existing native GPUI controls. The [Apple split-view guidance](https://developer.apple.com/design/human-interface-guidelines/split-views) informs the separation of navigation and content. [Google’s adaptive layouts](https://developer.android.com/develop/adaptive-apps/guides/canonical-layouts) inform when supporting information can share the screen.

* In a docked PDF pair the four navigation modes sit directly above the object list. File and page controls sit above the paper. A passage label ends at the divider. The corresponding source file, symbol and line range begin on its other side. The header uses the positions of the actual panes, including a resized sidebar, inspector or MCP dock.
* The paper move grip prefers the existing gap above a frame. When the rendered text occupies that gap, check nearby blank areas at either end of the frame. Use the same PDF ink mask as routing. The thin upper and lower resize strokes retain a 12 px vertical pointer target.
* On navigation, keep the selected source range level with its passage when the viewport allows it. If another target for that passage already fits below the first one, use spare rows above the first line to shorten the second path. Keep the first line in view. The adjustment leaves manual ports, deliberate scrolling and research copies alone.
* The upper list in 对照 follows page, top and left coordinates. Its count is the number of implementations per passage. The lower list follows the selected passage and shows its files, symbols and line ranges. Short drawers keep two lines per implementation so two functions in one file remain distinguishable. A constrained toolbar shortens the filename first and retains the line range. Hovering reveals the full source path and identifier. A long annotation scrolls separately. Place a short list's implementations directly below its last passage. When both the note and the summary are empty, a cached PDF excerpt can supply up to two nonempty lines and 132 characters. The inspector identifies other visible implementations using verified symbols from the same file.
* The two lists support arrow keys, Home, End, Enter and Space. Right enters the implementations for the active passage. Left returns to the passage list. Opening a link from a compact navigation drawer returns the space to the paper and code.
* The docked toggle writes only `reading_sidebar_open` in the current app profile. Respect an explicit choice even when the saved page has no active link. Opening or dismissing a compact drawer leaves that preference alone. The project continues to own its sidebar width and paper-to-source split.
* At 1280 px and above with MCP closed the algorithm workspace separates module selection, implementation and validation details. In a narrower window or beside MCP, validation follows the implementation in the same scroll region. Snapshot history, writing drafts and settings reuse the heading and selection styles of the left column.

## List and keyboard behavior

* Tab and Shift+Tab follow the visible page. Editors keep their own indentation keys. Active composition, search and modal controls keep keyboard input. The new-draft title, export title and snapshot copy name have separate focus targets.
* A list of drafts or snapshots has one tab stop. Arrow keys, Home and End move a visible focus indicator. Enter and Space activate that item through the same checks as a click. Moving focus alone never changes the current draft or triggers a restore.
* For repeated module names, show the shortest parent path that distinguishes each file. Down or Enter moves from the filter to the first result. Selecting another row updates the implementation. Expanding the unregistered list reveals the first file and its reason. Collapsing it brings the selected module back into view.
* Preserve the previous document editor's layout bounds while writing. On return, reflow the active pair for the current width. Keep deliberate scrolling when the user has taken control of the source viewport.

## Where commands live

Give each action one visible entry per state. Prefer a direct target for frequent actions and keep them within two steps. Project commands belong in the global bar. File commands belong in the task toolbar. Actions on a block or wire belong beside the selection. Keep the existing gestures for selection, wiring, reconnection, panning and zooming.

* Before a project opens, the welcome surface offers 打开项目. Settings offers the same command in the bar when the welcome surface is absent. A lock conflict leaves the current project intact. On startup the welcome surface explains how to retry.
* With a project open, 搜索 opens content search. The filename opens Quick Open on the reading desk. An empty document offers it in the center. Where neither is available, 文件/项目 contains the command. `Ctrl+P` works across the project. `Ctrl+Shift+F` or `Ctrl+K` searches content.
* Use `Ctrl+T` to search symbols in the active file. All three search modes respect unfinished input. The MCP button in the global bar opens and closes the dock. After closing it from a focused field, focus returns to the workspace and the field retains its value.
* Use arrow keys to select a file command, Enter to run it and Escape to return focus. The pointer and keyboard use the same command list. The document overflow menu has no page tabs or project commands.
* In a pair, show 未保存 beside the edited source name and move 保存源码 out of the menu while edits are pending. Keep the draft switch on the source side and use the paper marker only for changes to the paper. A disk conflict keeps the buffer intact. Identify the affected file by its project path, offer a separate reload confirmation and keep the full error on hover.
* Select a wire to expose its original passage and source range. After a page change, keep the source filename visible beside 返回第 N 页. The button takes the reader to the linked page. 退出并排 switches to a single paper. The two commands have separate effects. A compact 批注 target reveals the full reason on hover. A source mismatch takes priority over navigation to an unverified range.
* Undo follows the active editor. The pair menu distinguishes source text from annotations. A saved draft retains selection, scrolling and undo history when revisited in the same session. Changing the draft or project invalidates the corresponding history. Unsaved writing blocks navigation until saved. Source buffers retain their own save and close guards.
* Opening, creating and reloading a draft check the editor revision when the read finishes. If the user typed or started composing, keep the active buffer and its history. A newly created file remains in the list. Saving records the submitted text as the baseline, so later edits remain unsaved. Keep the user on the page until the pending save completes.
* Do not interrupt an input method composition or an active drag. Close overlays before applying their commands. Recovery and pending writes must keep their protections across page changes. Show a snapshot failure once and preserve the recovery action if another message takes its place.

## Extending the shell

Return `Workspace::new(body)` from a page renderer and supply only the optional regions it needs. Reuse `toolbar()`, `rail()`, `rail_heading()`, `rail_item()`, `start_view()`, the [design tokens](../crates/heron-gpui/src/app/design/tokens.rs) and the shared controls. `render_workspace` attaches MCP once. The document branch delegates paired geometry to the split surface and uses the shell slots for standalone documents.

## Regression checks

On a Windows desktop, run [link-loop.ps1](../scripts/e2e/link-loop.ps1) with `-Binary <path-to-heron-gpui.exe>` after building. The script uses PowerShell and Python 3.12. It copies the bundled FlashAttention PDF, one source file and project metadata to a fresh test directory. Its 1920 × 1080 logical client uses the current monitor scale. Keep the capture, SQLite state and report together under `tmp/e2e`. Check the visible endpoints as well as the stored coordinates. Use `-FailAssert` to confirm that an incorrect link count returns a failure. The driver addresses its own GPUI process and uses isolated profile and index directories.

* Switch among all five pages at 960 × 640, 1440 × 900, 1920 × 1080 and 2560 × 1440. Verify fixed navigation bounds, visible actions and the work surface ending at the status strip. Record simulated sizes separately from native captures.
* Open a long path, edit text and save. Keep 保存 and 完成 stationary when the dirty indicator or line number changes. Test keyboard and pointer access to Quick Open. Test an empty project, an occupied project and a failed switch.
* Create both blocks and a wire. Save a reason, reopen, follow both ends and check the original files. Exercise a long note, a changed source file and a return from another page. Test text and annotation undo independently.
* Check empty snapshot and draft states, unsaved work, composition, pending writes, recovery and the active settings group. Check a tree reveal at the end of a large directory page as well as a narrow-window reopen.
