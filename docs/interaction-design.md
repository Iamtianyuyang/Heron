# Connecting a paper to code

> 注：本文中部分路径指向 2026-12-25 已删除的 legacy 目录（frontend/、src-tauri/、tests/、tmp/），仅作历史记录，已改为路径文本。

A reader should be able to see which expression a function implements and change that relationship with one hand. Keep the paper and the editor in place. Show selection, confirmation and error feedback at the point of action.

## Interaction review

| Before | After | Why |
| --- | --- | --- |
| The launcher explained the workflow in text. | Practice with the forward diffusion formula and two actual lines of `ddpm.py`. | The first drag works before opening a project. It cannot change any research data. |
| A passage row hid secondary implementations behind a count. | The active passage opens a branch with function names, line numbers and file qualifiers where needed. | A single choice jumps to a different implementation. Page marks show where annotations already exist. |
| A fan of curves could start away from its visible dot. | Each paper block has a shared port. Adjacent children get their own ports. | The dot identifies the actual drag target. The projection, pointer and visual end agree. |
| A reader had to change tools before inspecting a curve. | Select its crossing in the gutter. Horizontal drag still resizes the panes. | Reading keeps native selection in the document and code. Only explicit actions write the registry. |
| All connections competed with the currently inspected one. | Preserve colored fills and highlight one route. A pointer selection can send one short stroke along the active path. | The stable outline and text carry the same information with motion disabled. |

## Dependency decision

