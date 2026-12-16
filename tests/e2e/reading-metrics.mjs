import assert from "node:assert/strict";

// Check computed geometry in WebView2, including cascade and native scrollbar effects.
export async function checkReadingMetrics(page) {
  const result = await page.evaluate(() => {
    const rect = selector => document.querySelector(selector).getBoundingClientRect();
    const paper = rect("#unified-theory-pane .panel-head");
    const source = rect("#unified-code-pane .panel-head");
    const visible = selector => [...document.querySelectorAll(selector)].filter(e => e.clientWidth);
    const hits = visible(".unified-edge-hint, .note-pin, .panel-head .doc-tool, .file-tab-close, .pdf-zoom button, .block-tools button");
    const documentLeft = rect("#unified-theory-pane .doc-markdown, #unified-theory-pane .pdf-reader").left;
    const tabs = visible(".panel-head .file-tabs .is-active");
    return {
      viewport: [innerWidth, innerHeight],
      app: rect(".app-bar").height, pair: rect(".block-strip").height,
      navigation: getComputedStyle(document.querySelector(".desk-library")).colorScheme,
      headers: [paper.height, source.height], offset: Math.abs(paper.bottom - source.bottom),
      widths: [paper.width, source.left - paper.right, source.width],
      unused: Math.abs(rect(".unified-panes").right - source.right),
      overflow: document.documentElement.scrollWidth - innerWidth,
      pinOverlap: visible(".note-pin").some(e => e.getBoundingClientRect().right > documentLeft),
      floatingZoom: visible(".pdf-zoom").some(e => !e.closest(".doc-footer")),
      small: hits.filter(e => {
        const r = e.getBoundingClientRect();
        return r.width < 24 || r.height < 24;
      }).map(e => e.className),
      outside: visible(".unified-edge-hint").filter(e => {
        const r = e.getBoundingClientRect();
        return r.left < paper.right - 1 || r.right > source.left + 1;
      }).length,
      clipped: tabs.filter(e => {
        const r = e.getBoundingClientRect(), strip = e.closest(".file-tabs").getBoundingClientRect();
        return r.left < strip.left - 1 || r.right > strip.right + 1;
      }).length,
    };
  });
  console.log("Reading layout", JSON.stringify(result));
  const [, height] = result.viewport;
  const [app, pair, pane] = height <= 740 ? [42, 38, 32] : [46, 42, 34];
  assert.equal(result.app, app);
  assert.equal(result.pair, pair);
  assert.equal(result.navigation, "light");
  assert.deepEqual(result.headers, [pane, pane]);
  assert.equal(result.offset, 0);
  assert.ok(result.widths[0] >= 391 && result.widths[2] >= 479);
  assert.equal(result.widths[1], 24);
  assert.ok(result.unused < 1, "the grid must fill the reading area");
  assert.equal(result.overflow, 0);
  assert.equal(result.pinOverlap, false);
  assert.equal(result.floatingZoom, false);
  assert.deepEqual(result.small, []);
  assert.equal(result.outside, 0);
  assert.equal(result.clipped, 0);
}
