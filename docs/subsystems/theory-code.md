# Theory and code binding

> 注：本文中部分路径指向 2026-12-25 已删除的 legacy 目录（frontend/、src-tauri/、tests/、tmp/），仅作历史记录，已改为路径文本。

The reading desk keeps a per-project follow mode and persistent lock. Locking pauses automatic scrolling in both directions while explicit navigation remains available. Opening a project can restore the last viewport, offer the pinned passage in addition, or try to return directly to the pinned passage on the current document. The project setting is under research history. Automatic return waits for the reader's anchors and uses the same saved-version checks as the explicit action.

The [research desk](../research-desk.md) supports registry schemas 3 and 4, the guarded registry save channel and undo history for attachment, many-to-many pairing and explicit note appends. A library import waits for a matching ready panel only before the first dispatch is claimed. A rejected write is never retried automatically. Revision snapshots, goals, reading preferences, definitions and document metadata have separate owners.

> Status: schema, project storage, quote resolution, manual region/link creation,
> region strip, code-chip navigation, manual review of stale associations,
> whole-formula highlighting, text-PDF reading with selection anchors, the
> split layout with theory-to-code connector lines, and grouped bidirectional
> selection menus with AI intent and partition-scope submenus are implemented
> (2026-12-10). Code symbol resolution is still planned.

## Responsibilities

Connect arbitrary regions of a theory document with arbitrary regions of project
code so the user can read theory and code together. Each association is explicit,
project-owned, and bidirectional: opening a theory selection locates its code,
and opening a code range locates the theory that explains it.

The same page owns semantic regions: nested, human-editable partitions of a theory
document that group the prose, formulas, assumptions, derivations, and algorithms
for reading and coverage. AI may draft regions and code candidates; only the user
confirms them.

## Boundaries

- Theory anchors are **rendered-text quotes**, not Markdown source offsets. A
  selection is stored as its text plus prefix, suffix, ordinal, and hash. A
  formula or table selection snaps to the whole block because rendered math cannot
  be mapped back to individual source characters. PDF selections use the same
  anchor shape over the rendered PDF text layer; the anchor is document-wide, not
  page-scoped, so resolution scans the page text in reading order.
- A resolved region that intersects a rendered KaTeX formula highlights the whole
  formula at its existing `.katex` root instead of wrapping text nodes inside
  `.katex-html`. The root carries `.theory-region-mark.theory-formula-mark` and
  may represent several regions that share the formula. `data-region-ids` is a
  JSON array of every owner id sorted ascending, `data-region-tones` maps each
  owner id to its numeric tone, and `data-region-id` is the visible owner. The
  visible owner is the selected owner when the selected id is an owner,
  otherwise the lexicographically smallest owner id. Exactly one `tone-N` class
  follows that visible owner, and `is-selected` is present only when the selected
  id is in the owner set. Selection wins; region-array, YAML, and input order
  cannot change the unselected appearance. `markFormula` merges owners rather
  than keeping only the first, reconciliation drops owners that were removed or
  whose quote signature changed, and a container with no recorded signature is
  re-resolved from its quotes instead of trusting an existing decoration.
  It rewrites the surviving owners and visible
  owner, and removes the decoration only when no owners remain. A formula root
  is never unwrapped, and `clearRegionMarks` removes all owner datasets. Inline,
  display, and multiline formulas use the same root decoration. Display and
  multiline quote navigation uses the enclosing `.math-block` as its scroll
  target. Plain prose still uses text-node `.theory-region-mark` spans.
- Consumers treat the formula owner set as real identities. Connector geometry
  anchors the same formula rect for every owner id from `formulaOwnerIds`;
  theory-follow considers the visible owner first, then the remaining owners in
  sorted order, and follows the first owner with a non-muted link; hover may
  activate every real code line linked to the shared formula. Hover, follow,
  connectors, and the marker mutation observer watch `data-region-id`,
  `data-region-ids`, and `data-region-tones`. No consumer derives a secondary
  owner from the visible id or invents a link.
- Scanned PDFs render as images without a text layer. They can be viewed but not
  selected or linked until OCR exists; Heron shows the pages and creates no
  anchors.
- Code anchors prefer a project symbol, then a bounded snippet, then a line range.
  Line numbers are display locations, not identity. Registry loads and navigation
  are scoped to the project that started them; a late response cannot overwrite,
  jump, or export on behalf of a newly opened project. Registry saves compare the
  public display root with the backend's canonical session root.
- Region boundaries are quote anchors too. Regions may nest through `parent_id`,
  but rendered quote overlap is not validated yet.
- A region may store a palette tone (`color: 0..7`, the same eight identity
colors the reader paints on both sides). New regions take the first unused
tone; the user can change it from the swatch under the document; files without
the field fall back to a stable hash of the region id, so old
`theory/links.yaml` files keep their colors. Invalid tones (> 7) fail
validation instead of being repaired.
- `theory/links.yaml` limits a region label to 200 UTF-8 bytes (about 66 Chinese
  characters), a summary to 2000 bytes, and a note to 4096 bytes. Loading is
  tolerant: an invalid region, link, or evidence record is skipped with a
  Chinese warning that names the file and field, and the remaining readable
  records still load. Regions in a parent cycle and descendants of invalid,
  missing, or cyclic parents are skipped along with dependent links and evidence.
  Parent-chain validation memoizes resolved chains, so a long region hierarchy
  stays linear. Unparseable YAML, a YAML anchor or alias, or an unsupported
  schema can still fail the whole load.
  The reader reports retained and skipped record counts and opens diagnostics on
  demand. A failed reread shows only the read error and `重新读取`, not the prior
  summary or warning list as current state; a successful reread restores them.
  A failed write keeps its message in the one-line status and details
  after the list closes; rereading a repaired file clears it and restores write
  readiness. Saving checks for an external change first and rejects writes to a
  partially readable registry until it is repaired and reloaded. Saving refuses
  before writing when the serialized registry exceeds 1 MiB, and loading reads at
  most 1 MiB + 1 byte from a regular file.

`linked`, `stale`, and `missing` are computed on open, not stored. The file stores
  user intent (`draft`/`confirmed`, `muted`) and anchors. Heron never silently
  rewrites an anchor.
- AI output is a draft. AI never writes `theory/links.yaml` directly, never
  confirms its own suggestions, and is invoked only by an explicit user action.
- The association is a user assertion, not a proof. Heron does not claim that the
  theory is correct or that the code implements it faithfully.
- Schema 1 covers theory and code only. Paper regions, experiment links, and
  embedded annotations are later schema additions.
- Links are project data: Heron writes `theory/links.yaml` under the project lock
  with an atomic write. A read-only project allows viewing associations but
  disables creating or editing them.

## Source of truth

- Registry schema, validation, canonical YAML: [`links.rs`](../../crates/heron-domain/src/links.rs).
- Project file load, atomic save, conflict detection: the Rust links service in `crates/heron-app`; the Tauri `links.rs` was removed.
- Commands and registration: the GPUI shell and `heron-app`; the Tauri command registry was removed.
- Theory document lists and loading: `useWorkspace.ts`（`../../frontend/src/composables/useWorkspace.ts`） (`theory/*.md`, `theory/*.pdf`, `papers/*.pdf`). Theory and experiment reads track their latest requests independently. Content, errors, and loading completion require the same project root and selected path. Switching roots or closing the project clears both channels and discards their pending responses.
- Markdown link rendering and routing: `markdown.ts`（`../../frontend/src/lib/markdown.ts`）, `DocReader.vue`（`../../frontend/src/components/DocReader.vue`）, and `TheoryPanel.vue`（`../../frontend/src/panels/TheoryPanel.vue`）. The reader forwards external clicks to the theory panel, which opens them through the same `open_external_url` desktop command used for PDF links.
- PDF reader: the removed Vue `PdfReader.vue`, binary project file read in the Rust project service (`read_project_binary_file`: PDFs up to 64 MiB and png/jpg/webp images up to 20 MiB, base64 over IPC).
- Region marking shared by both readers: `theoryMarks.ts`（`../../frontend/src/lib/theoryMarks.ts`） (resolves quote anchors; wraps `.theory-region-mark` spans for prose and decorates the existing `.katex` root with `.theory-formula-mark` plus the multi-owner `data-region-ids`/`data-region-tones`/visible `data-region-id` contract for formulas; tone comes from `regionTone` in `regionColors.ts`（`../../frontend/src/lib/regionColors.ts`）).
- Split layout, toolbar, first-use hint, and connector overlay: `UnifiedWorkspace.vue`（`../../frontend/src/components/UnifiedWorkspace.vue`）; pure anchor and curve planning in `connectorGeometry.ts`（`../../frontend/src/lib/connectorGeometry.ts`）.
- Code line geometry for connectors: `getLineAnchor` in `SourceEditor.vue`（`../../frontend/src/components/SourceEditor.vue`）, forwarded by `SourcePanel.vue`（`../../frontend/src/panels/SourcePanel.vue`）.
- Regression tests: `connectorGeometry.spec.ts`（`../../frontend/src/lib/__tests__/connectorGeometry.spec.ts`）, `UnifiedWorkspace.connectors.spec.ts`（`../../frontend/src/components/__tests__/UnifiedWorkspace.connectors.spec.ts`）, and the real-window `issue4-connectors.mjs`（`../../tests/e2e/issue4-connectors.mjs`）.

## Links contract example

Follow an existing association through `TheoryPanel.vue`（`../../frontend/src/panels/TheoryPanel.vue`）. The `定位关联代码` action calls `openRegistryLink`. It resolves a moved snippet against the current source, refuses a stale target and discards a read that finishes after a project switch. Reuse this action for another way of navigating to the same link. Navigation does not write the registry.

For an edit, trace `linkCandidate` or `adoptProposal` to `persistFile`. The user confirms the candidate. The panel passes the captured project root and the hash of the base view, using `null` for an absent file. A partial read blocks saving. `tauriBridge.ts`（`../../frontend/src/lib/tauriBridge.ts`） converts the view to the wire format, including `startColumn` → `start_column`. `save_links` verifies the displayed root against the open project and writes with the backend's canonical root. The file adapter checks the hash and existing records, validates the new file and atomically replaces it. Only a current successful response updates the view and undo history. On conflict, reload before reapplying the change.

The shared JSON example that used to live in the removed frontend covers an empty registry, a confirmed region with a column range and linked evidence, and a stale write. `theoryLinks.contract.spec.ts`（`../../frontend/src/lib/__tests__/theoryLinks.contract.spec.ts`） executes the generated calls with only the window transport replaced. `theory_links_wire_contract` in the Rust application layer reads and writes a temporary project. `import-links.mjs`（`../../tests/e2e/import-links.mjs`） checks the registered commands in a real desktop instance. `TheoryPanel.races.spec.ts`（`../../frontend/src/panels/__tests__/TheoryPanel.races.spec.ts`） covers late responses and project switches.

## Baselines

Three hand-annotated pairs measure how far local retrieval goes against real
papers; class-level matching counts a method of the expected class as a hit.

| Pair | Paper / repo | Passages | recall@1 | recall@3 |
| --- | --- | --- | --- | --- |
| 1 | DDPM · ddpm-2d example | 12 | 10 | 10 |
| 2 | Attention Is All You Need · annotated-transformer | 9 | 8 | 8 |
| 3 | GPT-2 · nanoGPT | 8 | 2 | 6 |

Reproduce with `npm run bench:align` (`scripts/bench-align.mjs`): it replays
the annotation files in `scripts/align-baselines.json`, prints each passage's
top-3, and exits non-zero when a present pair falls below its recorded
baseline. The pair-2 and pair-3 fixtures are local clones under `tmp/`, so the
script reports those pairs as skipped when the clones are absent.

Pair 3 exposes the boundary: its model section names no class directly
("Transformer based architecture", "vocabulary expanded to 50,257"), while the
code is organized around generic names (GPT, Block, GPTConfig).

On five passages that local retrieval missed (one formula paragraph in pair 1,
the positional-encoding paragraph in pair 2, three generic passages in pair 3),
live Codex drafts returned the expected class or function as their first
suggestion in all five, with line-verified spans and concrete evidence. The
intended division of labor therefore holds on this sample: lexical retrieval
for passages that name their concept, agent drafts for the rest.

