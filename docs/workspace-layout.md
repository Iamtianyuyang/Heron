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
| 文档 | Files, paper outline or code structure | Paper, source or the aligned pair | Drag between the two block handles to connect them. |
| 算法 | Filtered modules | Implementation, interfaces, references and missing information | Select a module to inspect its implementation. |
| 快照 | Recent snapshots in this session | Empty state, saved files or a comparison | Save the first snapshot, then compare changes against the selected snapshot. |
| 写作 | New draft form and existing drafts | Markdown editor or preview | Create the first draft, then save edits to the open draft. |
| 设置 | 通用, 窗口, 数据 and 关于 | Only the selected group | Change the setting in place. Indicate when restarting the window is necessary. |

## Where commands live

Give each action one visible entry per state. Prefer a direct target for frequent actions and keep them within two steps. Project commands belong in the global bar. File commands belong in the task toolbar. Actions on a block or wire belong beside the selection. Keep the existing gestures for selection, wiring, reconnection, panning and zooming.

* Before a project opens, the welcome surface offers 打开项目. Settings offers the same command in the bar when the welcome surface is absent. A lock conflict leaves the current project intact. On startup the welcome surface explains how to retry.
* With a project open, 搜索 opens content search. The filename opens Quick Open on the reading desk. An empty document offers it in the center. Where neither is available, 文件/项目 contains the command. `Ctrl+P` works across the project. `Ctrl+Shift+F` or `Ctrl+K` searches content.
* Use `Ctrl+T` to search symbols in the active file. All three search modes respect unfinished input. The MCP button in the global bar opens and closes the dock. After closing it from a focused field, focus returns to the workspace and the field retains its value.
* Use arrow keys to select a file command, Enter to run it and Escape to return focus. The pointer and keyboard use the same command list. The document overflow menu has no page tabs or project commands.
* Select a wire to expose its original passage and source range. After a page change, 返回原文 returns to the linked page. 退出并排 switches to a single paper. The two commands have separate effects. A compact 批注 target reveals the full reason on hover. A source mismatch takes priority over navigation to an unverified range.
* Undo follows the active editor. The pair menu distinguishes source text from annotations. A saved draft retains selection, scrolling and undo history when revisited in the same session. Changing the draft or project invalidates the corresponding history. Unsaved writing blocks navigation until saved. Source buffers retain their own save and close guards.
* Opening, creating and reloading a draft check the editor revision when the read finishes. If the user typed or started composing, keep the active buffer and its history. A newly created file remains in the list. Saving records the submitted text as the baseline, so later edits remain unsaved. Keep the user on the page until the pending save completes.
* Do not interrupt an input method composition or an active drag. Close overlays before applying their commands. Recovery and pending writes must keep their protections across page changes. Show a snapshot failure once and preserve the recovery action if another message takes its place.

## Extending the shell

Return `Workspace::new(body)` from a page renderer and supply only the optional regions it needs. Reuse `toolbar()`, `rail()`, the [design tokens](../crates/heron-gpui/src/app/design/tokens.rs) and the shared controls. `render_workspace` attaches MCP once. The document branch delegates paired geometry to the split surface and uses the shell slots for standalone documents.

## Regression checks

* Switch among all five pages at 960 × 640, 1440 × 900, 1920 × 1080 and 2560 × 1440. Verify fixed navigation bounds, visible actions and the work surface ending at the status strip. Record simulated sizes separately from native captures.
* Open a long path, edit text and save. Keep 保存 and 完成 stationary when the dirty indicator or line number changes. Test keyboard and pointer access to Quick Open. Test an empty project, an occupied project and a failed switch.
* Create both blocks and a wire. Save a reason, reopen, follow both ends and check the original files. Exercise a long note, a changed source file and a return from another page. Test text and annotation undo independently.
* Check empty snapshot and draft states, unsaved work, composition, pending writes, recovery and the active settings group. Check a tree reveal at the end of a large directory page as well as a narrow-window reopen.
