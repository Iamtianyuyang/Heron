# Research desk

## Read an equation and its implementation in GPUI

Open **对照** and select an outer passage. A short horizontal line or a smooth curve leads to its implementation. Adjacent algorithms can each start at ①. Read a number together with the enclosing passage and color. The sidebar groups steps under their own passage.

Click a colored number on the page to reveal the exact token or the beginning of a multi-line step. Click the code number to return to the paper. Only the destination lifts once. With reduced motion, look for the highlighted range. A function can list its parameters in a different order from the formula. Follow the matching number even when ② appears before ① in the signature. If a passage has several implementations, use **对应代码** to choose the file.

See [the Windows checks](windows-checklist.md#paired-reading-in-gpui) for a reproducible DDPM example.

## Historical workflow

The following sections describe the legacy desktop and product interview decisions. See [the acceptance order](../../QUALITY.md) and [native coverage](migration/parity.md) before using them to plan GPUI work.

Use the library from the start screen to import, annotate or compare local papers before opening a project. Choose **开始复现** to select the target. In a project the same entry adds to the current project. **研究** opens history, associations, goals, writing and draft review. Escape closes the sheet and leaves both main panes mounted.

## First connection

On the start screen, drag the dot beside **在线 softmax 概率** to the assignment on line 213, or select both endpoints with the keyboard. Choose **打开 FlashAttention 论文与源码示例** to open the bundled example. DDPM is a separate research and recovery test fixture.

Choose **对照目录** to see the current paper, its page index and each passage with its implementations. Choose **全部文件** to browse the repository. Expand a passage with Right, move among functions with Up and Down and return with Left. Filter by function or line number to jump to one implementation directly.

Point at a block in either pane. A dashed plus means it is available to connect. A filled dot means there is one connection. A count means there are several. The local toolbar shows **未关联** or **已连** with a count. Press Shift+F10 on the round port to reach the same actions by keyboard. Select **定位代码** or **定位原理** to jump. With several matches, choose the exact file, function and line or paper passage. **断开** removes only that connection. If it has notes or evidence, **断开并保留** keeps them with the paper block. Cancel leaves everything in place.

For a first connection, use **框选** and select a rectangle inside the paper. Choose **开始关联**. Switch files if needed, then click an existing code block or draw one. **确认关联** shows the original area, the saved source and its line numbers. Use **重选终点** to keep the starting block or Escape to cancel. A separately drawn rectangle remains available. **确认连线** saves one association after rechecking the source. Either side can be the starting point. To connect directly, drag a dot onto the opposite block or its dot.

Drag **移动** on the local toolbar to relocate a block. Nested areas move with the outer PDF rectangle. A child stays inside its parent. Drag inside the block to add a child in drawing mode. The editor keeps the width of a horizontal drag on this device. Drag at least 6px across or hold Alt for fine selection. Hold Shift while drawing for whole lines. Other devices use the saved source lines and columns.

To change the size, select the block in **框选** and drag a square or an edge. In reading mode, point inside a frame to reveal the corners. The line number preview shows the range you will save. Escape cancels and **撤销标注** restores a saved change. Use **连线** to drag an existing curve directly onto a different endpoint.

Select a wire in the gap between the paper and code. **改接** lets you choose a replacement block on either side. **断开连线** keeps both blocks and supports undo. Drag horizontally across the same gap to change the split. Pause to preview the layout, then release to save or press Escape to cancel. Double-click the divider to restore equal widths. Hold Ctrl and use the wheel over a formula to zoom around that point. The [interaction guide](interaction-design.md) explains the selection rules.

**原文笔记** on the paper block and **贴卡片** in drawing mode keep a note with the passage. **关联备注** on either connected block opens the text field for the current implementation. For a block with several connections, use the line numbers and function or file names in that editor to switch targets before typing. Once you edit the text, the target stays fixed. Clicking away closes an unchanged editor and keeps a changed draft open on the same page. The current comparison also has **备注** at the top. Selecting a wire or a parameter number exposes **写备注** there.

Click existing text to edit. Enter inserts a line break. Ctrl+Enter (Cmd+Enter on macOS) saves and Escape cancels. The limits are 2,000 UTF-8 bytes per paper note and 4,096 per connection. Overlong text stays editable. Both kinds use available page whitespace and fall back to a short row below the paper. Connection notes show line numbers. The three-dot button opens the full card. A floating note scrolls independently. Choose **停靠在页边** to keep the actions in reach while reading. Narrow windows move the dock below the page.

Drag the note text with a mouse or use the six-dot grip on a touchscreen. The preview shows the nearest clear spot on that page. Release to keep the position or press Escape to leave it where it was. With focus on the grip, use arrows for 8px steps, Shift with an arrow for 24px and Home to return to automatic placement. The local layout belongs to this project and document. Moving a note leaves the paper, source and annotation text untouched.

By default, reopening a project restores the PDF offset and code selection, including which implementation was active for that paper block. The last choice is local to this project and separate from a research pin. **继续研究** returns to a deliberate checkpoint. Use **研究 → 重新打开项目时** to choose only the last view or a direct return to the pin.

### Find a source location

Use **Ctrl+Shift+F** (Cmd+Shift+F on macOS) from the paper or the code editor. The reading surface also accepts **Ctrl+K**. The editor keeps its own Ctrl+K chords. Type a function name or a fragment such as `i_0 = tf.constant`. Select a row with Up or Down and open it with Enter. Escape returns to the previous selection. A delayed result never replaces an explicitly chosen row.

If no source is open, the right pane offers existing files and folders. When the chosen code root is empty, **其他目录中的源码** lists other available project files. Selecting one opens it in place and leaves the project manifest alone. **全部文件** remains available for other paths.

## From a paper to a working file

In the project workspace, select a PDF block or an existing quotation contained in one page. Click **细分** to magnify the original. A quotation needs to be fully in view. Opening the magnifier uses its measured bounds for this view. Saving a child preserves the parent's text anchor. The [canvas crop](https://developer.mozilla.org/en-US/docs/Web/API/CanvasRenderingContext2D/drawImage) appears immediately and is replaced by a PDF.js render of the selected rectangle at up to 1728 × 900 pixels. Click a glyph or drag over an expression. Arrow keys move through PDF text order. Shift extends the selection. Turn off snapping to mark geometry directly. The [pointer remains captured during the drag](https://developer.mozilla.org/en-US/docs/Web/API/Element/setPointerCapture). A scan or over 1200 glyphs in the selected block uses manual drawing. Check the displayed formula against the paper before naming a block. Mixed columns can cause a visual rectangle to have no safe contiguous quotation.

To pair a parameter immediately, choose **绑定参数** in the block toolbar. Click the symbol in the magnifier and choose **下一步，点选代码变量**. Click the variable or drag over one expression in the editor. The selected symbol remains outlined on the page during this step. Escape discards the pending selection. One undo removes both the new detail and its association. A tiny existing symbol goes straight to the code step.

The numbers lift once when the two ends are paired. Pause the pointer on a number or a small occurrence to highlight the other end. Clicking a number also reveals a missing partner. The highlight stays static with keyboard activation or the system's reduced motion preference.

**添加子块** saves a separate endpoint under the smallest unambiguous child of this block. Use **上一级** or an existing child label, then **选中此块**, to move between nested rectangles. Choose **配对变量** and click the exact code variable, or drag across a single-line expression. The two matching numbers and underlines identify the pair without adding a curve. Select either number to bring an offscreen partner back into view without moving the side you are reading. Press Enter on a focused number for the same action. Use **解除配对** to remove only the match. Alt-selecting a variable first also works. Parent links keep their endpoints. `The Windows test`（`../tests/e2e/block-detail.mjs`） checks that the subscript in Algorithm 2 of DDPM links to the selected variable at line 194 without changing any source bytes.

- The library starts in reading mode. Select text for a quote or press **框选** in the page footer and drag over a figure, equation or scanned image. Drag inside an existing rectangle to add a child. Select the smallest enclosing block by clicking it. Drag a corner of the selected block to resize. Ctrl+Z and Ctrl+Shift+Z undo and redo the most recent drawing operations for this paper. Escape first cancels an unfinished drag, then returns to reading. A separate card edit resets that drawing history.
- **创建项目** defaults to **开始复现**. The first-card preference offers a project chooser after the first card is saved. The automatic option applies only to an unopened new paper with no active project. It creates a project under the profile's `paper-projects` directory and attaches a copy of the original. It neither executes nor downloads code. The local preference never converts a previously opened paper on reimport.
- Select the cards to bring across. When both parent and child are selected, their identifiers, nesting, page coordinates and colors travel with them. A child imported by itself becomes a top-level block unless its parent already belongs to this project document. The actual diagram is stored in the project's `theory/links.yaml`.
- With no file open, use the right pane to browse the project, inspect the current paper's repository links, import a local source copy or start a file. **全部文件 → ＋** opens the same creation dialog. Choose an existing folder and enter one supported filename. A create-only write preserves existing files, including ones added since the tree was read. Only the tree needs refreshing. Existing PDF pages stay mounted.
- Reproduce these paths using `the library drawing test`（`../tests/e2e/library-blocks.mjs`） and `the project handoff test`（`../tests/e2e/library-projects.mjs`）. Both operate on isolated copies and compare the original PDF bytes.

## Data ownership and recovery

- **论文库 → 笔记** is a local notebook per PDF digest. It stores Markdown, terms, dimensions, scopes and optional quote anchors. Export an open-format copy before moving profiles. The separate notebook checkbox defaults to off. Review its contents before enabling it. The transfer creates a version-specific Markdown file under `theory/` and adds new definitions to the local project dictionary without confirming any usage. Updating an already edited copy requires explicit review. Identical bytes are safe to retry. Use **Agent 审阅 → 补充本机资料** to add library card titles and summaries to a task. Search, selection and preview stay local. The final confirmation includes only the displayed fields and clears after one copy or dispatch.
- **导入现有文件夹** confirms the original destination and Git state before opening it. **从 Git 提交开始** offers recent commits or a full SHA. Choose an unused name and a parent outside the original repository. Check the complete branch and destination in the native prompt. This adds a local branch and a linked worktree, leaves uncommitted files in place, and opens the new project. Attach a paper with **从论文库添加**.
- **全部文件 → 引用外部目录** lets a project use read-only source from a second local tree without copying it. Verify both directories in the native prompt. Each project can reference 16 roots. Browse 16 levels and up to 2,048 entries per directory. Files must be supported UTF-8 source or Markdown and fit within 2 MiB. Dot-prefixed names, redirected paths, hidden entries, build directories and multiply linked files cannot be read. The original folder stays outside the project and application data.
- **外部 · 只读** checks the visible tab on focus and every five seconds. **查看更新** compares the changed span using up to 4,000 characters per side. Close it to keep the current view or **读取最新文件** to open the current disk version. A reload leaves the previous excerpts and links for review. Comparing external implementations is local. Their call analysis stays in the selected file.
- **移除引用** closes the related tabs in this window. The original source remains in place. Selected excerpts and a relative reference key remain in `theory/links.yaml`. Project copies, snapshots and the MCP server do not receive the directory grant. Re-selecting the same directory in the same project can revive an existing link. A replaced directory must be checked and linked again.
- **研究记录 → 项目副本与多份源码** can duplicate the saved tree, restore one history version inside a new copy, or attach local source under a new `code/` subdirectory. **论文库 → 开始复现** can copy a source directory before importing it. Directories have to be selected through native dialogs. These working copies exclude Git metadata, dot-prefixed names, runtime and common build directories. They omit unsaved buffers and profile-only records. Each file is limited to 64 MiB, each tree to 256 MiB, 10,000 entries and 40 levels. See [Project](subsystems/project.md).
- **论文库 → 知识库位置** previews the current library, creates a new private directory or opens an existing one. To start from scratch uncheck **复制当前库，保留原库**. Each stored PDF is checked, existing original references are re-read, and the source catalog must still match the preview before publishing the new catalog. A failed copy can leave content-addressed files in the new directory. The source stays available. **回到默认本机库** also works if a selected index is damaged.
- Copies retain notebooks, card history and private cards. Explicit project lists become private in the new copy. Select the intended project again from **编辑与共享范围**. Automatic following, prior comparison baselines and MCP permissions stay separate. A directory may contain private text, project paths and unpublished research. Use a trusted local folder outside the current project.
- **引用原 PDF** stores a local reference to an individually selected PDF. If it moves, **原路径 · 重新定位** accepts only the same SHA-256. Import a different edition as a separate paper. A different machine needs its own file selection. Attaching a referenced paper to a project still creates a verified independent copy.
- The default WebView profile owns the IndexedDB database `heron.research` version 1. Blank profiles create five stores. The `library` and `pdf` stores use full SHA-256 keys. Imports add metadata and original bytes in one transaction. Reimport reuses the previous record. Use **信息 → 导出原始 PDF** to retrieve the source. Losing the WebView profile also loses annotations kept only in the default library and local history. Save important work to a project and export before moving machines.
- An attachment copies verified bytes to `papers/paper-<first 16 digest characters>.pdf`. The store checks the complete hash on reuse. A different file or linked folder blocks attachment. An interrupted second step may leave a valid PDF without its selected cards. Retry with the same original. Existing conflicting cards are never overwritten. Selection is explicit. Restricting future copies does not recall earlier ones.
- `study` holds per-root goals, revision pointers, staged pairs, definitions, review drafts and baseline choices. `history` uses [project root, relative file, revision ID]. The root is part of the identity. Moving a project does not automatically transfer profile data. The editor caches unsaved drafts separately. Unavailable storage blocks a write that requires a preimage. A pending entry means the final write status is unknown. Check disk before acting. A failed write is excluded from the baseline.
- **创建研究快照** stores a project snapshot by default. Turn off **保存整个项目** for a single saved file and its research record. Both modes preserve the registry, selection, reason, conclusion and next step. **继续研究** restores the chosen source alongside the paper. Unique movement follows the source. Multiple matches require a choice. Changed ranges open a local comparison. Inspection never writes code. **回退当前文件** keeps notes and uses the guarded writer. **另存源码副本** requires a new path under an existing project directory.
- **核对项目变化** inventories the project without adding a snapshot. Only changed, existing source files in configured code roots can be restored in place. Review the list and the two-sided preview before confirming. Current notes, registry, added files and missing files are untouched. A draft or unexpected disk change stops the group. Reverting an interrupted group is best effort, with the same preimage checks on every file. Consult the pending history if recovery is incomplete.
- **从快照另建项目** restores the saved file tree to a new directory. Choose a folder or the profile’s local copies folder. The optional context transfer includes the selected record or goal, with independent history and no Agent permissions. A fresh project snapshot is required for full-tree restore in the new root. See [storage](subsystems/storage.md) for limits and backups.
- `writing` caches the current local draft for a project. On save, an immutable `.refs.json` file in the same directory records block IDs, sources and policies. The Markdown header records the full metadata digest. To recover a moved document keep both files together. A stale Markdown write cannot replace existing references. It can leave an unreferenced sidecar. Missing or corrupt metadata blocks linked editing. Open plain Markdown in the source editor or use the clean export. The research JSON export includes the currently referenced files and potentially sensitive project history. Inspect it before sharing.
- **论文库 → 添加到当前项目 → 已有卡片** compares card text against the last accepted copy. Sharing policies restrict new transfers. When either location has changed, inspect the two texts and choose the direction. This only updates the title and summary. Anchor mismatches block updates. The study store keeps both previous texts. A previously copied card remains a project file even after permission changes.
- [Network access](subsystems/network.md) is opt-in at lookup. The app does not run imported code. [MCP](mcp.md) exposes one saved project by default. Extra material requires a separate local approval.

**论文库 → 添加到当前项目 → 复现清单** lets you search GitHub, inspect public repositories, select recent commits, tags or branches or paste a full commit. Record as many baseline and reference versions as needed. Download only the selected rows. Each success goes to a new directory under `code/`; failed rows remain checked. The project-local profile remembers paths, file counts and provenance. Re-previewing the repository compares the current default branch head with the saved list. This is a difference hint, not evidence of ancestry or paper compatibility.

**研究 → Agent 审阅 → 查找实现** scopes candidate review by role. Original project sources count as the current implementation. Adjust local and public copy roles for this project here. Source filters are voluntary for external tools. **研究 → 研究记录** offers three startup behaviors per project. Direct resume starts with the most recently pinned paper still in the project. If the card has disappeared, restore the saved view. The pin and snapshot pointer share a strict IndexedDB transaction. Startup and change settings are local to the project. If an older browser profile retained only a matching saved snapshot, offer one click to resume. Do not infer a preference for automatic navigation. Snapshot selection prefers the one matching source range under the cursor. Nested candidates require an explicit choice or keep the cursor only. If an edit changed the snippet, the exact saved after-image and matching pre-edit anchor must agree before reusing its shifted line range. Automatic recommendations are stored per paper and never promote a new manual pin. Re-pinning from the index clears the old snapshot pointer. In **目标与复核 → 任务、修改与研究断点**, inspect a goal's recent saves and checkpoints or start a task already associated with that goal. **从此断点继续** uses an explicit history pointer without changing the default pin. A later task reassignment does not rewrite the original checkpoint's goal, question, step count or next step.

Lock scroll following from the paper menu to preserve independent reading while retaining a preferred follow mode.

**论文库 → 信息** can look up matching personal Zotero items locally on demand. Preview a single citation before saving its fields in Heron. JSON import remains available when the API is disabled.

**论文库 → Zotero** connects to a selected personal or numeric group library. Search by title, author or pasted Zotero item link. A stored reference opens an existing paper, or you can choose the offered PDF in the native picker. The Zotero item URL is saved with the paper. The reference token, database identity, consent settings and last compared digests remain local. Permissions are scoped to a Heron library, Zotero database and personal or group library.

Read-only, individual confirmation and two-way review by field are available. Each comparison starts on demand. Inbound edits can append to or explicitly replace a notebook or a selected card. A quotation from the linked attachment can also be previewed as a new private card when it occurs exactly once after folding spaces. Outbound changes require a field preview and native confirmation. Existing rich text stays import-only. A missing object never deletes local content. Zotero may upload ordinary edits under the user's own sync settings. See the [official local API](https://www.zotero.org/support/dev/web_api/v3/local_api).

The Windows scenario `tests/e2e/zotero-library.mjs` uses a simulated local API and a real native file picker with a test PDF. The Go fixtures verify the HTTP boundary separately. They do not exercise a personal Zotero account.

## Model processing and manual review

**研究 → AI 能力** stores controls per project for lookup, semantic ranking, paper comprehension, formula text, code analysis, card drafting and document editing. Each has a switch and a list of applicable providers. A disabled helper leaves ordinary navigation, linking, text editing and keyword lookup available. The generic helpers default to preparing a task for review. Formula text requires a readable selection or a pasted expression. The helper cannot infer the contents of a scanned image from its empty text layer.

- Start with **检索** for a project-local jump. **Agent 审阅 → 补充本机资料** has a separate keyword and related-card picker. **语义检索** only processes confirmed cards explicitly shared with the current project. A manually shareable card is ineligible until the user sets that scope. A private card and a standalone notebook never enter the ranker.
- Select **检查本机 Ollama 模型**, choose a local model and preview the material. Embedding models rank by cosine similarity. A text model may instead judge small batches. Scores are model judgments. Keep checking the source. Continue reading during processing and reopen the panel to see the result. **停止后续处理** cancels subsequent batches and ignores the pending result. An in-flight provider call can still finish.
- External processing is off by default. **OpenAI 向量服务** requires an explicitly selected single-key file in a private local directory outside the repository. Initial file selection sends no request. Inspect the displayed rows, provider and query before allowing a batch. There may be a charge. A missing, replaced or disconnected key stops further submissions. The key stays out of the webview, library, project, command line, prompts and audit history.
- **允许按此目录自动处理** approves the displayed card content and later search terms for up to ten searches in 30 minutes for this project session. Content, model and directory changes require a new confirmation. Including the currently authorized MCP client requires an extra checkbox. Without it a paired client cannot invoke that automatic grant. A directory read grant and a processing grant can be revoked independently. Closing a project expires processing approvals.
- An optional private vector index stores normalized vectors and content digests under the WebView profile, scoped by project, library and model. The index does not store raw card text or queries. Treat the derived vectors as private data. Disable indexing to stop reading or writing stored vectors. Model-based text scoring skips this index.
- When working with text, insert the current card or its saved code excerpts, check the draft and review the selected delivery method. Copying a task makes no provider call. The configured project runtime can have its own network, file and tool permissions. Generated prose stays a draft. **预览追加到原文卡片** shows the combined text and checks the saved registry before writing. No code is modified by appending a note.

See [network boundaries](subsystems/network.md) and [desktop MCP approvals](mcp.md). Run `knowledge-agent` for a real stdio round trip. The `knowledge-model` scenario checks the settings, credential gate and reviewed card flow. With `HERON_TEST_LOCAL_RELEVANCE=1` it also exercises the first trusted local Ollama model with synthetic examples in an isolated profile. No external provider call is required.

## Decision coverage

IDs match the 48-question product interview. This ledger records legacy implementation and remaining acceptance, not GPUI completion. A working path does not imply all options are accepted.

| ID | Working path | Remaining acceptance |
| --- | --- | --- |
| 1 | Paper and source workspace, annotations and writing | Keep experiments out of the reading flow |
| 34 | A → B → C → D development order, DDPM cross-day legacy recovery and process restart | Independent acceptance of all options |
| 40 | Read, annotate, write standalone Markdown and keep terms before attaching a project | Early creation preferences and transfer of notebook metadata |
| 38 | Local and user-selected libraries, tags, favorites, batch import, arXiv, editions, linked PDFs with checked relocation and portable project copies | Original references require explicit re-selection on a new device |
| 39 | Personal and group lookup, native attachment selection, links, note and annotation exchanges, additive tags and per-type authorization | Real Zotero access is disabled on the test machine. Local write support needs Zotero 10 or newer |
| 37 | Original directories, source copies, linked Git worktrees, branch and path preview, read-only references with a change preview | Automatic reload is off. Open the same directory again to restore its grant. |
| 41 | Paper links, opt-in GitHub search, framework hints, paged references and multi-repository text downloads | Import omits binaries, Git history and oversized archives |
| 42 | Selected upstream comparisons, per-file baselines, dependencies, links, card and document fingerprints | Legacy imports lack initial fingerprints |
| 2 | Current card, saved cards and explicit full-paper task dispatch | Multi-page progress and live provider acceptance |
| 3 | Independently saved PDF rectangles and column-level code blocks, nested scopes and many-to-many pairing | Parsing a formula into a symbolic expression tree |
| 27 | Move, resize and reset a note, connect it back to its source, group nearby marks, dock at the margin or bottom | Tablet input validation |
| 28 | Dock at the margin in a wide reader, fall back to a bottom dock with resizable tabs on narrow windows and restore | Different physical monitor scale factors |
| 29 | Tinted nested regions, focused wire, line-gap routing for symbols, automatic density, full and hidden | Touchscreen acceptance |
| 30 | Independent, one-way and reciprocal modes, persistent lock and cross-file prompts | Full back/forward positions |
| 31 | Confirm a pair with its page crop and line numbers, drag a wire, click through, change one end, detach, pin, resize, make discontiguous selections and undo | Physical touchscreen and pen validation |
| 32 | Parent and child pairing matrix, hover definitions and manual MCP sharing by region | Automatic directory grants exclude definitions |
| 33 | Scoped reuse, reverse lookup of a selected variable and full-text navigation in both directions | Text coincidences including comments need review. Image-only pages require manual marking |
| 4 | Editable originals, source copies and two independently selectable implementations under one theory block | Unlinked files are outside this comparison |
| 5 | Pre-write baseline, selectable revisions, per-file and project snapshots of saved files | Hidden files, build output and history in Git are excluded |
| 6 | Guarded source-only rollback, independent copy of a single file or a complete research snapshot with optional local context | Other profile history stays in its original root |
| 10 | Migrated cards offer in-project prior implementations, an editable side-by-side draft, create-only file copy and explicit new link | Incomplete saved excerpts require manual review |
| 11 | Intent, completion, review, explicit conflict handling and draft preservation for links | Tested with separate database connections in one desktop profile |
| 12 | Syntax checks for Python and C-family functions, including uniquely resolved explicit local imports up to depth three | Dynamic dispatch and ambiguous imports require review |
| 17 | Per-save ledger, task collection, retrospective selection, proposed AI groups and human-reviewed document sources | Actual external provider responses require separate verification |
| 35 | Viewport or pin, unique edited-span recommendation, checked selection recovery | Overlapping links have a manual selector in the snapshot form |
| 36 | Unique shifts and path changes, direct-call checks, diff, notice and read-only snapshot | Bounded same-extension search, no automatic rebinding |
| 43 | Roles and search scope, grouped candidates, optional MCP exclusions, two-sided notes with exact line evidence | External tool adherence and real model explanations require separate checks |
| 44 | Select two implementations, align on theory, inspect line changes, helper sources, variables, dimensions, stability and possible changes | Static order and user notes do not establish runtime equivalence |
| 45 | Multiple goals, tasks, checkpoint navigation, sourced method candidates, splitting, reordering and coverage metrics | Headings are heuristic. Scanned papers require manual steps |
| 46 | Eight presets, personal templates, completion criteria and a user-selected evidence path | References stay local. Users judge the evidence |
| 47 | Version-specific results, change reasons, fixed and reopening modes, comparisons, independent forks and Markdown evolution report | Older records lack full project snapshots |
| 48 | Compact progress, inline sidebar, pinned list and project overview | Check large multi-goal projects |
| 7 | Share the library explanation across permitted project copies, with review or pin per card | Existing independent notes stay local |
| 8 | Follow on verified paper open, review or pin, explicit project-to-library updates, edition and translation references | Copy changes require opening the relevant document in the same local profile |
| 9 | Side-by-side originals, text and symbol changes, affected source ranges, shared or independent explanations and history | Meaning and non-text changes require human review |
| 22 | Local library, directory copy and switch, offline project snapshots and separately authorized MCP searches | Recheck grants when changing library |
| 18 | Versioned blocks, pin, manual and guarded sync, image and chart attachments, source jumps | Ambiguous source locations need review |
| 19 | Two-column writing with draggable sources and per-document reading positions | Full app restart across a change of display |
| 20 | Markdown, live math, slash menu, drag, keyboard reordering, folding, copy and editable charts. 129 equations, 128 code blocks and 128 tables tested | Block count and media limits still apply |
| 21 | Markdown, sidecars, clean export, portable project, archive verification and external edit detection | Imported records remain read-only |
| 13 | Manual review by default. Optional signed edit tasks bound to one project and selected or all confirmed code paths | Independent review of the authorization boundary |
| 14 | Once, session, timed and revocable grants, pause, scope and write history. A separate live desktop channel shows paired-client reads | Activity from outside the connection is unavailable |
| 15 | Guarded merge of unaffected lines with unique boundaries, strict reread option and conflict drafts | Insertions and movements require renewed review |
| 16 | Review, regroup, preflight, compensate partial writes, record review and undo full groups | Power-loss recovery across files and declared dependency graphs |
| 23 | Project isolation, manual approval, independently bound directory searches, keyword, related and semantic ranking | Only confirmed project-shared cards qualify for automatic lookup |
| 24 | Per-feature controls, local Ollama, optional private vector cache, explicit batch and directory processing scopes | External provider tests use a local fixture. No real credentials or paid calls |
| 25 | Explicit dispatch via configured project session, manual transfer and structured results | Isolated new session option and live provider validation |
| 26 | Batch review with explicit selection and local excerpt checks, passive reply notification | Context-aware preview and quiet mode settings |

## Reusing a card

A paper in the library has a content digest. A project copy is identified by the root, that digest and its card id. The application records the last accepted title and explanation separately from the project file. For a new reference the owner may choose **重开时跟随论文库**, **逐次核对** or **固定项目版本**. Earlier references without an explicit preference use review. Reopening a verified matching PDF can apply a one-sided library edit only when both copies are confirmed, the project text equals the common baseline, the anchor matches, and the library scope still permits the project. A concurrent registry change stops the write. The comparison shows both versions and the project directory before explicit replacement. Project changes never publish themselves to the library.

A research fork may inherit those reference records if both project roots are permitted. A fork from an older project snapshot also needs the full file digest and starts following cards in review mode. No Agent permissions, implementation notes, editing sessions or private histories pass through this mechanism. A restriction on future sharing does not recall earlier copies.

Use **版本对比 → 左右对照两版原文** to compare PDF versions, including translations. Each pane has its own page and zoom. Unique page prefixes help align inserted pages. The page selector remains editable. The difference view compares the extractable text of the current page pair. A page with no text, major changes or a large token budget needs direct visual inspection. An exact relocation checks the complete span between the old anchors and requires one occurrence in the new text. A selection or a freshly drawn rectangle can replace it. The user decides whether the meaning still matches. A missing location leaves the old card intact. Only confirmed, unmuted implementations belonging to the open project and permitted card appear in the impact list.

After confirmation, shared versions keep distinct anchors, colors, IDs and project links. Title and explanation edits are published to the connected library cards and their local change records together. Changing a location or permissions separates the affected connection before any text is propagated. A divergent copy or stale window stops the update. **停止共享解释** keeps both copies editable. The project registry does not participate in this library transaction.

To exercise this locally, run the isolated Windows scenarios `shared-cards`, `edition-review` and `edition-ddpm`. For the last scenario provide the original [v1 PDF](https://arxiv.org/pdf/2006.11239v1) as `HERON_E2E_DDPM_FIRST` and the [revised paper](https://arxiv.org/pdf/2006.11239v2) under the DDPM fixture. The test verifies both digests, the changes at equation 11 on page 4 and the one-page offset of figure 11. It preserves the original PDFs and the project registry.

## Checking a reproduction

From **论文库 → 开始复现**, add a repository version with its rationale. Use **更多提交**, **更多标签** and **更多分支** to browse long lists. Select versions before checking upstream. Results compare against the selected branch or the current default branch and never replace files.

**预览复现清单** reads an inventory of saved project files without creating a recovery snapshot. The export button writes the displayed inventory as `heron.reproduction.v2`. Recheck after editing. It includes repository selection reasons, project-relative paths, dependency and lockfile hashes, current and original copy fingerprints, matching cards and links, notebook versions, Markdown and citation file fingerprints. Check names, paths and rationale before sharing. A copy without verified initial bytes reports an unknown change count.

## Returning and adapting an implementation

When a saved excerpt still matches the disk exactly but its original wire needs review, a temporary dashed outline connects the checkpoint to the excerpt. It disappears when the checkpoint closes, the target changes or the user starts editing.

A manual pin has priority. The automatic shortcut targets a saved change only if the affected span and cursor fit a single confirmed implementation. A suggestion never replaces a pin. Saved columns are reused only if the text still matches. Missing paths trigger a search of the project's same-extension code files, bounded to 80 reads, 12 MiB and 20 matches. Only a complete scan with one exact file match jumps automatically. A match inside another file needs a choice. Opening the result leaves the stored link untouched.

**研究记录 → 整理研究记录** lets a reader choose saves retrospectively or turn on one active task per project. Later manual saves go into its inbox. Selecting and confirming those operations updates the record available to **写作 → 记录**. Task edits use the local project's optimistic concurrency check. Optional grouping requests show the selected file paths, operation IDs and bounded change excerpts before copying or sending. The reply must reference only checked saves and may propose a title and summary. A generated draft never supplies a conclusion. A configured Agent may use its own tools and credentials.

A card migrated to a new PDF can show a prior implementation already linked in this project. Both library cards must allow access here. The prior file stays read-only in this comparison. The user may prepare and store a local draft, then create a separate file in the same directory by replacing the exact old range. A new wire needs a separate action and fresh source and registry checks. If that fails, the copy remains available for manual linking. Context lines are shown only when the current code matches the complete stored excerpt.

## Comparing implementations and goals

**关联与符号 → 查找全文与源码** searches the open document text layer and saved source files under the project's code roots. A result can be opened without a pre-existing box. Clicking a match checks the document version and surrounding text or the source file hash. The operation does not change a definition or create a link. The list flags skipped drafts, files over 1 MiB, unreadable sources, truncated trees and the limit of 5,000 matches on either side. A match in a comment is a textual clue. A usage of the same name in another scope needs confirmation. Select a variable in the editor to reverse the lookup.

**实现状态** checks named helpers in the current file and unambiguous local imports. The scan follows up to 16 files, 64 probes and 8 MiB per inspection. It skips unsupported or ambiguous patterns and stores hashes and ranges in review records. A conflicting update from a second connection leaves both texts available. Adopt the saved state or append the local explanation, then check and save again.

**对照实现 → 实现细节** records an explanation beside a pair of exact source lines. Choose the aspect and both rows. A manual or model suggestion must cite two in-range rows, and Heron obtains the quoted lines from the files. Review before saving. If the files change, the dialog retains your words and asks for fresh row selections. A statement about actual execution needs separate evidence.

Run `block-occurrences`, `knowledge-symbols`, `block-review-conflict`, `research-imports` and `research-evidence` from `tests/e2e` with the isolated DDPM fixture to verify these paths.

Choose **对照实现** while a block has multiple implementations. Find any two of them in the selectors. The views compare the linked snippets, exact line differences or their unique same-file calls. A jump refers to the displayed source version. Re-read changed files before following stale locations. A code comparison cannot demonstrate mathematical equivalence.

In **目标与复核**, choose a goal and review candidates extracted from headings, algorithm captions and local cards. Add only the ones in scope. Unmapped steps remain unlocated. Each step supports its own intent, completion, review depth and evidence reference. Direct calls use the same proof as link review. Deeper checks follow at most three levels. A failed analysis blocks confirmation. A change does not erase intent. Reconfirmation archives the old evidence and leaves the new result unverified.

Completion saves a versioned snapshot. Manual exceptions are listed in the milestone. Inspect any two saved versions, continue from a milestone as a draft or start a separate project. Inspect evidence paths before exporting or sharing a report.

## Writing and taking a project with you

In **研究 → 写作**, drag a card, a quote, code or a saved change from the reference pane into the document. **原文** opens the original PDF. In **源码 → 浏览源码**, select a range with the keyboard or mouse. Clicking a source label returns to the excerpt. A relocated excerpt must match uniquely. A changed PDF or an ambiguous result keeps the original citation available for review. The two panes retain separate positions. The reference pane is read-only. In this view Ctrl+S saves the document. Edit code in the main workspace.

**＋ 图片** accepts PNG, JPEG and WebP. **＋ 图表** draws a line or column chart and includes its data table in Markdown. Images are stored once under `theory/media/` by SHA-256. The sidecar keeps editable chart data. Editing the generated Markdown directly preserves the text, disabling the chart editor for that block. Each image must fit 20 MiB and 40 million decoded pixels. Use up to 120 distinct images and 48 MiB per document. Keep the Markdown, its sidecar and its media together when moving a draft.

The open writing pane rechecks the saved file and its reference index on focus and every five seconds while visible. Inspect external edits before reloading. If a draft is in progress, save it under another title first. A failed metadata check keeps the draft intact. Writes compare the original text again at publication.

- **导出纯文本 Markdown** omits Heron markers and embeds the writer's verified raster images as Markdown data references. Some readers block data URLs. Ordinary external links are left as authored.
- **导出研究包 → 预览完整项目** lists the actual files and a count of research records. Check for private files, old source text, notes and evidence paths. Choose a fresh folder or the local copy area. The directory opens as a project. It includes the working files and a separate `.heron-archive/records.json` with saved research history, tasks and goals. It excludes the personal library, grants, unsaved work, hidden files, runtime directories, Git history and local snapshot databases. It uses the same copy limits as a fork, plus 16 MiB for records. Historical snapshot identifiers alone cannot restore other machines' files.
- In the new project, use **校验随附记录** and **加入只读记录** to make past research available as read-only sources. File changes are reported. A damaged archive is rejected. Hashes check integrity only. Review the provenance of a received folder before trusting it. **仅导出关联材料** retains the smaller JSON exchange format.

The Windows scenarios `writing-source`, `writing-assets`, `writing-external`, `writing-long` and `writing-transfer` cover both document panes, external writes, pictures, a stale export plan and a reopened copy.

The Windows scenarios `knowledge-location` and `research-pickers` check directory copies, refusal of changed PDFs or catalogs, system file dialogs, evidence paths and complete export into a clean folder. The picker test selects fixtures only in its own development profile.

## Repeatable checks

Run `npm run typecheck --workspace frontend`, `npm test` and `npm test --prefix tools/heron-mcp`. Use the network package Go tests and `cargo test -p heron-store paper::` for limits and path validation. On Windows run the desktop scenarios in separate sessions, serially, with distinct free CDP ports. For the DDPM scenario set `HERON_DDPM_PROJECT` to a prepared copy of the paper with the six bound sample links and both TensorFlow implementations. Only the disposable test directory receives source edits.

```powershell
pwsh -NoProfile -File tests/e2e/run-desktop.ps1 -Scenario tests/e2e/research-resume.mjs -CdpPort 19814
pwsh -NoProfile -File tests/e2e/run-desktop.ps1 -Scenario tests/e2e/research-folders.mjs -CdpPort 20461
pwsh -NoProfile -File tests/e2e/run-desktop.ps1 -Scenario tests/e2e/block-guided.mjs -CdpPort 20463
```

Run `implementation-compare.mjs`, `project-snapshot.mjs`, `goal-review.mjs` and `goal-candidates.mjs` with the same fixture for implementation switches, guarded restores, historical evidence and original page citations.

Run `research-dispatch.mjs` for paired tasks. It checks the same-formula preview and Escape, a changed quote, a new reading position, a different formula, an edited file, quiet mode, cancellation, per-page reads and acceptance of just one group. The passive preview is an overlay with a dashed connector. Its source and quote must match the still-active document before display. **收到候选时** is stored per project. Batch review opens only by user action.

Run `research-dependencies.mjs` to simulate a pending journal, an external edit and a partial transaction on an isolated copy. The test also verifies that a separate change can be reviewed while two dependent files remain in the draft.

Run `research-groups.mjs` and `research-permissions.mjs` after installing the local MCP dependencies. The permission scenario pairs an ephemeral signer in an isolated desktop, rejects an altered response and an extra file, consumes a one-use grant and revokes it. The group scenario checks two TensorFlow source paths, a conflict, group review, exact undo, and a separate candidate link. Run `research-library.mjs` to exercise PDF deduplication, attachment, sharing and updates. Run `research-writing.mjs` for the sidebar, goals, terms, block edits and saved formulas.

Also run `reading-desk.mjs`, `research-navigation.mjs` and `region-frames.mjs` for geometry, keyboard navigation and frame interaction.