## Searching regions

The global search (Ctrl/Cmd+K) also indexes non-muted regions from
`theory/links.yaml`, ranked by label, then summary, then quote match. Choosing a
region dispatches `heron-focus-region` with its document path and id; the theory
panel switches documents when needed, waits for the document and registry, then
selects the region and scrolls to its quote. Region rows show the label, the
document path, and a 区域 tag.

## Native association search

In the GPUI document workspace, open project search with Ctrl/Cmd+Shift+F
and press Tab once, or choose 关联 in the same palette. Shift+Tab cycles
backwards. An empty query lists all unmuted project links with a live,
unmuted region on the same paper. The pair inspector keeps its local
paper and source filter. Independent sticky notes have their own editor
and storage and stay outside this search.

[The session index](../../crates/heron-app/src/session/associations.rs)
loads a registry projection on a worker and reuses it across queries for
the open mode, project generation and registry revision. Each whitespace
term must match the same association, ignoring case. Fields include the
region label, summary and saved quotes, both relative paths, the saved
code symbol (snippet fallback), the displayed role and the link note.
Opening the palette also captures the current PDF's cached text layers.
The worker can match the first 512 characters in a frame when its paper
path and digest agree. It performs no additional PDF reads. Both slash
styles work. A decimal term also matches any one-based line in the source
range. Use `L13` for a line-only match. A research copy can verify a
checkpoint at different lines in the current clean editor. In that case
the search filter, result, sidebar, inspector and pair header all use
those lines. A location change invalidates an in-flight query. The shared
index, saved anchors and user notes remain unchanged. Queries over 200 Unicode
characters report an error. Preview clipping leaves the search text intact.

[The navigator](../../crates/heron-gpui/src/app/reading_pair/navigator/associations/mod.rs)
renders visible rows with GPUI's uniform list. Each row leads with the
passage, code identifier and line range. Both paths, the page and the
role follow. The link ID is available in the tooltip and accessibility
label. Use Up and Down to scroll the selection,
then Enter or click to open the pair. The automation selectors are
`btn-search`, `search-mode-associations`, `search-input` and
`association-<link-id>`. Search generations invalidate old replies and
mouse presses even when a filter returns to its previous value. Activation
checks the original link and region IDs against the current session.

[Navigation](../../crates/heron-gpui/src/app/reading_pair/navigator/associations/activate.rs)
uses the existing verified pair route. Markdown uses the highlighted
passage. PDF areas require a matching digest and a valid page. A pending
PDF choice expires on a newer search, document, selection or registry
revision. The source cursor follows a verified route. A stale source
anchor requires review. Commit IME text before choosing a row. Complete
independent sticky edits and saves before opening search. Dirty buffers,
parked drafts, pending backups and conflicts block navigation even when
the destination uses the current source path. A refused choice keeps the
palette open so Escape can return to the editor.

## Drawing and resizing the reading desk

The divider tracks the pointer in screen coordinates. Keep its proposed width
separate from the persisted ratio. The editor rewraps when the pointer rests
or the user releases it. A cancelled preview keeps the original preference.

PDF.js text positions use page units. Zoom scales the existing text surface
with the page. Citation rectangles use sheet percentages. During reflow the
viewer retains the text nodes and renders a replacement bitmap off the page.
Swap a completed bitmap only if its page still owns that render. Cancellation
or a failed refresh leaves an existing readable bitmap intact. The visibility
observer releases rasters when a page leaves the preload window.

For each layout pass, measure each PDF sheet once for its marked fragments.
Reuse the page-relative offsets while the sheet size, text node and parent
stay the same. Markdown must be remeasured as its lines can reflow. A new
paper geometry updates connectors and note positions without emitting a
new document load. See `desktop regression scenarios`（`../../tests/e2e/README.md`）.

## Cross-pane following
Both panes follow each other, with the active mode choosing the master:

- Code-primary: moving the cursor into a linked code range selects that
  theory region and scrolls the document to its quote. Wheel scrolling does
  not move the cursor, so browsing code does not retarget the theory pane,
  and leaving the linked range keeps the last region.
- Theory-primary: scrolling follows the first region in the upper-middle
  band with an unmuted link. It opens the file and centers the cursor at the
  start of that region's first unmuted link, keeping focus in the reader.
  Unlinked regions, regions with only muted links, and plain prose leave the
  code position alone. A pending read is discarded if the mark's owner order
  or eligible links change before it completes, even without another scroll.
  Scrolling or clicking the code pane
  pauses the follow and shows a 已暂停 · 恢复跟随 chip in the theory pane;
  the chip resumes it. A manual file selection also invalidates a follow still
  resolving its target, so a late read cannot switch the selection back.

Follow state is per-session, not stored. Region marks are read from the
rendered DOM, so the same logic covers Markdown and PDF pages.

## Split layout and connector lines

The unified workspace (`UnifiedWorkspace.vue`) is one grid:
`theory | 24px connector rail | code`. Each pane keeps its own scroll view; the
split is one 1px hairline in the rail with a 6px drag hot zone. A 3×26px grip
appears only on hover, focus, or drag, and dragging uses pointer capture.
Releasing below 10% or above 90% collapses that side into a 32px labelled strip;
the strip button and the toolbar (`收起/展开理论`, `收起/展开代码`) restore it.
Arrow keys resize by three points, Home/End/Enter collapse, and double-click
resets. Ratio and collapse state stay per project and work mode. An inline
first-use hint explains drag, edge-collapse, and toolbar restore; it is
dismissible, stored under `heron.unified-workspace-hint`, and can be reopened with the
toolbar help button.

The split follows the measured centre width. It aims for 400px for theory and
requires 480px for code plus the 24px rail. Theory can yield up to 8px as needed.
The displayed ratio is clamped while the saved per-mode ratio stays intact.
With the Agent open, a standalone project navigation column yields if its space
would make the split fit, then returns at its previous width when there is room.
Fresh and reset layouts use 220px for that column; a saved width of 232px can
still yield at 1440 because it does not leave the 896px reading budget.
If the user explicitly opens navigation while it was yielded, navigation stays
visible and the reading area falls back to one pane until the split fits again,
the Agent closes, or navigation is explicitly closed. A sash drag preserves
the pin; closing through the toggle or a dockview tab clears it, and each
project stores its own pin so switching projects cannot inherit a stale one.
The toggle reports the true state through `aria-pressed` and `aria-expanded`.
Below 896px of available centre width, the workspace shows one pane with an
accessible **理论 / 代码** switch, and it moves focus to that switch if the
splitter was focused. At 960 the navigation column yields instead, both panes
stay visible, and the split keeps 392px for theory, 480px for code, and the
24px rail. Between 896px and 1180px of centre width only the active pane (the
last one to receive a pointer or focus event) keeps its full head actions; every
other head keeps its path and a `···` menu that still owns the same actions.
Opening a code link or a region from the
visible pane selects the other pane in fallback without changing the saved work
mode; the switch remains the explicit control. The hidden pane stays mounted, so
its file selection and scroll survive switching, resize, and reload. Manual
collapse is not overwritten by the fallback and resumes when the split returns.

The theory footer is one 32px in-flow row with region and link counts plus the
current context. Region selection, long labels, secondary actions, and the full
region or link lists scroll inside the theory pane. The list's budget reserves
120 CSS pixels of document content after reader padding and visible chrome.
When there is too little space for a useful list, it takes the theory reading
area with a Return to document action. Tabs, the toolbar and the footer remain
visible. Registry details use the same pane-local view. Returning or pressing
Escape restores the reader's scroll position and trigger focus. Selecting a
region cancels pending scroll restoration, returns to the reader and reveals its
anchor. While a disclosure is open, a tall output drawer is temporarily shown at
140 px; its saved height returns when the disclosure closes. The code editor has a 12px
horizontal scrollbar below the text viewport. It follows Monaco's scroll
position and can be operated with the pointer, arrow keys, Home, and End.

The rail is the only channel for lines. `connectorGeometry.ts` picks the region
fragment nearest the theory viewport center and anchors it in the theory pane's
20px right gutter (a fragment that already reaches the gutter keeps its own
right edge), so a curve never crosses prose or a formula. The code anchor is the
first glyph column of the link's start line, measured through Monaco
(`SourceEditor.getLineAnchor`). Curves are cubic Bezier segments whose control
points stay inside the rail. One path is drawn per link, so a region linked to
several code ranges gets several paths, and a link to another file becomes one
aggregated file hint instead of a fake line.

The divider paints underneath the curves. The rail shares the pane stacking
context so transparent wire hit paths can sit above the visible SVG without
masking its strokes. Keep the divider and the wire targets independently
operable. `The continuity check`（`../../tests/e2e/block-continuity.mjs`）
compares WebView pixels with and without the path layer across the split.

A line renders only when both endpoints are inside their scroll viewports.
Otherwise a round edge hint sits at the top or bottom of the rail, with an
up/down chevron and the region tone; its title and accessible name name the
region, direction, and code target. Hints aggregate by direction and keep every
source ID. Their marker uses the region tone only when the group has one tone;
mixed groups use a neutral dot plus a compact count, with the derived tone set
sorted so input order cannot change the result. A single target is located
directly. Several targets open a small picker listing every region or link with
its document or line; Enter activates, Escape closes, and a pointer press
outside or a resize dismisses it. Scrolling or a registry change that alters the
group closes the picker so no stale target stays reachable. The same rules cover
the other-file hint, whose picker lists each external link. Clicking a theory
target dispatches `heron-focus-region`; clicking a code target selects the file
and reveals the line. The overlay SVG is `aria-hidden` and `pointer-events: none`,
and no decorations are added to Monaco or the theory document. Lines refresh on
either pane's scroll, window resize, splitter drag, collapse or restore,
document or tab switches, link changes, and theory mark mutations, coalesced in
one `requestAnimationFrame`. Hovering a region mark or placing the cursor inside
a linked range strengthens that region's lines. Hover follows the mark's current
owners without pointer movement and ends when the mark leaves the theory pane;
frame handles and tabs are overlay controls, so entering one keeps the pair
hovered until the pointer reaches the rail or the other pane.

## Reading desk, source edits and cards

`ReadingDesk.vue` hosts the file tree and the two readers. The application
does not mount the experiment, module or agent views. Their project files remain
on disk. SourcePanel enables the Monaco editor for supported project text and
uses `useSourceDrafts` for per-file drafts. Drafts include the edit base and
unsaved text in local WebView storage, scoped by project root and path. Saving
uses the desktop writer's expected-content check. An external change leaves
the draft available and the disk untouched. Reverting requires a second click.
Project metadata and the link registry remain read-only in this editor.

`贴卡片` uses a schema 3 region with a title, summary and quote anchors.
CardPins tracks visible quote marks and digest-matched page rectangles.
It places summaries and connection notes in whitespace measured from the
page raster. A connection note edits its own link. `Block actions`（`../../frontend/src/components/BlockActions.vue`）
pass the current link and the identifiers of its alternatives to TheoryPanel.
The comparison bar, selected wire and page text also open the editor directly.
`Moving a margin note`（`../../frontend/src/composables/useMarginMove.ts`）
captures the pointer on the pressed control. A click still edits. The drop
uses `the placement helper`（`../../frontend/src/lib/notePlacement.ts`）
with the same cached page ink, links and occupied rectangles as automatic
placement. Page fractions and Markdown offsets live in the existing
project/document layout preference. A region ID and a link note ID have
separate positions. Only explicit moves or resets change these preferences.
Keep the preferred position when the note temporarily falls back below a
narrow page. `The desktop test`（`../../tests/e2e/block-note-move.mjs`）
checks that moving a note leaves the paper, registry and source unchanged.
Compute the compact height from a single 18px title, 3px gap, 6px total
padding and 18px per visible line. A saved position uses the same fit test
as the live preview, including a two-line fallback at that exact position.
The restart fixture also checks the page-relative location after reopening.
`Margin persistence`（`../../frontend/src/lib/marginPersistence.ts`） mirrors
position changes and explicit resets in the local study store. Only read a
newer revision for the same project and paper. Ignore a late load after
navigation or another user move. The stored list has no note text.