The frontend uses `motion@15.0.2` for a completed connection and `konva@10.14.0` for direct manipulation. Import [the mini animate entry](https://motion.dev/docs/animate) from `motion/mini` in `deskMotion.ts`（`../frontend/src/lib/deskMotion.ts`）. Use CSS transitions for the two-state switch and a small change of port size. A block connection animates one [SVG path](https://motion.dev/docs/svg-animation). A parameter uses a local CSS cue on the number and the exact occurrence. The workspace owns drag capture, hit testing, geometry and data persistence.

These projects are references. Each link goes to the part inspected for this design.

| Source | Design applied in Heron | Installation decision |
| --- | --- | --- |
| [Affect UI](https://github.com/flohoeller/affectui/blob/main/components/tree-view.tsx) | The tree separates keyboard focus, selection and expansion. Keep the file tree independent of the active paper. In the paper index, Left returns to the parent and Right reveals its implementations. The view switch keeps one indicator. | The existing Vue navigation owns selection and focus. The reference uses React. |
| [Motion](https://github.com/motiondivision/motion/blob/main/packages/motion-dom/src/frameloop/batcher.ts) | The frame loop separates reads and rendering. Use the mini animate entry for one disposable SVG path. Schedule geometry reads in the existing workspace frame. | Installed in the frontend only. No React components or application-wide animation provider. |
| [Anime.js](https://github.com/juliangarnier/anime/blob/master/src/svg/drawable.js) | Normalize the traveled distance along a curve. Give the overlay a path length of 1 so long and short routes take the same time. | Native SVG dash offset and one animator cover this effect. |
| [Remotion skills](https://github.com/remotion-dev/skills/blob/main/skills/remotion-best-practices/SKILL.md) | Plan a repeatable sequence for demonstrations. Capture opening the paper, drawing each end, previewing a match, connecting it, then returning to reading. | A video production workflow belongs outside the application. No agent settings changed. |
| [Lottie Web](https://github.com/airbnb/lottie-web/blob/master/player/js/animation/AnimationItem.js) | Treat playback as interruptible. Switching target or leaving the window removes the transient cue. | The curve depends on live document geometry. There is no authored animation file to play. |
| [Manim](https://github.com/ManimCommunity/manim/blob/main/manim/animation/transform_matching_parts.py) | Match by stable identity. A selected wire retains its identity across layout changes and during reconnection, even when the endpoint text is identical. | No Python renderer is needed to select or match a region. |
| [Motion Canvas](https://github.com/motion-canvas/motion-canvas/blob/main/packages/2d/src/lib/components/Line.ts) | Use one curve definition for the visible path, feedback and hit testing. Keep coordinates in the workspace frame. | A separate scene renderer would duplicate the viewport and clipping model. |
| [Konva](https://github.com/konvajs/konva/blob/master/src/shapes/Transformer.ts) | Use square grips for resizing and round ports for connecting blocks. Use the same geometry to preview and commit a drop. | `BlockGesture`（`../frontend/src/components/BlockGesture.vue`） loads `Konva Core`（`../frontend/src/lib/gestureCanvas.ts`） during a drag. One [non-listening layer](https://konvajs.org/docs/performance/Listening_False.html) draws the guides. Drop, cancellation and unmount release the stage. PDF text, Monaco and keyboard controls retain input. |
| [Two.js](https://github.com/jonobr1/two.js/blob/dev/src/path.js) | Preserve geometric path data while the foreground changes. A shared source has one port, with an independent path per link. | The current DOM and SVG already retain all paths on screen. |
| [gifenc](https://github.com/mattdesl/gifenc/blob/main/src/index.js) | A recorded demo needs frames and a palette. Generate a preview outside the desktop process. | Reconsider as a development tool if in-app export becomes a supported workflow. |
| [Shifty](https://github.com/jeremyckahn/shifty/blob/main/src/tweenable.ts) | Give each animation one clear start and one cleanup path. A later action cancels earlier work. | The selected runtime already provides completion and cancellation. |
| [Lume](https://github.com/lume/lume/blob/main/src/core/Element3D.ts) | Keep child coordinates relative to their containing surface. Account for borders and preserve the mapping to the paper and editor when resizing. | No 3D or custom scene graph is required. |
| [TweenJS](https://github.com/CreateJS/TweenJS/blob/master/src/tweenjs/Tween.js) | Use a short explicit sequence for state changes. Confirm the write, render the new link and only then trace the route. | Do not make a document action wait on a tween or timeline. |

## Startup

The fixed equation in `FirstWire`（`../frontend/src/components/FirstWire.vue`） uses [native MathML with a TeX annotation](https://developer.mozilla.org/en-US/docs/Web/MathML/Reference/Element/semantics). Its source and both Python rows are checked against the bundled project. Keep document renderers on the document path. Compare entry asset sizes with the same Vite build and inspect the formula at the narrowest supported width.

Load `the source editor`（`../frontend/src/components/SourceEditor.vue`） only on demand. One pending jump belongs to a project, file and line. A later choice supersedes it. Consume it once, after the intended model becomes available. Before restoring an exact variable selection, compare its characters with the loaded source. Recompute connector geometry on editor mount and keep this signal separate from a user's scroll. A four-line file should show its link on the first paint with measured coordinates.

## Choosing two blocks

Use **开始关联** on a selected rectangle when it is useful to inspect both ends first. The next click or rectangle on the opposite side opens `a single comparison`（`../frontend/src/components/BlockPairPreview.vue`）. Keep the origin when switching files, scrolling or reselecting the destination. Changing the source must not silently move the reader to the first occurrence in that file. A new rectangle is saved as an independent block. The link is committed only after the source has been checked again and the user chooses **确认连线**.

When the PDF has an area and a matching digest, render the selected rectangle from the page. Fall back to the anchored quotation, keeping non-text areas identifiable by their page and label. The code pane uses the same read-only editor and original line numbers as implementation comparisons. Keep drag-to-connect and two-click wire mode immediate. Ctrl adds items to the existing multi-selection matrix.

## Adjusting an existing selection

Hover a block, right-click its port or press Shift+F10 on the port to open `block actions`（`../frontend/src/components/BlockActions.vue`）. Count every unmuted target across files, including references to the same code anchor. List the exact destinations when a choice is needed. Keep both endpoints on detach. Ask before transferring attached notes and evidence to the paper and preserve the original connection if the resulting note would exceed its limit.

Drag **移动** for the entire block. For nested PDF regions translate every descendant in page units, recapture each quotation and update the links together. Escape during the gesture leaves the registry unchanged. Select the frame in **框选**. Drag a square or an edge grip. An uncut PDF area starts at its stored page coordinates. A single-page text quotation gains page coordinates on the first successful resize. Keep the opposite edge fixed, clamp to the enclosing rectangle and stop before crossing a child. The editor previews the selected columns and visual rows. A vertical stroke or Shift selects whole lines. Apply a shared code range to every reference in one undo step, including older links that own the only copy of the range. Keep the document and source bytes unchanged.

In **连线**, drag an existing curve into either pane to replace the endpoint in that pane. The preview identifies the destination. A direct port or block hit wins before the small outside tolerance. Escape, a missed drop, a duplicate, conflicting project data or an unsaved source leaves the existing pair intact.

Choose **绑定参数** on a PDF block to start in the magnifier, or **配对变量** on a selected inner mark to use the whole mark. A new symbol remains provisional until a valid code choice completes the pair. Point to a variable and click it, or drag a single-line expression. Resolve the exact occurrence using Monaco. The selected code anchor and link share one save. Pair identifiers are derived from the current ordered links. Place identifiers next to the actual occurrence using the rendered text and PDF ink. Where print leaves no gap, use the vertical gutter lane clear of nearby ports. Keep a selected subscript visible under the pointer with a transparent center and grips outside the glyph. Use **解除配对** from a number badge to keep both endpoints.

## Selection and timing

1. The reading workspace lays out the real PDF and code. `Connector geometry`（`../frontend/src/lib/connectorGeometry.ts`） supplies one path per visible block link. A resolved sub-line selection gets paired underlines and matching numbers. The foreground cue and both selection surfaces reuse that exact path string.
2. In reading mode the 14 px invisible stroke clips to the 24 px gutter. Selection never covers text. A horizontal movement of 4 px begins resizing. A tap or Enter opens the existing actions. Escape returns to reading. Hidden, stale or historical comparison paths do not gain a new editing surface.
3. Drawing and connecting have immediate feedback. Keep the source port, target color and final connector visible while the pointer moves. A missed drop changes no document. During replacement, only the selected endpoint changes.
4. `WireTrace`（`../frontend/src/components/WireTrace.vue`） starts only after the requested link is active and visible. Its 210 ms foreground pass follows the gesture direction, then disappears. Abandon a delayed request after 650 ms. A new pointer action, key, wheel, resize, blur or preference change cancels it. There is no queue.
5. Keyboard navigation, restored sessions and background changes must never trigger a traveling stroke. If the platform asks for reduced motion or lacks native animation support, skip it. Removing the foreground must leave connector geometry, focus, navigation and saving unchanged.
6. `Parameter feedback`（`../frontend/src/composables/useParameterCue.ts`） waits for the matching visible occurrence. Only the inner chip moves, so the pointer keeps its target. The halo ignores pointer events. A deliberate hover can cue a visible partner but cannot scroll a pane. A pointer jump to a hidden partner waits for layout. Match by code anchor and paper region to avoid lighting another symbol with a similar spelling.

## Regression checks

Run each development scenario through `tests/e2e/run-desktop.ps1` with an isolated identifier and the DDPM fixture. Use one run at a time. Inspect the screenshots as well as the assertions.

| Scenario | What to inspect |
| --- | --- |
| `First connection`（`../tests/e2e/research-first-wire.mjs`） | Drag both ways and try a mismatch. Keyboard, Escape and reset leave existing projects untouched. Open the bundled example explicitly. |
| `Delayed editor`（`../tests/e2e/research-first-jump.mjs`） | Open the PDF by itself. Change files while the editor module is delayed. Check exact lines, input focus, cancellation, 18 results, narrow width and the original files. |
| `Confirm a pair`（`../tests/e2e/block-guided.mjs`） | Switch sources mid-selection. Check the original page crop, exact code and disk-change warning. Try a reverse link with the keyboard and undo a single connection. |
| `External source`（`../tests/e2e/research-folders.mjs`） | Choose a read-only folder. Distinguish same-named files, review local changes and revoke access. Reattach the original folder and inspect a stale link. |
| `Paper index`（`../tests/e2e/research-interaction.mjs`） | Choose each branch, fold it, return with arrows, filter by line and switch to files and back. |
| `Direct selection`（`../tests/e2e/research-rail.mjs`） | Hit the visible wire with the mouse and keyboard. Resize from the same point. Check that the target stays inside the rail. |
| `Touch input`（`../tests/e2e/research-touch.mjs`） | Exercise the practice, nested boxes, cancellation, connection and undo using WebView touch input. Check physical screens and pens separately. |
| `Native feedback`（`../tests/e2e/research-motion.mjs`） | Sample active frames. Check the port centers, rapid switches, keyboard navigation and live reduced-motion changes. |
| `Existing rectangles`（`../tests/e2e/block-existing.mjs`） | Resize an imported quotation and its code range, cancel and undo. Verify saved annotations, the other links and both originals. |
| `Variable pairs`（`../tests/e2e/block-detail.mjs`） | Pair the subscript T with num_timesteps. Verify the numbered underlines, shared highlighting, curve clearance, column resizing, soft wraps, two-way navigation, Escape and one-step undo. |
| `Page notes`（`../tests/e2e/block-cards.mjs`） and `responsive placement`（`../tests/e2e/block-note-fit.mjs`） | Read the note with no click. Verify the page pixels under it are blank and one click focuses the body editor. Check the footer at 960px, restore the margin at 2560px and scroll. |
| `Nested blocks`（`../tests/e2e/block-connections.mjs`） | Draw and resize a child, connect, change either end, detach and undo. Check the paper and source bytes after each sequence. |
| `Fractional scaling`（`../tests/e2e/block-scaling.mjs`） | Draw, connect and reselect a nested region on a scaled display. Inspect the visible ports and saved coordinates while moving the same view between simulated display scales. |
| `Dense layouts`（`../tests/e2e/research-pair-focus.mjs`） | Check both large screens and narrow windows, including simulated 200% scaling. |
| `Many links`（`../tests/e2e/research-navigation.mjs`） | Switch papers and use the index to find one of 65 links. Check computed visibility, hover another connection and leave it without moving the reader. |
| `Card markers`（`../tests/e2e/block-cards.mjs`） | Hover, tab, open and close a note without scrolling. Navigate to a distant PDF citation, activate it, return and check both sides of the split. |
| `Long notes`（`../tests/e2e/block-long-notes.mjs`） | Paste beyond the byte limit, correct, save, scroll to the end and move from floating to margin to bottom. Reopen and check every character. |
| `Last comparison`（`../tests/e2e/research-last-view.mjs`） | Select a variable inside the second implementation. Reopen and reload. Check the selection and exact page offset, then change to the other function and repeat. |

See the [visual standard](visual-system.md) for dimensions and the [research desk](research-desk.md) for the complete reading workflow.
