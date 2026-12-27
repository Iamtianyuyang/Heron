# Windows verification checklist

> **Migration status:** this checklist currently covers the legacy Tauri 2 + Vue 3 baseline in its WebView2 window. A Rust + GPUI + SQLite target passes only through real GPUI-window and benchmark checks defined in [the migration gates](migration/rust-gpui-sqlite.md#acceptance-gates); WebView2 results are not GPUI evidence.

For current GPUI acceptance, box a paper passage and source lines, connect them, reopen the project and follow the saved link in both directions.

## Paired reading in GPUI

Use the [DDPM paper](https://arxiv.org/pdf/2006.11239v2) and a local checkout of [the authors' implementation](https://github.com/hojonathanho/diffusion/tree/1e0dceb3b3495bbe19116a5e1b3596cd0706c543). The fixture builder checks the two inputs and requires a fresh destination. Use an isolated data directory outside the checkout. The test copies the generated files into a temporary project.

```powershell
$work = Join-Path $env:TEMP ("heron-pair-" + [guid]::NewGuid())
$env:HERON_DATA_DIR = Join-Path $work 'data'
$env:HERON_CODE_MEMORY_CACHE_DIR = Join-Path $work 'cache'
$env:CBM_RUNTIME_DIR = $env:HERON_CODE_MEMORY_CACHE_DIR
$env:HERON_DDPM_SAMPLE = (Resolve-Path ./ddpm.pdf).Path
$env:HERON_DDPM_FOCUS = Join-Path $work 'DDPM'
python scripts/e2e/ddpm-focus.py $env:HERON_DDPM_SAMPLE ./diffusion $env:HERON_DDPM_FOCUS
cargo test --locked -p heron-gpui -- ddpm_numbered left_column_training_step --include-ignored
cargo test --locked -p heron-gpui -- flash_navigation_resolves
```

Open a fresh copy in the Windows application. Record the display resolution, scale, build hash and actual viewports.

- On page 2, follow equation (4) to `q_sample`. Check the three symbols in both directions.
- On page 3, inspect the two adjacent frames. The first two numbers must select distinct arguments on line 125. Check that the page 2 markers on lines 114 and 115 are absent.
- On page 4, inspect both algorithms at 960 × 640, 1440 × 900, 1920 × 1080 and 2560 × 1440. Each has four numbers and no child wires. Follow the third sampling number to `img_` on line 201 and return. Confirm that the other ③ stays still and that reflow leaves the words readable.
- In the FlashAttention example, check the two implementations of the nested checkpoint on page 5. Switch between `softmax.h` and `flash_attn_triton.py`. Confirm that the matching number follows the selected file while other outer frames retain their wires.

## Historical WebView2 checks

Every user-visible feature must be exercised in the real WebView2 window
before a release claims Windows support. The Linux side is covered by the
desktop checks in `tmp/dev/README.md` and the automated gates; this page lists
what a Windows machine must repeat, item by item, with pass criteria.

Run against the current `main` and record the commit and version (settings
dialog) in the result table at the end.

## 0. Environment and gates

- Windows 10/11 x64 with the WebView2 runtime; Rust MSVC toolchain; Node 24.15+ (25.x unsupported);
  Go on `PATH` (the Tauri build compiles the network sidecar).
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- `npm run typecheck`, `npm run test`, `npm run build`
- `npm run bench:align` (pair 1 must print 10/12; pairs 2-3 may skip)
- `npm run tauri dev` starts and the start screen renders.

## 1. Workspace shell

- [ ] Start screen 新建项目: enter a name, choose a parent folder, and confirm the
      new project opens with `project.yaml` and the five directories in `PROJECT_DIRS`. An
      empty name, an existing folder, or a name with path separators shows an
      error and creates nothing.
- [ ] Clicking 新建项目 without a folder picker selection (Cancel) returns to the
      form without an error.
- [ ] Start screen 导入文件夹: choose a plain repository folder with code and a
      PDF but no `project.yaml`; a `project.yaml` named after the folder appears
      in place, nothing is moved or created besides that file, and the project
      opens with its original layout. Cancelling the picker returns to the start
      screen without an error.
- [ ] The imported `project.yaml` lists `code_roots` for source folders outside
      `code/` (for example `src`), the 算法模块 tab indexes Python files there,
      and the alignment overview 代码 tab counts them. Adding another folder to
      `code_roots` by hand and reopening the project picks it up.

- [ ] Open a project with `code/`, `theory/`, `papers/`; theory left, code
      right; both panes scroll independently.
- [ ] `理论 / 代码` switch changes the ratio; each mode remembers its split
      after a restart (per project).
- [ ] Splitter: drag previews the split; release past 10%/90% collapses that
      pane; the 32px strip restores the previous width and focus returns to
      the divider; `←/→` nudge; `Home/End` collapse theory/code; `Enter`
      collapses theory, then restores from the strip; double-click resets.
      Double-click fallback: if `dblclick` is not synthesized under WebView2
      touchpads, note it; keyboard paths must still pass.
- [ ] Right-click a file, a folder, and the tree background in 项目资源: the file
      menu offers 打开 and 复制项目路径, the folder menu offers 展开/收起, 复制路径,
      and 刷新, and the background menu offers 刷新 (清除搜索 while a search is
      active, 重试 after a load failure). ArrowUp/Down move, Enter runs an item,
      Escape closes and returns focus to the tree; the menu stays inside the
      window near the edges and scrolls with the tree.

## 2. Theory reading (Markdown)

- [ ] KaTeX blocks render and scroll horizontally on overflow.
- [ ] Reopen the app on a project: the last theory document opens; a Markdown
      document restores its reading offset, while PDFs start at the top.
- [ ] Ctrl+F and 查找 open the find bar; all matches are tinted, the current
      one is selected and centered, counts cycle with Enter/Shift+Enter, and
      Escape closes and clears the tints. Inside the code editor Ctrl+F stays
      Monaco's find. A phrase broken across two
      PDF lines (the paper title) still matches, and searching a hyphenated
      word finds it when the line breaks after the hyphen.
- [ ] 目录 lists h2/h3, highlights the section at the reading position while
      scrolling, and jumps; per-document scroll restores on return.
- [ ] 区域 menu opens with click/Enter/Arrow, ArrowUp/Down wrap, Home/End,
      Esc returns focus to the trigger; selecting an entry marks the region.
- [ ] Select theory text and right-click inside the selection: the 选区操作 menu
      opens with 复制, 建区域, and 关联代码; Escape closes it, focus returns to
      the reader, and the selection is restored so 建区域 still pre-fills the
      quote.
- [ ] Select text → floating bar appears at the selection; 建区域 opens the
      inline card with the quote prefilled and the name focused; Esc closes.
- [ ] Region swatch opens the eight-color picker; picking a color updates the
      document tint and the Monaco line marks, and `theory/links.yaml` gains
      `color: N` (open the file in a text editor to confirm).
- [ ] The 区域 title counts bound and unbound regions; 下一个未绑定 selects the
      next unbound region and scrolls to its quote.
- [ ] 总览 opens a project-wide dialog with document, region, link, and
      evidence counts; a region row jumps to its document and quote, a document
      row switches documents, and Escape closes it. The 代码 tab lists code files
      with link/region counts and 未关联 for uncovered files; clicking a linked
      file opens it at the first linked line.
- [ ] When muted or region-less links exist, 复核 lists them with badges and
      opens the document on click; 恢复 unmutes a row and a two-step 删除 removes
      a region-less link.
- [ ] With code selected and no region selected, 关联代码 opens the region
      picker listing all documents; filtering and choosing a region writes a
      confirmed link and updates the chips; ArrowUp/ArrowDown plus Enter pick a
      row; Escape closes the picker.
- [ ] With a region selected and text selected inside it, 拆分 splits at the
      selection start: the original keeps its links and a `<name>（续）` region
      takes the right half; a boundary at the edge is refused.
- [ ] 编辑 offers 合并 with a two-step confirm; merging two regions moves their
      links/evidence, extends the target quote, removes the source, and reports
      the moved count.
- [ ] 编辑 shows 上级区域 without the region itself or its descendants; choosing a
      parent writes `parent_id` and indents the child under it in 区域; 无（顶层）
      clears it; deleting a parent is refused until children are removed.
- [ ] Select a region chip: 编辑 reopens the card with its stored kind, label,
      summary, and quote; saving updates the chip and `links.yaml`. 删除 asks
      for a second click, then removes the region and its links together.
- [ ] Old `links.yaml` without `color` keeps stable colors.

## 3. Paper PDFs

- [ ] `papers/*.pdf` appears in the theory tabs and opens from the tree and
      from global search (Ctrl/Cmd+K, 论文 label).
- [ ] Global search matches theory regions by label, summary, or quote; choosing
      a region opens its document, selects the region, and scrolls to it.
- [ ] Global search matches file contents case-insensitively and lists 内容
      rows with `path:line` and the matching line; choosing one opens the file
      with Monaco scrolled to and focused on that line.
- [ ] A 25-page two-column paper renders; scrolling lazily paints pages.
- [ ] PDF link annotations: citations jump within the paper to the reference
      line (not just the page top); external URLs open in the system browser;
      non-http schemes are refused; links still work after a zoom.
- [ ] PDF zoom: - / + step 5%, the percentage resets to 100%, Ctrl+wheel
      zooms, the reading page stays put, and region colors plus find still work
      after a zoom; switching to Markdown and back keeps the zoom.
- [ ] Put the cursor on a linked code line: the source header lists the
      covering regions with tone dots; clicking one selects and scrolls to that
      region in the theory pane.
- [ ] Open a PDF with embedded bookmarks (for example *Attention Is All You
      Need*). 目录 shows nested entries with page numbers (Training on 7); the
      header shows `1 / 15`, and page 1 has no highlighted section. Choosing
      Training puts page 7 at the top, shows `7 / 15`, and reopens with
      Training highlighted. Escape closes the list and returns focus. A PDF
      without bookmarks shows `1 / 24` and hides 目录; switching to Markdown
      removes the page counter and restores the heading list.
- [ ] Drag-select PDF text → floating bar → create a region; the region tints
      the PDF text; the region persists in `links.yaml` with the PDF path.
- [ ] An image-only PDF renders as pages and shows the no-text limitation; no
      selection is produced.
- [ ] Switching theory tabs between Markdown and PDF keeps each reader's
      scroll.

## 4. Links and AI drafts

- [ ] 关联代码 with a selected region and a code selection writes a link and
      shows both chips (footer + header count).
- [ ] 找实现 lists candidates with reasons; a row jump opens that code range;
      关联 writes one link.
- [ ] 全部找实现 on several unbound regions proposes one candidate per region
      (naming regions with none); 全部采纳 writes the usable links in one save
      and the footer chips show their code counts.
- [ ] Insert lines above a linked code range outside Heron, reopen the project,
      and click the association: the notice reports the old → new lines and the
      jump lands on the moved range with marks repainted.
- [ ] Configure a local agent (Codex CLI is what the development machine
      used): permission 只读; 问 AI returns draft rows with span, confidence,
      quote, and evidence; 采纳 writes `source: agent` with the evidence as
      the note; × dismisses.
- [ ] Select a passage and click 问原理 in the floating bar: the agent explains
      it in the right panel; with a linked region selected, the prompt lists its
      code ranges.
- [ ] Select at least 200 characters of a section, click AI 分区, and confirm
      the notice says 仅当前选段 and every draft quotes that section; without a
      selection the same action partitions the whole document.
- [ ] AI 分区 on a Markdown document returns draft regions in the footer;
      采纳 creates a colored `source: agent` region, 全部采纳 writes all
      locatable drafts in one save, and 忽略 drops one row.
      Repeat on a text PDF: drafts quote the text layer and adoption tints the
      PDF pages.
- [ ] With two identical chapters, select the second and run AI 分区; the
      adopted draft belongs to the second chapter, not the first identical
      passage. Edit or duplicate the selected text and confirm the draft asks
      for review instead of silently relocating.
- [ ] With no agent configured, 问 AI explains instead of running.
- [ ] Review drawer: stale or muted links listed; 重绑/忽略/删除 work; Esc
      closes and focus returns to 复核; switching documents closes it.
- [ ] With any links present, 复核 also lists 全部关联 with source and role
      selects; changing a role persists and the chip title shows the new role.
- [ ] A 备注 edited in 全部关联 persists to `theory/links.yaml` and appears in
      复制对齐摘要.
- [ ] 导出摘要 opens the native save dialog with `<doc>·对齐摘要.md` and a
      Markdown filter; saving writes the summary and reports the path, Escape
      reports 已取消导出.
- [ ] With a configured agent and unbound regions, AI 全部找实现 processes
      them one by one with progress; each result is a draft row that writes a
      confirmed link only after 采纳, and 停止 AI 批量 ends the queue.
- [ ] Change a link role, then Ctrl+Z with focus outside the note field and
      code editor: the previous role returns with 已撤销上一步改动; Ctrl+Y (and
      Ctrl+Shift+Z) re-applies it with 已重做上一步改动; a new edit hides 重做;
      inside the note field Ctrl+Z stays local; the 撤销 button restores it too.
- [ ] 加证据 on a link stores an `evidence` entry (schema upgrades to 2), shows
      a file chip, and the × removes it; 复制对齐摘要 lists the evidence path.
- [ ] Clicking a png/jpg/webp evidence chip opens the image preview; Escape or
      the backdrop closes it, and a non-image chip only shows its name.
- [ ] Clicking a png/jpg/webp evidence chip opens the image preview; Escape or
      the backdrop closes it, and a non-image chip only shows its name.
- [ ] 复制对齐摘要 in the review drawer puts a Markdown summary on the Windows
      clipboard (paste into an editor): regions with quotes, code links with
      role labels and notes, unbound regions marked, muted items omitted.

## 5. Following

- [ ] Code-primary: move the cursor into a linked range → the theory region
      is selected and scrolled into view; wheel scrolling alone does not
      retarget.
- [ ] Theory-primary: scroll an unlinked or muted-link region and a later linked
      region into the upper-middle band together. Monaco centers on the later
      region's linked code line and the reader retains focus. Plain prose leaves
      the code position unchanged. See the `Playwright scenario`（`../tests/e2e/README.md`）.
- [ ] Wheel or click the code pane → 已暂停 · 恢复跟随 chip appears; the chip
      resumes.

## 6. Agent panel and project session

- [ ] Agent transcript, permission cards, and read-only diff render.
- [ ] Kill the app while a project is open, restart, reopen the same project:
      the stale lock is taken over automatically (no manual `.heron.lock`
      deletion).
- [ ] Recent projects open; the project switcher lists them with paths.

## 7. Installer

- [ ] `npm run tauri build` produces an installer; installing and launching
      keeps the plugin/sidecar paths working; uninstalling leaves project
      folders untouched.

## Result

| Section | Pass | Fail | Notes (commit, version, WebView2 build) |
| --- | --- | --- | --- |
| 0 Environment | | | |
| 1 Shell | | | |
| 2 Theory | | | |
| 3 PDF | | | |
| 4 Links/AI | | | |
| 5 Following | | | |
| 6 Session | | | |
| 7 Installer | | | |