The [MCP interface](../mcp.md) exposes the saved note text and the original
PDF anchor. Its reverse lookup and the desktop draft reviewer share
`column verification`（`../../frontend/src/lib/linkColumns.ts`）. A reviewed
parameter change must preserve its surrounding text. The
`desktop and stdio test`（`../../tests/e2e/mcp-block-notes.mjs`） reads a saved
parameter note and then verifies its removal through desktop undo in the same session.

`Note placement`（`../../frontend/src/composables/useNoteSurface.ts`） captures the
trigger before the toolbar unmounts and keeps the editor within the window.
The draft retains the original registry hash, locks the destination after a
change, and uses the same guarded save and undo as other edits. Scans can use rectangles
without a text layer. PdfReader remembers the first visible page
and its relative offset per project and document. Explicit region jumps run
after text extraction and take precedence over the saved position.

`我的卡片` lists user regions and existing regions with notes. It creates
a new Markdown file in `theory/` in selection order. The file contains note
text, anchor excerpts and links back to the source passage and saved code lines.
An existing file is never replaced during creation. `编辑文档` opens the
Markdown source in the editor. Saving refreshes the preview.

## Independent blocks in the native reading desk

The [session](../../crates/heron-app/src/session/blocks/mod.rs) accepts separate actions for creating blocks and connecting them. `plan_pdf_block` saves the geometry and document digest without requiring a code selection. It uses the [same nesting rules](storage.md#responsibilities) as drawing a box and its first link together. `plan_code_block` preserves a saved whole-line or UTF-16 selection, its snippet, digest and color. Both drag directions produce the same `plan_block_link(region_id, code_id, link_id, file_hash)` call. A code endpoint can be an independent block ID or the ID of a previous link containing the anchor.

As in `the legacy block map`（`../../frontend/src/lib/blockMap.ts`）, the source identity comprises the path, start and end lines, both optional columns and selected text hash. A new `implements` link copies that anchor and the paper quote without rewriting either block. A region may have many code endpoints and a code endpoint may serve many regions. The same pair cannot be added twice, even with a different link ID. Removing the last link leaves independently created blocks intact.

[Remove code block](../../crates/heron-gpui/src/app/reading_pair/anchors/blocks/removal.rs) calls `ProjectSession::remove_code_block` for one explicit block. The [SQLite writer](../../crates/heron-store/src/workspace.rs) rejects removal if any link in the project shares that exact source identity, including muted and off-page links. Disconnect or unpair those links separately. Overlapping and nested ranges have their own records, so removing an enclosing block neither removes nor reparents them. Only the selected record enters the `remove_code_block` undo group. The source file and its editor history do not change.

Plan once on an explicit action, not during paint or pointer motion. Run `BlockEdit::verify` off-thread against project-local regular files. It checks the PDF digest and the saved source file hash as applicable, and verifies the [exact range](../../crates/heron-app/src/session/blocks/selection.rs) including the full selected text hash when the stored preview is truncated. `commit_block_edit` rejects unverified plans, closed or replaced sessions, changed file stamps and revision conflicts. Each [paper creation](../../crates/heron-store/src/workspace/region_link.rs), [code creation or connection](../../crates/heron-store/src/workspace/blocks.rs) is one SQLite transaction, revision and undo group (`create_pdf_block`, `create_code_block`, `connect_blocks`). Only committed changes enter the session registry. These actions do not write YAML or source files.

### Reviewing a selection from an external AI

The [selection workflow](../mcp.md) shares an explicit snapshot. The client returns indices into its ordered paper lines and optional versioned file ranges. [Preview and review](../../crates/heron-gpui/src/app/mcp/review.rs) resolve these indices against the desktop's own geometry. Inspecting a suggestion leaves the normal editor selection and database untouched. [Acceptance](../../crates/heron-gpui/src/app/reading_pair/anchors/blocks/reviewed.rs) rechecks the original passage and source. It reuses a matching box or creates a cited subrange and routes the write through the existing session and SQLite edit path. Saving requires an explicit per-item action. Existing links and annotations are preserved.

The preview uses the same ink and frame checks as a saved wire. A dashed path is drawn only when the entire route is visible and connected. It has no registry or hit-test identity. For overlapping long detours, [spacing](../../crates/heron-gpui/src/app/reading_pair/anchors/blocks/planner/spacing.rs) tries adjacent clear rows in code order. It leaves direct connections untouched and rejects alternatives more than 12 logical pixels longer. Crowded passages can still share a route when there is no clear alternative.

### Changing a connection

[Dragging a port](../../crates/heron-gpui/src/app/reading_pair/anchors/blocks/drag/port.rs) back to its partner in GPUI resolves the unique wire by both endpoints, not by the selected link. Release uses the same disconnect command and content-transfer prompt as the inspector. A stale gesture or multiple matching wires cannot disconnect a link. The session still rejects duplicate connection requests; only this pointer gesture chooses a different command.

The [reading desk actions](../../crates/heron-app/src/session/blocks/wire.rs) use the same verification and commit steps. `plan_rewire` changes one endpoint on the same PDF page and version or in the same source file. It preserves the link ID and rejects an unchanged or duplicate pair. `plan_disconnect` removes one link. Both preserve existing blocks. If the old source anchor would lose its last reference, the transaction creates a standalone block with the old range, columns, hash and paper tone. Each action has one undo group, `rewire_link` or `disconnect_blocks`.

A note, saved position or evidence blocks either action by default. Only an explicit disconnect with `keep_on_paper` can [transfer the content](../../crates/heron-store/src/workspace/blocks/disconnect.rs). A different note follows the existing summary after a blank line. Evidence moves to the original region. PDF keys change from `pdf-link-note:<link>` to `pdf-region-note:<region>` and canvas keys from `link-note:<link>` to `<region>`. Each key change journals a removal and insertion with unchanged geometry and timestamp. An occupied destination, incompatible owner, invalid position or summary over 2,000 UTF-8 bytes cancels the transaction.

Only confirmed, unmuted `implements` wires with a matching paper anchor are eligible. Inline parameter pairs and links referenced by any saved checkpoint in the research copy stay protected. A checkpoint saved during verification invalidates the plan. For a local source edit, [`preview_checkpoint_range`](../../crates/heron-app/src/session/research_copy/checkpoint/mod.rs) checks the saved file and paper against the same baseline or previous checkpoint as an explicit save. Preview never writes a checkpoint or changes the link. See the [transaction tests](../../crates/heron-app/src/session/tests/pdf_area/blocks/wire.rs) and [checkpoint tests](../../crates/heron-app/src/session/tests/research_copy/checkpoint.rs).

## Region frames

### Native reading desk

The [route planner](../../crates/heron-gpui/src/app/reading_pair/anchors/blocks/planner/exits.rs) projects an automatic paper exit onto the nearest reachable height in the visible source range. Overlapping ranges can share a horizontal line. With a vertical gap, the [curve](../../crates/heron-gpui/src/app/reading_pair/anchors/blocks/route/segment.rs) leaves and enters horizontally. Obstacle checks, stroke picking and paint use the same geometry. Existing side preferences, custom ports, other frames and printed text can require a detour. Only outer associations participate in automatic routing. A standalone inline symbol still uses its paired number.

[Groups](../../crates/heron-gpui/src/app/reading_pair/anchors/parameters/groups.rs) follow stored parent IDs through strictly enclosing rectangles on the same paper page. An incidental overlap cannot establish a group. Each outer frame starts at 1. Symbols on one baseline read from left to right. Each pairing has an internal identity independent of the displayed number. Identical resolved occurrences within a group can share an identity. Two independent steps pointing to the same block keep distinct identities. Adjacent groups start at different positions in the color palette. Nested groups on other pages stay out of the current source gutter.

The [layout](../../crates/heron-gpui/src/app/reading_pair/anchors/parameters/badges/placement.rs) searches for an ordered row under an equation or a column beside an algorithm. Stacked equations can use the page margin. Numbers avoid paper text, code glyphs, drag grips, notes, ports and painted wire segments. A nested source range uses a free gutter position when available. Multiple arguments on one line use their actual order in the source, even if it differs from the paper. Hit targets, editor content and scroll positions stay fixed during the 340 ms lift. Activating a number reveals its partner and cues that destination alone. Reduced motion retains the selection and color change.

[Parameter pairs](../../crates/heron-editor/src/document/parameters/mod.rs) resolve exact source occurrences for the active paper and file. [Column anchors](../../crates/heron-domain/src/links/parameters/mod.rs) store one-based UTF-16 positions with an exclusive end. The next-line sentinel `1` maps to the physical line end. The editor exposes zero-based character ranges. A dirty buffer, invalid UTF-16 boundary, stale saved hash or mismatched snippet blocks unverified navigation. A nested multi-line target keeps its block identity and source checks. A child in another file goes through normal file navigation and verification. Grouping changes the reading view without rewriting the project registry.

### Legacy frame controls

The `区域框` toolbar toggle draws frames around the current theory regions and
their linked code ranges. Visibility and frame padding are local preferences.
A block uses a light wash with a thin border. Its linked code shares the tone.
The active connection gains a stronger curve and endpoints. Exact variable
matches use `matching numbers`（`../../frontend/src/lib/parameterPairs.ts`）
with underlines. `Badge layout`（`../../frontend/src/lib/badgeLayout.ts`） checks
local gaps near each occurrence before using the clear gutter lane. Use the exact occurrence to recover the missing side on activation. Parent block curves stay in place. The reading
index exposes the active reader's headings, PDF bookmarks and page count.
Jumping via the index changes the page independently of the selected pair.
The PDF canvas targets at least 2× the CSS extent, limited to 8,388,608 pixels
and a 16,384 px edge. Release rasters outside the 600 px preload margin. Keep
search, links and text selection on the original page coordinate system.

`PairNavigator` shows names and resolved ranges above the panes. It searches
unmuted region links by multiple terms across paths, labels, roles, notes and
symbols. It lists 50 matches at a time without scanning other source files.
Clicking a marked passage with several targets scopes the list to those targets.
A choice rechecks the snippet. Unique moved snippets jump to their new line.
Missing, unreadable or stale targets leave the current source in place. A code
frame's edge button returns to the passage. On short frames its central hit
area takes precedence over the inner ends of the left resize handles so a
single line supports both navigation and dragging. Explicit choices take precedence
over scroll events while their source is being read and while the reader
scrolls to the chosen passage. Wheel, pointer or keyboard input in the
reader hands control back to the user immediately.

Hover reveals the corners in reading mode. Selecting a block in **框选**
keeps its grips available. Drag a square to resize or use a mid-edge grip
to constrain the change to one axis. Round ports connect whole blocks.
Small glyphs have a transparent center and a draggable underline.
`BlockGesture`（`../../frontend/src/components/BlockGesture.vue`） draws a live
preview on a temporary Konva layer with pointer handling left to the panes.
The `drawing surface`（`../../frontend/src/lib/gestureCanvas.ts`） grows in
128px increments for a box. Pure translations reuse its bitmap. When a wire
stays over the same target, reuse the path and still check the final pointer
position on release. The `route planner`（`../../frontend/src/lib/dragRoutes.ts`）
indexes related PDF children and shared endpoints once per gesture.
`Hit testing`（`../../frontend/src/lib/wireHit.ts`） chooses the nearest stroke
in overlapping hit areas, in either reading or connection mode. Use the same
wire validation for preview and release. See `the movement checks`（`../../tests/e2e/block-fluidity.mjs`）
and `the close-curve test`（`../../tests/e2e/wire-proximity.mjs`）.

`The block editor`（`../../frontend/src/composables/useBlockEditor.ts`） saves
a changed anchor once on release. A single-page PDF quote gains page
coordinates on first resize or move. Moving a PDF parent updates the child
anchors and every linked quotation in one replacement. Guided symbol binding
defers both the child and its link until the code selection succeeds.
Disconnecting an annotated link requires explicit confirmation and transfers
notes and evidence to the underlying region before preserving both endpoints.
Code grips change line or column bounds.
A Markdown top or bottom grip adjusts the quotation. Escape discards the
preview. Undo restores the previous registry including the original anchors.
Partly clipped selections require scrolling into view before editing.

For local padding, use a Markdown corner or focus a port and press an arrow.
Shift with an arrow reduces padding. Home resets it. The
`heron.region-frames:<root>` local-storage entry stores these preferences
separately from the registry. `heron.code-crops:<root>` stores multiline
horizontal extents in editor font units by source anchor, shared between
standalone and connected blocks. The registry retains the continuous source
range, including selection columns. Frames follow PDF page geometry, Markdown
fragments and Monaco line measurements through scrolling, wrapping and
splitter changes. An unresolved link keeps its paper mark without a code
frame or curve. Muted links stay hidden.

Only the current theory document and current code file participate; muted links
and links whose snippet no longer resolves are excluded. With both side panels
open at 1280px the center panes are narrower than `MIN_THEORY_WIDTH` and
`MIN_CODE_WIDTH`, so wide formulas and long code lines rely on each pane's
horizontal scrolling rather than being wrapped.

## Creating from a selection

Selecting theory text raises a floating bar next to the selection with two
actions: 建区域 opens an inline card (no modal) anchored under the selection
with the quote prefilled, the name field focused, type and summary fields, and
Escape to close; 关联代码 is enabled once a code range is chosen. With a region
selected it links straight to that region; without one it opens the code-first
picker (RegionPicker) listing every non-muted region across all documents with
a label/path filter; ArrowUp/ArrowDown move the highlighted row and Enter
chooses it (or click a row), creating a confirmed user link from the selected
code range to that region, including regions from other documents.
An empty project reports that a theory region must be created first. The bar keeps the selection alive (`mousedown.prevent`), hides while
the region card is open, on document scroll, on Escape, and whenever the
selection clears. The document header keeps its buttons as the discoverable
fallback and adds a 区域 menu listing every region in the document with its
color dot and link count, so a region can be selected from the header (short
tab path) instead of tabbing to the footer chips. The path row keeps 总览, 区域,
关联代码, 复核, and 更多 visible; the path itself shrinks with ellipsis. 更多 opens
the shared keyboard context menu for 目录, 查找, AI 分区 when an agent exists,
建区域, and 撤销/重做 when those stacks are non-empty. Each entry keeps its
existing disabled reason and action. The menu opens on click,
Enter, or Arrow keys, supports ArrowUp/Down/Home/End navigation with wrap,
and Escape closes it and returns focus to the trigger. Selecting a region in
the footer adds 编辑 and 删除 next to 找实现: 编辑 reopens the same card with the
stored kind, label, summary, and quote, and saving rewrites that region in
place; 删除 asks for a second click, then removes the region together with its
links in one save and reports how many links went with it. A region that still
has child regions is refused until the children are removed. Review opens as an
inline drawer anchored to the bottom of the theory pane (no modal): it lists
the stale or muted links of the current document with rebind, mute, and delete
actions, takes focus on open, closes on Escape or ×, and returns focus to the
复核 trigger; switching project or document closes it.

Code-first linking was verified in the real window on the DDPM project: with
all 230 lines of `code/ddpm.py` selected, 关联代码 opened a picker reporting 8
regions, the filter 采样 left only 反向采样, and picking it showed
`已关联 code/ddpm.py → 反向采样`. `theory/links.yaml` gained a confirmed link
with `region_id` of 反向采样, `theory/ddpm.md`, `code/ddpm.py` L1–L230, and the
code chips changed from 7 to 8 段关联 while the footer showed 1 处代码 under
反向采样. Escape closed a reopened picker. In a later run, ArrowDown twice plus
Enter selected 前向加噪与终点近似 with the same persisted link and notice.

Right-clicking a selection in a Markdown or PDF text layer opens a shared
context menu grouped by purpose. Copy actions come first: 复制选区, plus
复制 LaTeX only when the whole selection belongs to one rendered inline or
display formula and KaTeX retains its original TeX annotation; partial formulas
and ordinary prose never produce guessed source. The association group offers
创建理论区域, 关联代码, and 查找对应实现. A selection inside a saved region adds
编辑区域 and 拆分区域; when the region has links it adds 定位关联代码 (opens the
linked code at its resolved line), 编辑关联 (reuses the review drawer; several
links read 管理 N 条关联), and 解除关联 (direct with one link, a per-link submenu
labeled with the code path and line range when several, and 确认解除关联 when the
link is already pending deletion). The AI group holds an AI 解读 submenu
(解释理论, 推导公式, 解释符号与变量, 生成伪代码, 对照代码实现) and 发送至 Agent,
which only fills the prompt and explicitly leaves it unsent. 添加笔记 opens the
region card with its summary prefilled and is disabled with a named reason
when the selection has no region. The selected range stays active while the menu
has focus. 创建理论区域 reuses the inline region card and its prefilled quote;
关联代码 reuses the code-first region picker and is disabled with an explanation
until code is selected. Right-clicking an association row in the overview review
tab or the document review drawer offers 打开代码, 打开复核, 忽略/恢复提醒, and
删除. Delete writes nothing on the first choice: it sets the existing
pending-delete state, and only the subsequent 确认删除 removes the link.
Shift+F10 and the Menu key open the same menus for a focused row or selection;
Escape, arrows, viewport clamping, and focus restoration come from the shared
`ContextMenu`（`../../frontend/src/components/ContextMenu.vue`）.

An AI intent sends the selected quote and the existing code context with a
task-specific instruction (explain, derive, symbols, pseudocode, or compare);
the reply stays read-only, never creates or edits associations, and must mark
uncertainty. An unconfigured session opens settings instead of sending, a
running session is not interrupted, and failures remain visible. Creating a
link from the theory menu freezes the code selection, project root, and registry
generation before opening the region picker; changing any of them before
confirmation leaves the registry untouched and reports that nothing was saved.

The code editor keeps Monaco's native menu for an empty selection and
intercepts only a non-empty right-click, Shift+F10, or the ContextMenu key for
the shared keyboard `ContextMenu`（`../../frontend/src/components/ContextMenu.vue`）.
The code selection menu copies code alone or code with its project-relative
path and line range; locates an intersecting resolved theory link
(定位对应理论); edits it (编辑关联); or deletes it after confirmation
(解除关联). Cancelling edit/delete writes nothing. 关联理论 / 检索候选 links a
manually chosen saved region, preserves the code selection while the user
creates a new theory region, or offers local candidates. Its AI 解读 submenu
offers 解释代码, 还原数学公式, 分析算法流程, 时间与空间复杂度, and
检查理论与实现是否一致; each sends the selected code plus linked theory context
under the same read-only rules, and 发送至 Agent fills the prompt without
sending it. 添加笔记 opens the intersecting link's editor with its note
prefilled and is disabled with a named reason when the selection has no link.
`CodeContextMenu.vue`（`../../frontend/src/components/CodeContextMenu.vue`） sends
registry changes to `TheoryPanel.vue`（`../../frontend/src/panels/TheoryPanel.vue`）
through the typed `heron:theory-registry-save` request, so code-side changes
reuse the existing hash/root generation checks, atomic backend save, undo stack,
and `heron-links-changed` refresh. The menu freezes the project root and the
registry view (existence, hash, warnings, and records) when it opens. A project
switch before submission refuses the write. The request carries the base view
used to build the edit, whose hash guards the atomic save. On a hash conflict,
the menu reloads the registry while keeping the code selection and chosen region.
A confirmed retry uses the refreshed view. Undo restores the registry snapshot
used by the successful write. If an external version replaces the current
registry, earlier undo and redo entries are discarded to protect outside edits.
The header, close button, and conflict notice stay visible above the scrolling
content. After a failed write, focus moves to the notice in the currently open
panel of the initiating kind, including when that panel was closed and reopened
while the save was pending. If the panel stays closed, focus is unchanged. Tab
continues to its form controls. A failed reload keeps its
read error available. The editor shows the refreshed role and note and prompts
for another save or removal confirmation according to the action that failed.
A link removed externally closes the editor. The menu clears a chosen region
if the reload finds it missing. A same-hash rejection uses neutral wording
because it can mean a blocked partial registry, a busy panel, or an unready
panel. The specific state stays in the theory status. A successful reload
notifies other views. A non-conflict write failure remains a distinct save
error. New links freeze their
snapshot before the asynchronous anchor and abort if it changed before saving. A request is claimed synchronously by only the first
ready theory panel for that project; other panels and panels for another project
reject it without writing. A missing theory-panel handler also fails without
writing. New links use the same
`codeAnchorFromSelection`（`../../frontend/src/lib/codeAnchors.ts`）
helper as theory-side creation, including UTF-8-bounded snippets and SHA-256 hashes.
They revalidate the project and active file after the anchor resolves and discard
the link if either changed.
Monaco retains its generation-guarded 复制代码位置 keyboard action and Ctrl+C.
The original editor integration is in `SourceEditor.vue`（`../../frontend/src/components/SourceEditor.vue`）
and `SourcePanel.vue`（`../../frontend/src/panels/SourcePanel.vue`）.

Both selection menus support one level of nested actions. A row with children
shows a chevron and reports `aria-haspopup="menu"` plus its expanded state. Its
submenu renders as a sibling fixed-position menu teleported to the document
body, so the root menu's own scroll area cannot clip it; it opens to the right,
flips left at the viewport edge, and keeps 8px margins. Hover opens after 120ms
and leaves a 180ms grace period, while ArrowRight, Enter, or Space opens it and
ArrowLeft, Escape, or Tab returns to the parent row. Arrow keys, Home, End,
Enter, and Space traverse items; disabled rows expose their reason through
`aria-describedby`. The root menu keeps its single 322px column and item styling,
so a submenu reads as the same surface, not a second dialog.

## Merging regions

The edit card adds 合并: a select of the current document's other regions (the
region itself and its descendants are excluded) and a two-step button — the
first click becomes 确认合并, the second performs the merge. Both regions must
resolve in the rendered text; the target's anchors are recomputed from the union
range (start from the earlier region, end from the later one), source links and
evidence move to the target, child regions reparent to it, and the source region
is removed in a single save. The target keeps its label, summary, and kind. A
region that no longer resolves reports `区域「…」在正文中无法定位，无法合并。`
and nothing is written; different documents are refused.
`mergeRegions` (`regionMerge.ts`（`../../frontend/src/lib/regionMerge.ts`）) applies
the registry transformation.

