import assert from "node:assert/strict";
import path from "node:path";

/**
 * Opens the bundled FlashAttention example in the real desktop window and
 * checks the paper, Chinese annotations, nested region and code navigation.
 */
export default async function flashAttentionExample({ page, setViewport, sleep, shot }) {
  const shots = process.env.HERON_E2E_SHOTS;
  const capture = (name) => shot(path.join(shots, name));
  page.setDefaultTimeout(30000);
  await setViewport(1600, 1000);
  await page.locator(".recent-row").first().click();
  await page.locator(".reading-desk").waitFor();
  if (!(await page.locator("#desk-library").isVisible())) await page.locator(".desk-toggle").click();
  await page.locator(".library-switch").waitFor();
  await page.locator(".index-document").filter({ hasText: "flash-attention.pdf" }).waitFor();

  const project = await page.locator(".project-switcher-name").innerText();
  assert.match(project, /FlashAttention/);
  const pdf = page.locator(".index-document").filter({ hasText: "flash-attention.pdf" }).first();
  await pdf.click();
  await page.locator(".pdf-reader").waitFor();
  await page.locator('.pdf-page[data-page="0"] .pdf-text span').first().waitFor({ timeout: 40000 });
  await sleep(600);

  const cards = await page.locator(".index-card").allInnerTexts();
  assert.equal(cards.length, 10, `expected 10 annotated regions, got ${cards.length}`);
  for (const label of [
    "IO-aware 分块注意力",
    "Online softmax",
    "反向重计算",
    "Kernel fusion",
    "Block-sparse",
  ]) {
    assert.ok(cards.some((card) => card.includes(label)), `missing card: ${label}`);
  }
  const children = await page.locator(".index-branch.is-child .index-card").allInnerTexts();
  assert.equal(children.length, 1);
  assert.match(children[0], /选择性重计算/);
  const defaultSource = await page.locator('.source-path-text[title^="code/"]').innerText();
  console.log("DEFAULT_SOURCE", defaultSource.trim());
  await capture("flash-paper.png");

  async function openCard(label) {
    const card = page.locator(".index-card").filter({ hasText: label }).first();
    await card.scrollIntoViewIfNeeded();
    await sleep(250);
    await card.click();
  }

  // Clicking a card should jump to the matching PDF region and code lines.
  await openCard("Online softmax");
  await page.locator(".source-path-text").filter({ hasText: "flash_attn_triton.py" }).waitFor();
  await page.waitForFunction(() => {
    const lines = [...document.querySelectorAll(".source-editor-root .view-line")];
    return lines.some((line) => /m_ij|acc_o_scale|qk = qk/.test(line.textContent ?? ""));
  });
  await page.waitForFunction(() => {
    const reader = document.querySelector(".pdf-reader");
    return reader instanceof HTMLElement && reader.scrollTop > 1600;
  }, undefined, { timeout: 15000 });
  await page.waitForFunction(() => {
    const sheet = document.querySelector('.pdf-page[data-page="4"]');
    return !!sheet && sheet.querySelectorAll(".pdf-text span").length > 0;
  }, undefined, { timeout: 15000 });
  await sleep(500);
  await capture("flash-online-softmax.png");

  await openCard("Tiling：分块与合并");
  await page.locator(".source-path-text").filter({ hasText: "flash_attn_triton.py" }).waitFor();
  await page.waitForFunction(() => {
    const lines = [...document.querySelectorAll(".source-editor-root .view-line")];
    return lines.some((line) => /BLOCK_N|start_n/.test(line.textContent ?? ""));
  });
  await page.waitForFunction(() => {
    const sheet = document.querySelector('.pdf-page[data-page="3"]');
    return !!sheet && sheet.querySelectorAll(".pdf-text span").length > 0;
  }, undefined, { timeout: 15000 });
  await sleep(400);
  await capture("flash-tiling-triton.png");

  // The card has a second implementation: open the Hopper pair explicitly.
  await page.locator(".index-target").filter({ hasText: "mainloop_fwd_sm90_tma_gmma_ws.hpp" }).click();
  await page.locator(".source-path-text").filter({ hasText: "mainloop_fwd_sm90_tma_gmma_ws.hpp" }).waitFor();
  await page.waitForFunction(() => {
    const lines = [...document.querySelectorAll(".source-editor-root .view-line")];
    return lines.some((line) => /kBlockM|kBlockN/.test(line.textContent ?? ""));
  });
  await sleep(500);
  await capture("flash-tiling.png");

  await page.locator(".index-branch.is-child .index-card").first().click();
  await page.locator(".source-path-text").filter({ hasText: "flash_attn_triton.py" }).waitFor();
  await page.waitForFunction(() => {
    const lines = [...document.querySelectorAll(".source-editor-root .view-line")];
    return lines.some((line) => /recompute p|lse_i\s*=/.test(line.textContent ?? ""));
  });
  await sleep(500);
  await capture("flash-recomputation.png");

  // Sticky notes can be placed freely over both the paper and code panes.
  const stickyButton = page.getByRole("button", { name: "便利贴", exact: true });
  const codeBox = await page.locator("#unified-code-pane .monaco-editor").boundingBox();
  assert.ok(codeBox);
  await stickyButton.click();
  await page.mouse.click(codeBox.x + codeBox.width * 0.55, codeBox.y + codeBox.height * 0.35);
  const freeCode = page.locator('.sticky-content[data-pane="code"] .sticky-note.free-sticky').last();
  await freeCode.locator("textarea").fill("代码区便利贴");
  await freeCode.locator(".sticky-edit-actions button").first().click();
  await page.locator('.sticky-content[data-pane="code"] .sticky-note.free-sticky')
    .filter({ hasText: "代码区便利贴" }).waitFor();
  const paperBox = await page.locator(".pdf-reader").boundingBox();
  assert.ok(paperBox);
  await stickyButton.click();
  await page.mouse.click(paperBox.x + paperBox.width * 0.45, paperBox.y + paperBox.height * 0.45);
  const freePaper = page.locator('.sticky-content[data-pane="paper"] .sticky-note.free-sticky').last();
  await freePaper.locator("textarea").fill("论文区便利贴");
  await freePaper.locator(".sticky-edit-actions button").first().click();
  await page.locator('.sticky-content[data-pane="paper"] .sticky-note.free-sticky')
    .filter({ hasText: "论文区便利贴" }).waitFor();
  await capture("flash-sticky-notes.png");

  // Open the code tree and verify the real repository size and nested folders.
  await page.getByRole("button", { name: "全部文件", exact: true }).click();
  await page.locator(".deep-tree").waitFor();
  await page.locator('.deep-row[data-path="code"]').waitFor();
  const search = page.locator('input[aria-label="搜索全部文件"]');
  await search.fill("flash_blocksparse_attn_interface");
  const hit = page.locator(".deep-search-hit").filter({ hasText: "flash_blocksparse_attn_interface.py" });
  await hit.waitFor();
  const scanSummary = await page.locator(".deep-search-end").innerText();
  const scanned = Number(/(\d+)/.exec(scanSummary)?.[1] ?? 0);
  assert.ok(scanned > 900, `expected a complex repository, scanned ${scanned} files`);
  const countTitle = await page.locator(".explorer-count").getAttribute("title");
  const footer = await page.locator(".deep-foot").innerText();
  await capture("flash-files.png");

  console.log("FLASH_ATTENTION_EXAMPLE", JSON.stringify({
    project: project.trim(),
    cards: cards.length,
    child: children.length,
    countTitle,
    scanned,
    footer: footer.trim(),
    defaultSource: defaultSource.trim(),
    stickies: await page.locator(".sticky-note.free-sticky").count(),
  }));
}