Verified in the real window: merging 测试覆盖与验证边界 into 噪声预测目标 asked
for confirmation, then reported `已将「测试覆盖与验证边界」并入「噪声预测目标」，移动
1 条关联。`; the file kept 7 regions and 7 links, the target's start stayed at
`The network … predicts the noise` while its end moved to the source's later
text, and both links belong to the target.

## Splitting a region

With a region selected and text selected inside it, the footer offers 拆分. The
split boundary is the start of the selection: the original region keeps its id,
label, summary, links, and evidence with the left range, while a new region
labeled `<label>（续）` takes the right range with a fresh color and empty
summary under the same parent. The boundary must lie strictly inside the
region's resolved range and both halves must be non-empty, otherwise a notice
explains why nothing was written; the registry changes in one save and can be
undone. `splitRegion` (`regionSplit.ts`（`../../frontend/src/lib/regionSplit.ts`）)
applies the transformation.

Verified in the real window: selecting one character in the middle of
实验设置与产物 and clicking 拆分 reported `已拆分区域「实验设置与产物」，新增
「实验设置与产物（续）」。` The file went from 8 to 9 regions, the original end
quote moved to the text before the boundary (`SiLU layers with 128 units…`), the
new region started at `Training: 5000 Adam…`, and all 7 links stayed on the
original region.

## Region hierarchy

Regions can nest. The edit card adds 上级区域 listing the current document's
other regions (the region itself and its descendants are excluded, so the
parent chain cannot cycle); 无（顶层） clears the parent. The registry stores
`parent_id`. The 区域 menu orders parents before children and indents a child by
14px per level, using `regionTree.ts`（`../../frontend/src/lib/regionTree.ts`）; a
missing or cyclic parent renders as a root so malformed data still shows every
region once. Deleting a region that still has children is refused with
`该区域包含子区域，请先删除子区域` before any confirmation step. Coverage and
link counts stay per region: a parent with only linked children shows 未绑定,
and the child reports its own links.

Verified in the real window on the DDPM project: all eight menu entries started
at 12px; setting 反向采样's parent to 前向加噪与终点近似 wrote
`parent_id: reg_ff04…`, moved the child directly after its parent at 26px, and
deleting the parent was refused with the region count unchanged; choosing
无（顶层） cleared `parent_id` and returned the entry to 12px.

## Code-side region chips

The source header lists the distinct theory regions whose resolved code range
covers the active line, with their tone dots, up to three chips. Stale or
unreadable anchors do not produce marks or chips. Clicking a chip
dispatches `heron-focus-region`, which opens the region's document if needed and
scrolls/selects that region — the reverse of the theory-to-code chips. Loose
links without a region do not appear, duplicate regions are collapsed, and the
list follows the editor's active line, so moving the cursor updates it. The
lookup uses `codeLineRegions.ts`（`../../frontend/src/lib/codeLineRegions.ts`）.

Verified in the real window: opening the `code/ddpm.py` L44–51 link from the
区域内 footer listed 前向加噪与终点近似, 反向采样, and 复现范围 in the source
header; clicking the first chip selected 前向加噪与终点近似 in the theory footer.

## Batch AI alignment

When a configured agent exists and regions are unbound, the footer offers
AI 全部找实现. It processes up to eight unbound regions in order: for each it
reuses the per-region alignment prompt, waits for the turn, and keeps only the
first parsed suggestion as a batch draft row showing the region, code path and
range, and the agent's evidence. Drafts are listed in a footer panel and are
written only when 采纳 is clicked, which creates a confirmed `agent` link for
that region; × discards a row. The progress notice names the current region,
and 停止 AI 批量 ends the queue after the running turn. Regions without a valid
reply are counted in the final notice. The queue is capped at eight to bound
token use.

Verified with the live agent in the main window on a copy of the DDPM project
(one unbound region): the batch reported `正在处理 1 / 1`, finished with one
draft in about 20 seconds, and adopting it stored a confirmed `agent` link for
反向采样 at `code/ddpm.py` L202 with the panel cleared and the total at eight
links.

## Candidate suggestions

`suggestCodeCandidates` (`candidates.ts`（`../../frontend/src/features/algorithms/candidates.ts`）)
ranks public Python interfaces for a theory selection using explainable term
overlap: name matches weigh 2, file-path matches 2, signature/docstring matches
1, and a docstring that shares at least three distinct terms earns a +2
passage bonus so a name echo cannot outrank a paragraph-level match. Simple
plurals fold (encodings/encoding), equal scores prefer functions over methods
(a method's qualified name echoes its class tokens), test files are excluded
(they belong to validation, not implementation), stopwords and words shorter
than three letters are dropped, CJK-only selections return no candidates
rather than weak guesses, and every candidate carries the overlapping terms as
its reason. The engine is tested
(`candidates.spec.ts`). The region footer exposes 找实现: it ranks candidates
for the selected region's quote, each row shows the symbol, path, line range,
and overlapping terms, a row click opens that code range, and 关联 creates the
link through the same validated save path only when the user clicks it. AI
drafts still go through the review drawer instead.

When available, **找实现** first asks the
[codebase-memory-mcp integration](code-memory.md) for up to five ranked code
locations (structural/BM25 graph matches plus literal `search_code` matches
inside the configured `code_roots`, excluding tests and documentation labels)
and shows them ahead of the local candidates; overlapping local results are
deduplicated and the local engine fills remaining slots. If the external tool
is missing, still indexing, or has no match, the local engine alone produces the
same rows and notices. **全部找实现** uses the same merged source and takes the
top candidate for each region.

全部找实现 extends the same engine to every unbound region: it takes the top
candidate per region, reports how many regions had no candidate, and lists
`区域 ← 符号` rows. 采纳 writes one link; 全部采纳 reads every candidate file
and writes all usable links in one save, skipping files that fail to read and
reporting the counts. Nothing is written before a click.

## AI alignment drafts

The agent is an assistant, never an author: it drafts suggestions that the user
accepts one by one. The reply contract is a fenced JSON block (prose around it
is ignored, the last block wins):

```json
{"suggestions": [
  {"quote": "exact paper text", "path": "code/impl.py", "start": 52, "end": 59,
   "evidence": "why these ranges correspond", "confidence": 0.8}
]}
```

`parseAgentSuggestions` (`agentDrafts.ts`（`../../frontend/src/lib/agentDrafts.ts`）)
accepts the last fenced JSON block, or, when the agent omits the fence, the
last balanced `{"suggestions": …}` object (braces inside strings are matched).
It validates the payload: the quote must be non-empty and at most 2000 characters,
paths must stay project-relative (no absolute paths, drive letters, or `..`),
line ranges must be positive integers with `end >= start` and at most 400 lines,
evidence is capped at 500 characters, confidence is optional and must lie in
0..1. Invalid entries are dropped rather than repaired, duplicates are
collapsed, and at most eight suggestions survive. An empty result means "no
credible correspondence" and must be shown as such, not padded.

`buildAlignmentRequest` composes the one-shot prompt for a selected passage: it
names the theory path and the configured code roots (defaulting to `code/`), fences the quote, and declares the quoted text to be
data rather than instructions, so a paper that contains imperative text cannot
redirect the agent. The same constraints as the parser are restated to the
agent (project-relative paths, real line numbers, at most three candidates,
JSON block only).

`问 AI` and **AI 全部找实现** also fetch up to four locations from
[codebase-memory-mcp](code-memory.md) and pass them as optional `locations`.
The prompt renders sanitized, length-bounded lines such as
`- "code/mha.py" L83–L130 forward（…）` under an explicit statement that the
index is only a starting point and files and line numbers must be verified.
Unsafe paths, control characters and excess entries are dropped; an external
tool failure leaves the prompt unchanged.

The region footer exposes 问 AI: it sends `buildAlignmentRequest` through the
shared agent session, waits for the turn, parses the reply, and shows each
suggestion as a row with the code span, confidence, the agent's quote, and its
evidence. 采纳 writes a confirmed link with `source: agent` and stores the
evidence as the link note; × drops one suggestion. An empty or malformed reply
leaves the list empty and tells the user to fall back to local candidates or a
manual link.

The reverse lookup in `theoryCandidates.ts`（`../../frontend/src/lib/theoryCandidates.ts`）
uses the same term normalization against non-muted saved regions. It shows the
matched identifiers and exact region quote, never creates a relationship before
a click, and reports an empty result instead of guessing from weak CJK-only
matches. Its scope is explicitly the saved registry, not every unpartitioned
Markdown/PDF passage; full-document semantic retrieval remains future work.

## PDF pipeline

Explicit jumps to a PDF wait for the matching binary and its text layers.
The reader scrolls within its own viewport, keeping the quote visible when a
page exceeds the available height. Frames follow the selected text bounds
instead of covering adjacent columns. Zoom and window resize preserve the
first visible page and its proportional offset.

`read_project_binary_file` returns the PDF as base64; `PdfReader.vue` decodes it
and renders pages with pdf.js (`pdfjs-dist`). Each page draws a canvas lazily
through an IntersectionObserver. Text layers are built in the background for
every page after the pages mount (`ensureTextLayers`), because quote resolution
and AI partitioning need the whole document text; the reader dispatches
`pdf-text-ready` when the pass finishes so link status is recomputed. The
text-layer spans reuse the same `.theory-region-mark` spells as Markdown, so
region colors and selection anchors behave identically. Region marks are applied
incrementally: re-applying the same set keeps existing spans and wraps only
added or changed regions, which keeps adoption responsive on long papers
(measured 3.2 s for a full 11-region re-wrap vs 0.3 s for one added region on a
25-page PDF). Page scale derives from the pane width; a resize rebuilds the view
and re-resolves marks. The text-layer CSS is unscoped on purpose: PDF.js creates
the spans imperatively, outside Vue's scope attributes.

### Native PDF outline

The native reader opens the file once on its background worker. [`PdfDocument::source_bytes`](../../crates/heron-pdf/src/lib.rs) borrows the bytes Hayro parsed, so the paper digest, rendered pages and outline describe the same revision even if the file changes during opening. Call [`outline`](../../crates/heron-pdf/src/outline/mod.rs) once per open document and cache the result outside the paint loop. A missing outline returns an empty list. A failed outline read leaves the document available for page navigation.

The [resolver](../../crates/heron-pdf/src/outline/destinations.rs) visits embedded bookmarks in document order. It accepts local `Dest` and `GoTo` targets, resolves names through the destination name tree before the older catalog dictionary, and matches page object numbers and generations against Hayro’s existing ordered pages. Entries use zero-based depth and page indices. Unresolved or ambiguous targets have no page. External actions are skipped and their children retain the nearest visible ancestor’s indentation. No action is executed. Page numbers in the UI start at one.

Traversal is iterative and cycle-checked. Each tree permits 32 levels and 2,048 nodes. The name tree permits 16,384 pairs and destination keys up to 512 bytes. An incomplete name-tree traversal disables named jumps. Titles use PDFDocEncoding or BOM-marked Unicode, limited to 256 characters. The `truncated` flag reports cycles and limit hits. [Regression cases](../../crates/heron-pdf/src/outline/tests.rs) include indirect targets, malformed data, source replacement and the FlashAttention paper.

### Legacy PDF bookmarks

The 更多 menu's 目录 action shows embedded PDF bookmarks in document order with nested
indentation and one-based page numbers. The reader uses PDF.js `getOutline`,
`getDestination`, and `getPageIndex` to resolve internal targets once when the
document loads, following the
[PDF.js viewer](https://github.com/mozilla/pdf.js/blob/v6.5.438/web/pdf_outline_viewer.js)
pattern. Unresolvable bookmarks stay listed but do not jump; external targets
are skipped, and 目录 is disabled with an explanation when no internal bookmark
remains. A click sets
the reader's scroll position directly instead of using `scrollIntoView`, which
on WebKitGTK left the target page one header height below the top. Heron jumps
to the page, not to a zoom or position within it.

The header also shows the current page as `7 / 15`, updated from the scroll
position on animation frames. The bookmark list highlights the section whose
page is the greatest one reached, so front matter with no bookmark shows no
highlight and appendices that jump backwards still select correctly.

On Linux/WebKitGTK, *Attention Is All You Need* showed 22 bookmarks
(Introduction on page 2, Training on page 7). Choosing Training scrolled page 7
to the top, changed the indicator to `7 / 15`, and highlighted Training when
the list reopened; returning to the top showed `1 / 15` with no highlight. A
PDF without bookmarks showed `1 / 24` and no 目录; switching to Markdown
removed the indicator and restored the heading list.

## Undo

Every successful registry save — creating, editing, or deleting a region or
link, changing a role, note, color, mute state, or evidence — pushes the
previous `TheoryLinksFile` onto an in-memory stack capped at 50 entries. The
stack is cleared when the project changes. Ctrl/Cmd+Z outside Monaco and form
fields, or 撤销 in the 更多 menu while the stack is non-empty,
saves the newest snapshot through the same hash-guarded write and reports
`已撤销上一步改动`. A failed save keeps the entry, and an external edit
surfaces the conflict error instead of overwriting; undo history is not
persisted across restarts.

Verified in the real window: changing a link role from 假设 (assumes) to 实现
(implements) wrote `role: implements`; real Ctrl+Z restored `role: assumes`,
real Ctrl+Y re-applied `role: implements`, and a further role change made the
重做 button disappear. Ctrl+Z inside the note input left the registry
unchanged, and the 撤销 button performed the same restore.

## Reading continuity across restarts

The last opened theory document is remembered per project root, and Markdown
scroll offsets are stored for each `project::document` key in localStorage
through `theorySession.ts`（`../../frontend/src/lib/theorySession.ts`）. Opening a
project restores that document and switching to it restores the offset; PDFs
keep their position only for the session because pages and text layers are
rebuilt asynchronously. Missing or invalid values are ignored, and blocked
storage silently falls back to the session-only behavior. The store is
debounced by 400ms and captures its key when scheduled, so switching
documents cannot write one document's offset under another.

Verified on the isolated window: scrolling the DDPM Markdown to Sampling
(983px) and switching to `papers/attention.pdf` stored only the Markdown
offset; after a full restart the project reopened `papers/attention.pdf`, and
switching to `theory/ddpm.md` restored scrollTop 983 with no PDF offset key
written.

## Project-wide review tab

When the registry has muted links or non-muted links whose region is missing or
muted, 总览 gains a 复核 tab counting both. Rows show the quote, code path and
range, and a 已忽略 / 未归入区域 badge; clicking a row opens that document and
selects its region when one remains. Muted rows offer 恢复, which writes
`muted: false` through the usual hash-guarded save; loose rows offer a two-step
删除 that removes the link and its evidence. Stale detection still requires the
document to be rendered, so stale links stay in the per-document review drawer,
where muting and rebinding live. `reviewBuckets` in
`reviewLinks.ts`（`../../frontend/src/lib/reviewLinks.ts`） builds the lists.

Verified on a copy with one muted link and one link with no region: the dialog
showed 原理 / 代码 2 / 复核 2, the two rows carried their badges and code
ranges, and clicking the muted row closed the dialog on its document. Restoring
the muted row removed it and cleared `muted`; deleting the loose row through
删除 → 确认删除 removed it and took the file from 7 to 6 links.

## Markdown current section

The Markdown 目录 highlights the section containing the reading position. On
open and on panel scroll (one animation frame), `tocCurrent.ts`（`../../frontend/src/lib/tocCurrent.ts`）
picks the last h2/h3 whose top has reached 24px below the panel's top edge. No
entry is highlighted while the reader is above the first heading, and the list
scrolls the current entry into view when it opens, matching the PDF bookmark
behaviour. Switching documents clears the highlight.

Verified on the DDPM Markdown document (6 headings): scrolling to Sampling and
reopening 目录 highlighted Sampling; scrolling to Training objective and
reopening highlighted Training objective.

## Finding text

Ctrl/Cmd+F or 查找 in the 更多 menu opens a find bar over the rendered document.
`findTextRanges` in `theoryAnchors.ts`（`../../frontend/src/lib/theoryAnchors.ts`）
walks the same visible text nodes as quote resolution (hidden math excluded),
matches case-insensitively across element boundaries with whitespace runs
folded (line breaks and non-breaking spaces included) and hyphenated words
joined, so "self-\nattention" and "self-attention" both match either query, and
stops at 200 ranges.
The current match is highlighted with a DOM selection and centered; Enter and
Shift+Enter cycle with wraparound, and Escape closes the bar and clears the
selection. The shortcut is ignored inside Monaco, inputs, and contenteditable
hosts, so the code editor keeps its own find. When PDF text layers finish
building, an open search re-runs without resetting its position, because later
pages only append matches.

Verified on Linux/WebKitGTK: in *Attention Is All You Need*, "self-attention"
reported `1 / 24` with the matched text selected, Enter showed `2 / 24`, and
Shift+Enter returned to `1 / 24`; Escape closed the bar and cleared the
selection. In the Markdown document, "Adam" reported `1 / 2` with the match
selected. Ctrl+F dispatched from an input left the bar closed. Searching
"attention is all you need" matched the two-line title as `1 / 1` with
`Attention Is All You Need` selected. In a Markdown fixture with
"Self-\nattention", "self-attention" and "selfattention" each reported
`1 / 2`; the first selected `Self- attention` and Enter moved to the inline
`Selfattention`, while a query with a space did not match. On the PDF, all 24
inline matches still worked. Searching "Adam" in the Markdown document reported
`1 / 2` with two `doc-find` ranges, and "attention" in the PDF reported 85
matches with 85 highlighted ranges; "attention is all you need" reported
`1 / 1`; Escape removed the highlight group.

## PDF links

Each page gets transparent hit areas over its Link annotations, inside a
`.pdf-links` layer above the text layer; text selection still works everywhere
outside those rectangles. Internal destinations are resolved lazily on click
with `getDestination`/`getPageIndex` through
`bookmarkPageIndex`（`../../frontend/src/lib/pdfBookmarks.ts`）; when the
destination is an XYZ target, its top coordinate is converted through the
page viewport so the reader lands at that line inside the page (clamped to the
scroll range) instead of the page top, and the page flashes briefly. Bookmarks
still scroll to the page top. External `http(s)` and `mailto:` URLs are handed to the system opener
through `open_external_url`, which rejects any other scheme and uses
`xdg-open`, `rundll32 url.dll,FileProtocolHandler`, or `open` per platform.
Scheme-relative Markdown links (`//host/...`) are normalized to `https:` before
they reach the opener.
Damaged annotations are ignored, and a zoom rebuild recreates the hit areas with
the new scale.

Verified on `papers/attention.pdf`: all 113 link annotations rendered (18
external, 95 internal); clicking citations moved the reader to 5000–5500px
(the references), `javascript:` was rejected by the backend while an `https`
URL opened through the system opener with `BROWSER=/bin/true`, an external hit
area raised no error notice, and zooming to 110% rebuilt all 113 hit areas.
The first citation on page 2 landed on page 11 with a 207px within-page offset
and the target page flash.

## PDF zoom

The PDF reader shows a zoom control at its bottom-right: -, the current
percentage (click to reset to 100%), and +, stepping 10% within 50–300%.
Ctrl+wheel over the paper zooms in 10% steps. A zoom change rebuilds the page
wrappers after 120ms and restores the first page under the viewport together
with its offset, so the reading position survives. Text layers, region marks,
bookmark pages, the page counter, and find are rebuilt from the new scale;
`clampPdfZoom` (`pdfZoom.ts`（`../../frontend/src/lib/pdfZoom.ts`）) enforces the
range. The last zoom is remembered for the session, so switching documents and
returning keeps it.

Verified on `papers/ddpm.pdf` (11 regions, 8 marks rendered in the visible
layers): each page width grew from 376 to 451px at 120%, the region marks
survived the rebuild, clicking the percentage restored 100%, a synthetic
Ctrl+wheel set 110%, and finding "diffusion" reported `1 / 4` after zooming.
On the attention paper, 120% came back after switching to Markdown and back
(376px base width grew again).

## Exporting the alignment

复核 includes 复制对齐摘要: it builds a deterministic Markdown summary from the
loaded registry for the current document (`buildAlignmentMarkdown` in
`alignmentExport.ts`（`../../frontend/src/lib/alignmentExport.ts`）) and writes it to
the system clipboard through the `copy_text` command
(`tauri-plugin-clipboard-manager`). Every non-muted region appears with its
summary and quote; its non-muted links follow with path, line range, and role
label (实现/假设/验证/注意/参考), plus the link note and evidence paths. Regions without links are
marked 未绑定代码, and links without a region are listed under 未归入区域的关联.
Muted items are omitted, the order follows the registry's deterministic order,
and nothing is written to the project.

## Exporting to a file

导出摘要 builds the same Markdown with `buildAlignmentMarkdown` and opens the
native save dialog with a default name of `<document>·对齐摘要.md` and a
Markdown filter. The chosen path is written atomically (temporary file plus
rename, at most 5 MiB) and reported as `已导出对齐摘要：<path>`; cancelling
reports `已取消导出。`. The write path lives in
`write_export` in the Rust project service and is reached only
through that dialog; the path-taking `export_alignment_at` IPC command was
removed because it let the WebView write outside any dialog choice.

Verified in the real window: 导出摘要 opened a Save File dialog showing
`ddpm·对齐摘要.md` and the Markdown filter; Enter wrote a 2505-byte file
beginning `# 对齐摘要：theory/ddpm.md` and the drawer reported the path.
Escape cancelled the dialog with `已取消导出。`. The unit test
`writes_alignment_exports_and_rejects_missing_dirs`
(the Rust project service) covers a missing
directory and the size cap.

## File format

### Native SQLite and portability limits

The native desktop edits the project registry in [SQLite](../../crates/heron-store/src/workspace.rs). Incremental block and link edits validate individual records. Reopening a loaded workspace reads its SQLite rows, not `theory/links.yaml`. Neither operation serializes the registry or checks the aggregate limits below.

- **YAML exchange.** Import and export cap `theory/links.yaml` at 1 MiB. Strict [registry validation](../../crates/heron-domain/src/links.rs) allows up to 10,000 regions, 10,000 independent code blocks, 100,000 links and 10,000 evidence records. Imports can recover a subset with warnings and a skipped-record count. Export checks the whole registry and then the serialized size before replacing the file. A project within the record limits can still exceed the byte limit.
- **Research copy.** [`seed_research_copy`](../../crates/heron-store/src/workspace/research_copy.rs) loads the source registry and calls the same `LinksFile::validate` before copying its records to the new project key. It enforces the record limits but does not serialize that registry to YAML or apply the 1 MiB exchange limit to it. The [file snapshot limits](storage.md#local-research-snapshots) are separate.

A successful SQLite edit or reopen therefore does not establish that a registry is exportable or can seed a research copy. For example, adding a region to 10,000 existing regions crosses the validation boundary for both operations. This is a code-path constraint, not a measured export or copy result from the [drag benchmark](../migration/rust-gpui-sqlite.md#acceptance-gates).

### Legacy desktop and exchange format

On the legacy desktop, `theory/links.yaml` is the single registry. It is readable, diffable, and travels
with the project. Schema 2 introduced optional `evidence` entries. Schema 3
adds optional code selection columns. Schemas 1 and 2 load as schema 3 in memory.
Schema 1 files must not carry evidence. Opening a registry leaves it unchanged.
Ordinary writes keep schema 3 until a PDF rectangle or an explicit code block
needs schema 4. A schema 4 file remains at version 4 on subsequent saves.
Older builds cannot open the new format. On the first upgrade the desktop keeps
the exact prior bytes in `theory/.links.pre-v4-<hash prefix>.bak`. A conflicting
backup aborts the write. Keep the project and its backup together if older
clients must be able to open the earlier mappings. New mappings require a
reader that supports version 4.

### Drawing schema 4

- `regions[].theory.area` optionally associates a PDF region with a one-based
  page, a lowercase SHA-256 hex digest of the original bytes and integer
  `left`, `top`, `right`, `bottom` edges. Each axis spans 0 to 1,000,000 from
  the top-left corner of the page. A change in zoom or layout projects these
  coordinates into a new viewport. A different PDF digest cannot reuse them.
  A figure without text has empty quotes. The reader never inserts made-up text.
- The optional `code_blocks` list contains an ID, a color in 0–7 and an
  existing `code` anchor for each independently drawn block. A link embeds
  its anchor as before. A file path, inclusive lines, optional one-based
  columns with exclusive end and content hash identify the same endpoint.
  Multiple links can share it. The project index shows unpaired code blocks.
  The MCP mapping reader omits independent code blocks from search results.
- A link points to the paper region through `region_id`. Nesting uses
  `parent_id` for passages and range containment for code. The reader chooses
  the smallest enclosing block when selecting inside nested frames.
  The `legacy block editor`（`../../frontend/src/lib/blockMap.ts`） preserves both
  blocks when removing a wire. Attached evidence and notes block quick
  detachment there. **细分** projects a single-page quote into the detail
  view only. Saving a child leaves the parent quotation intact.
  Resizing updates the selected block's stored anchor through the same
  guarded save and undo path. A legacy line link can own its own code
  range. Update all references sharing the old code key in one transaction.
- Editing a card on a drawn block writes its existing region. Keep the
  same anchor, parent and link IDs. Rectangles with a nonempty summary get
  a page-margin pin from the measured area and the current PDF fingerprint.
  `Margin placement`（`../../frontend/src/lib/marginNotes.ts`） uses a local
  scan of the rendered page, avoids printed content and links, and reserves
  the inner margin for wires. A note that cannot fit goes into the footer.
  Clicking its text opens the editor directly. The overflow action opens
  the full card. `noteLayout.ts` constrains it inside the paper pane. The
  user's size and offset survive a temporary reduction in space. Changes in
  dock width trigger PDF reflow. Defer reflow while building the initial
  page list, and check the render generation after awaiting a page. Concurrent
  layouts previously duplicated the first page and lost the table of contents.
  Use the page with the greatest visible height for the current-page control.
  `Resize tests`（`../../frontend/src/components/__tests__/PdfReader.refresh.spec.ts`）
  and `desktop tests`（`../../tests/e2e/block-cards.mjs`） cover these transitions.
- `useBlockEditor` stages references while navigating. Before saving direct
  or grouped links, check the source against the on-disk content and any
  open draft. Existing pairings are read-only in the matrix. One registry
  save records the reviewed group and gives it one undo entry.
- `useReadingHistory` keeps the past 80 positions in the current session.
  A separate forward stack is discarded after a new jump. Each position
  includes the reader offset and paper identity, a Monaco view state,
  and the active region and link IDs. Entries are scoped to the project.
- Changing one end of a confirmed implementation link preserves its ID.
  Check the replacement source or the retained endpoint against disk first.
  Refuse duplicate pairs and protect notes and evidence. A detached code
  endpoint remains independently selectable. Edge grips use pointer deltas
  on one axis. The other two edges retain their measured coordinates.
- Resolve a precise identifier at whole-name boundaries. A unique horizontal
  move returns new UTF-16 columns for the editor. Keep the stored fields intact.
  Never rescue a duplicate literal match by normalizing Python spacing.
  Reject a draft on creation and resizing. The workspace file object mirrors
  the draft, so an equality check on that object alone cannot prove a save.
- The arrow in the active pair and the selected wire open the same local
  implementation review. The record belongs to one project root and link ID.
  It retains intent, completion and rationale when a new source check
  invalidates the review. Editing one implementation leaves sibling records
  alone. Verify the source again on confirmation. See [the static check](indexing.md#reviewing-a-single-implementation).
- Project symbol definitions are local to the project root and manuscript.
  `symbolUsage.ts` compares only the stored anchor texts and the snippets
  of known implementation links. It supports document, heading, subtree
  and implementation scopes. A single-variable match alone always needs
  confirmation. Conflicting meanings stop inheritance. Confirmation order
  determines attribution, even when jumping to an earlier page. No inference
  changes the mapping file, and a project switch clears the old preview.
- See [the interaction contract](../visual-system.md#blocks-and-wires) and
  `desktop verification`（`../../tests/e2e/block-connections.mjs`）.

### Schema 3 example

```yaml
schema: 3

regions:
  - id: reg_01J9...
    parent_id: null
    theory:
      path: theory/ddpm.md
      heading: ["4. 训练目标"]
      start:
        text: "DDPM 通常采用噪声预测"
        prefix: "4.2 训练目标"
        suffix: ""
        ordinal: 1
        hash: "sha256:..."
      end:
        text: "并在实践中能够取得良好的生成效果。"
        prefix: ""
        suffix: "4.3"
        ordinal: 1
        hash: "sha256:..."
    color: 2
    kind: objective
    label: "噪声预测损失"
    summary: "把 ELBO 化简为预测噪声的 MSE。"
    source: agent
    review: draft
    muted: false
    created_at: "2026-11-29T02:00:00+08:00"
    updated_at: "2026-11-29T02:00:00+08:00"

links:
  - id: lnk_01J9...
    region_id: reg_01J9...
    role: implements
    theory:
      path: theory/ddpm.md
      heading: ["4. 训练目标"]
      quote:
        text: "在实际训练中，通常采用噪声预测的均方误差作为损失函数"
        prefix: "上式表明"
        suffix: "其中"
        ordinal: 1
        hash: "sha256:..."
    code:
      path: code/ddpm.py
      symbol: "DDPM.p_losses"
      language: python
      start: 104
      end: 104
      start_column: 5
      end_column: 31
      snippet: "def p_losses(self, x0, t):"
      hash: "sha256:..."
    note: ""
    source: user
    review: confirmed
    muted: false
    created_at: "2026-11-29T02:05:00+08:00"
    updated_at: "2026-11-29T02:05:00+08:00"
```

evidence:
  - id: ev_01J9...
    link_id: lnk_01J9...
    region_id: null
    path: experiments/artifacts/loss.png
    note: ""
    created_at: "2026-11-30T03:00:00+08:00"

Fields:

- `evidence.link_id` / `evidence.region_id`: at least one target; both must
  exist in the same file. Deleting a link or region removes its evidence.
- `evidence.path`: project-relative path to an experiment artifact or output
  file; escapes are rejected.
- `id`: stable random identifier; never reused.
- `parent_id`: `null` or another region. Enforces nesting.
- `kind`: `assumption`, `definition`, `derivation`, `objective`, `algorithm`,
  `experiment`, `caveat`, or `other`.
- `source`: `user`, `agent`, or `import`.
- `review`: `draft` or `confirmed`. User-created items start confirmed; AI and
  imported items start draft.
- `muted`: a stale item the user chose to keep without review prompts.
- `role`: `implements`, `assumes`, `validates`, `caveat`, or `reference`.
  Defaults to `implements`.
- `region_id`: optional; a link can also attach directly to a selection outside
  any region.
- `heading`: nearest heading path, used as a disambiguation hint.
- `quote.prefix` / `quote.suffix`: short context used to resolve repeated text.
- `quote.ordinal`: which occurrence of the same text to use when context is not
  unique.
- `code.snippet`: bounded selected code text used to re-locate a moved range.
- `code.start_column` / `code.end_column`: a pair of optional 1-based UTF-16
  selection columns. The start column is inclusive. The end column is exclusive,
  with `end_column: 1` representing selection through the end of the stored
  last line after the editor selection stopped at column 1 of the following line.
  Both fields are absent on anchors without column data.
- All paths are project-relative and confined to the project root.

Ordering is deterministic: regions by theory path and start position; links by
theory path, heading order, code path, code start, and id. This keeps Git diffs
small.

## Resolution

Statuses are computed on every load and after a file change.

**Theory.** Render the document and search for the quote text within the heading
section. Use prefix/suffix and ordinal to disambiguate. The hash is a fast path,
not the primary identity. A unique match is `linked`; a changed quote is `stale`;
a missing document or an ambiguous match is `missing`.

**Regions.** Resolve `start` and `end` independently. A region is `linked` when
both boundaries resolve, `stale` when they no longer match, and `missing` when the
document is gone. Nesting is validated when writing and when boundaries move.

**Code.** The frontend resolves a code anchor against the file text
(`resolveCodeRange` in `codeAnchors.ts`（`../../frontend/src/lib/codeAnchors.ts`）).
`normalizeCodeSelection` stores selections ending at column 1 of the next
line as ending on the preceding line. The selected text retains any blank last
line before the boundary. The stored `end` equals `start + selected line count - 1`
before the snippet is bounded. Selections built without columns discard one
terminal line break before counting lines. The range is `exact` when its text
matches the snippet at the stored position. The comparison starts at
`start_column` and ends at `end_column`, with column 1 including the whole
final line.
Otherwise a unique snippet match elsewhere in the file yields `moved` and the
new start/end lines; an ambiguous or missing snippet is `stale`, never guessed.
Links without columns keep the whole-line comparison; when their unique snippet
match still lands on the stored lines, or on the line above a stored end that
counted the next line's column 1, they resolve as `exact` with the matched range
and are not rewritten.
Code marks, cursor following, theory scrolling, link jumps, and alignment exports
use the resolved range. Monaco applies marks after a same-file model refresh so
model edits cannot discard a moved decoration. A moved jump reports the old and new lines; exports label
the new range as moved. A stale anchor produces no mark or automatic jump, and
review offers code rebinding. `missing` means the file is absent from a complete
project tree; a failed read or an incomplete tree cannot establish absence and
is `unavailable`. Exports label unresolved stored ranges as historical, not
located. Symbol-level re-location through the index is still planned.

**Combining.** Both sides linked is `linked`; any side stale is `stale`; any side
missing is `missing`. The UI receives the state and reason per side, never a single
opaque flag.

**Review.** The reader lists associations for the current document whose theory
quote no longer resolves or whose code anchor is stale, missing, or unavailable. For links anchored to their region's start, the reader also checks the
end boundary. A link can show both issues at once. The drawer opens whenever the
document has any association and adds a 全部关联 section: every non-muted link
with its region label, code range, source (手动/AI/导入), a role select, a note
input, an evidence row, and an 打开 button. 加证据 lists files under
`experiments/`, `data/`, and `papers/` plus common artifact extensions; choosing
one stores an evidence entry for that link, and the chip's × removes it. Clicking a png/jpg/webp chip reads the image (20 MiB cap) and opens a preview modal; Escape or the backdrop closes it. Changing the role or the note rewrites only that
link's `role` or `note` (trimmed, at most 4,096 UTF-8 bytes in the registry) through the same
validated save path; the association chip title shows the role label, and the
note appears in the Markdown export.

Select the replacement text or code before opening `复核`. A theory rebind stores
fresh quote anchors. If the link uses its region's start anchor, the rebind moves
both region boundaries and updates links sharing that anchor in the same write.
A code rebind stores the selected path, range, snippet, and hash. Ignoring a link
keeps the record with `muted: true` and hides it from the reader's association
strip and review count. The review dialog lists ignored links and can restore
their reminders. Deletion requires confirmation and removes only the link.
Each operation uses the loaded registry hash. Saves also carry the project root
captured when the registry was loaded; a project switch rejects the write instead
of redirecting it to the new project. A code-menu write uses the registry hash
captured when that menu opened, so a newer save rejects the stale snapshot. If an
external edit prevents a save, the review dialog or footer reports it and offers
to reload the registry.

## Runtime path

1. Open a project and read `theory/links.yaml`. A missing file is an empty
   registry; an invalid or unsupported schema is an error, not a silent reset.
2. The frontend parses theory documents into headings, blocks, and rendered text;
   it resolves quote anchors against the rendered content.
3. The backend indexes project code and resolves symbols; the frontend receives
   the symbol table and code anchors.
4. The reading pane shows region boundaries, inline code chips, the code split,
   the region navigator, and the impact bar. Scrolling the theory follows the
   current region; manual interaction with the code pane pauses following.
5. Creating a region uses the current theory selection: the reader stores its
   first and last 60 characters as start/end anchors. Creating a link uses the
   current code selection and a selected region; the theory anchor is the region
   start, and the code anchor stores the selection's lines, columns, snippet, and
   hash. Manual creation is confirmed; AI suggestions will be drafts.

The manual slice writes both records through `save_links` with the hash loaded at
open time. A conflict, read-only failure, or invalid record leaves the modal
open and shows the backend error; the file is never overwritten silently.

## AI assistance

AI runs only when the user asks. The default scope is the current section; a whole
document is an explicit option.

- **Partition** (`AI 分区` in the document header) sends the document's rendered
  text, not the Markdown source, because anchors resolve against rendered text.
  It opens a scope submenu: 整篇文档 ignores any selection, while 仅当前选段
  scopes the request to the selection even below the auto minimum and is
  disabled with the real character count when the selection is shorter than
  `PARTITION_SELECTION_MIN` (200) or empty. The chosen scope is carried into the
  notice and the captured draft boundaries. The implicit auto path
  (`partitionSource`, modes `auto`, `document`, and `selection`) treats a
  selection of at least 200 characters as the passage scope and does not
  silently widen a shorter selection: it shows a notice asking the user to
  enlarge the selection, or to clear it and ask again for explicit
  whole-document partitioning. With no selection the scope is the whole
  document. The request supplies at most
  `MAX_PARTITION_DOCUMENT` (60000) characters, the prompt states when the text
  was truncated, and the draft footer names the accepted scope (`整篇文档`,
  `仅当前选段`, or `仅文档前 N 字符`). Structurally valid drafts remain
  visible even when their quotes fall outside the supplied text. Heron retains
  the document path and effective request boundaries with the drafts, resolves
  those boundaries again against the rendered document, and locates both quotes
  within that range. Each boundary must be unique within the range and the start
  must precede the end; a boundary repeated across the scope is resolved by the
  captured occurrence, and a missing occurrence requires review instead of
  falling back to another copy. When the selected text has identical copies,
  any subsequent rendered-document change requires review because the original
  copy can no longer be identified reliably. A selection whose range ends on the next
  element's boundary is clipped to the rendered document rather than discarded.
  Draft cards offer a location preview or explain why a
  draft needs review and cannot be adopted. Single and batch adoption use the
  same validation; batch adoption writes valid regions in one save and retains
  drafts needing review. The checks run after document changes and again before
  writing. Markdown and text-PDF documents use rendered-text anchors, and the
  preview uses the CSS Highlight API without changing formula layout. The reply
  contract is `{"regions":[{"quote","end_quote","kind","label","summary","confidence"}]}`;
  `parsePartitionDrafts` (`partitionDrafts.ts`（`../../frontend/src/lib/partitionDrafts.ts`）)
  drops entries with an unknown kind, a missing boundary, an empty label, or an
  oversized quote, deduplicates, and caps the list at 12.
- **Explain** (问原理 on the selection bar) sends the selected passage, fenced
  as data, and the selected region's code links (path, range, role label) to the
  agent. The prompt asks for a concise Chinese explanation, how the linked code
  implements it, and an explicit statement of uncertainty; it does not require
  JSON. The reply stays in the Coding Agent transcript; nothing is written to
  the project.
- **Find implementation** first recalls candidates from the project code index
  (symbol names, file paths, heading keywords, and text similarity), then asks the
  model to rank and explain only those candidates. The model returns paths,
  symbols, ranges, reasons, and confidence; it does not read or write files.
  The local candidate strip and the `问 AI` draft flow implement this today.

The assistant uses a separate read-only session of the user's configured coding
agent. It never writes the registry; Heron writes only after the user confirms.
If no agent is configured, existing draft actions are disabled with a clear
explanation; the selection comparison and handoff actions open Agent settings
instead of sending a request.

## Writing

- The write is atomic (temporary file plus rename) and happens under the project
  lock.
- Before writing, Heron re-reads the file and compares its hash with the loaded
  version. An external change is a conflict, not an overwrite.
- Unknown fields and a future schema are rejected with an error rather than
  silently discarded; an unsupported schema blocks writes with an upgrade message.
- The YAML writer produces canonical output. Hand-written comments may be
  reformatted; the registry is primarily edited through Heron.
- A read-only project keeps the file readable for associations but disables
  writing and shows the reason.

## Coverage and impact

A region counts as linked when it has at least one confirmed `linked`
association; child regions are counted separately. The 区域 button title reports `区域 N · 已绑定 X ·
未绑定 Y`, the region menu labels regions without links as 未绑定, and
下一个未绑定 cycles through the unbound regions in document order, selecting
each and scrolling the reader to its quote. Stale items are counted separately. Code coverage is counted
by symbol or range, not by every file line.

The document toolbar's 总览 opens a project-wide overview: one row per theory
document with its region and link counts, then its non-muted regions with link
and evidence counts (evidence on the region itself or on its links). Muted
regions and links are excluded. Documents come from the project tree, and
documents still referenced by regions or links are appended, so orphaned
content stays visible; a document without regions shows 尚无区域. Clicking a
document opens it, and clicking a region opens its document, scrolls to the
quote, and selects the region through the same pending-focus path global search
uses. Totals appear in the header.

The 代码 tab counts the project's files under `code_roots` (`code/` by default, configurable in `project.yaml`) plus any file referenced by a
link: each row shows its non-muted link count and distinct linked regions,
linked files first, and files without links stay listed as 未关联. Clicking a
file opens it in the source panel and jumps to the first linked line when the
file has links. The list renders at most 200 rows and notes the total when it
truncates.

Impact analysis lists direct neighbors only: a theory region shows its code
anchors, and a code range shows its theory regions. Transitive impact is a later
feature.

## Failure behavior

- Missing or invalid `theory/links.yaml`: the project still opens; associations
  are unavailable with an actionable error. Heron does not create the file until
  the user saves a link.
- Unsupported schema: refuse writes, keep the file intact, and explain the
  version mismatch.
- Ambiguous quote: mark `stale`, show the candidates, and require a user choice.
- Missing code file or symbol: mark the code side `missing`; the theory remains
  readable.
- Read-only project: associations are view-only.
- AI unavailable: manual regions and links still work.

## Verification

Implemented storage tests (`cargo test -p heron-domain`, `cargo test -p heron-desktop`):

- Schema round-trip, unsupported schema, invalid IDs, duplicate edges and IDs.
- Missing parents and parent cycles: strict validation rejects them; tolerant loading skips the chain and its dependent links with record diagnostics.
- Path confinement and quote/code limits.
- Atomic save, conflict detection, removed-file conflict, read-only project.
- Invalid YAML leaves the existing file untouched; symlinks cannot escape the
  project root.

Implemented quote tests (`npm test`, `frontend/tests/theory-anchors.test.mjs`):

- Exact selection with prefix/suffix, repeated text and occurrence disambiguation.
- Removed selection returns no range; hidden KaTeX MathML duplicates are skipped.
- SHA-256 hashing is deterministic over normalized text.

Real desktop checks (2026-11-29, isolated project):

- A stored region scrolled the reader to its `Training objective` quote and
  flashed the target paragraph.
- Selecting a paragraph and saving `建区域` appended a third region; selecting
  all of `code/ddpm.py` and clicking `关联代码` appended a second link.
- Restarting the app reloaded three regions and two links without an error; the
  association footer listed both code ranges.
- Clicking a code chip opened `code/ddpm.py` at line 1 in the source pane.
- Changing the theory phrase made the affected chip read `理论文字已变化`;
  clicking the region showed the stale notice.
- Renaming the code file made both chips read `代码文件缺失`; clicking one showed
  `关联代码不存在` and stayed in the theory pane.
- Editing the theory phrase outside Heron and clicking the region showed
  `区域文字已变化，暂时无法定位` and did not jump.
- Editing `theory/links.yaml` outside Heron and saving a region showed
  `theory/links.yaml changed outside Heron; reload before saving`; the existing
  file was unchanged.
- Making `theory/` read-only and saving showed the read-only error with the
  permission detail; the existing file was unchanged.
- The review queue showed both theory and code issues for the same link. Updating
  the theory selection saved both region boundaries and the link quote. Rebinding
  a renamed code file saved its new path and selected lines.
- Ignoring and restoring a link toggled its stored mute flag. Canceling deletion
  preserved the registry; confirming removed the link and kept its region.
- After an external YAML edit, saving from review failed without overwriting the
  file. Reloading from the dialog let the user retry and preserve the external edit.

Real Linux desktop checks (2026-11-30, isolated DDPM project):

- At 1440 and 960 CSS pixels, scrolling past an unlinked region centered
  Monaco on `code/ddpm.py` line 170 and kept focus in the reader.
- A region with only a muted link was skipped when the next region targeted
  another file. Monaco opened `code/tests/test_ddpm.py` at line 40.
- `AI 分区` on the DDPM document returned 9 drafts from live Codex; every quote
  matched the rendered text. Adopting all 9 with 全部采纳 wrote them in one
  save, produced 9 agent regions, and repainted the document.
- `AI 分区` on the 25-page DDPM arXiv PDF returned 10 drafts; every quote
  matched the PDF text layer, and adopting them wrote 10 agent regions that
  tint the PDF pages. One inspector read raced a slow repaint, so the last row
  briefly stayed visible while its region was already saved.
- With all 25 page text layers built and 11 regions present, a full mark
  re-apply took 3.2 s in the real window; adding one region took 0.3 s after
  the incremental path landed. The review chip stayed absent, so no link was
  reported stale once every page's text existed.
- On a project with 9 unbound regions, 全部找实现 proposed 8 candidates (1
  region had none); 全部采纳 wrote 8 links in one save, the code header showed
  `8 段关联`, and the footer chips showed the bound counts.
- After inserting three lines at the top of `code/ddpm.py` outside Heron,
  clicking a chip stored at L44–L51 showed `关联代码已移动：L44–L51 →
  L47–L52`, jumped to L47, and the relocated marks appeared over the new
  lines.
- Renaming a region through 编辑 updated the chip and `links.yaml`; 删除 with a
  one-link region asked for confirmation, then removed the region and the link
  together (9 → 8 regions, 8 → 7 links).
- Searching `余弦` in the global search listed the 余弦噪声调度 region with its
  document path; choosing it closed the dialog, selected the region chip, and
  scrolled the document to the noise-schedule passage.
- The 复核 drawer listed all 7 document links under 全部关联 with their source;
  changing one role to 验证 wrote `role: validates`, showed the update notice,
  and the chip title changed to `验证 · code/ddpm.py · L44–L51`.
- Selecting the 483-character Training objective section and clicking AI 分区
  returned 4 drafts with the notice `（仅当前选段）`, all quoting that section;
  the same request without a selection had returned 9–11 drafts across the
  paper. The live run also exposed that selections starting on an element
  boundary inside hidden math produced no anchor; `selectionBounds` now snaps
  missing endpoints to the nearest included text node.
- A fixture with two chapters containing the same 577-character paragraph, with
  the second chapter selected, produced one draft against `仅当前选段`; adopting
  it marked only the second chapter. The same run showed Chromium ending a
  triple-click range on the next element boundary, which the old
  `commonAncestorContainer` check rejected; `selectionBounds` now clips by
  container intersection. The short-selection notice still appeared for an
  81-character selection without sending a request.
- 复制对齐摘要 on the DDPM project reported success, and `wl-paste` read back a
  Markdown summary beginning `# 对齐摘要：theory/ddpm.md` with the region, quote,
  `code/ddpm.py L44–L51 · 实现` line, and its note.
- Editing the note input on a 全部关联 row showed 已更新关联备注 and stored
  `note: 手工备注：噪声预测损失` in `theory/links.yaml`.
- 加证据 on a link stored `experiments/README.md` under a new `evidence`
  entry, upgraded the file to `schema: 2`, and rendered a README.md chip; the ×
  removed the entry (`evidence: []`), and 复制对齐摘要 then contained
  `证据：experiments/README.md` once re-added.
- Clicking an attached `loss.png` chip opened the preview modal with a
  1800×1125 PNG decoded from `data:image/png;base64,…`; Escape closed it.
- On the DDPM project the 区域 title read `区域 8 · 已绑定 7 · 未绑定 1`; clicking
  下一个未绑定 selected 反向采样 and scrolled the reader to its quote.
- 总览 on the DDPM project reported `1 个文档 · 8 个区域 · 7 条关联 · 1 个未绑定`;
  the 复现范围 row showed `1 条关联 · 2 个证据`. Clicking 噪声预测目标 closed the
  dialog, scrolled the reader (scrollTop 509), and selected the quoted passage;
  Escape closed a reopened dialog. After adding `theory/notes.md`, the header
  read `2 个文档`, and clicking its row switched the reader to `theory/notes.md`.
- The 代码 tab reported `2 个代码文件 · 1 个已关联 · 1 个未关联`. Clicking
  `code/ddpm.py` (`7 条关联 · 7 个区域`) closed the dialog, opened the file, and
  the source header showed `L44`, the first linked line;
  `code/tests/test_ddpm.py` was listed as 未关联.
- Selecting the Training objective passage and clicking 问原理 sent the fenced
  quote to live Codex; the reply explained the noise-prediction objective,
  listed the meanings of the symbols, and marked the implementation as
  unverified because no code region was selected.

Still planned:

- Code resolution: symbol rename, moved symbol, added lines above a range,
  snippet re-location, removed file, ambiguous snippet.
- Review suggested locations from code symbol or snippet resolution.
- Full-text or semantic candidate search across passages without saved regions.

## Related

- [Workspace project](project.md) for the write lock and project ownership.
- [Indexing](indexing.md) for symbol and evidence-link behavior.
- `Agent`（`agent.md`） for the coding-agent session used by AI assistance.
- [Memory](memory.md) for the other cross-session context feature.
