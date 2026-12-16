/**
 * Opens the FlashAttention example for a live demo window.
 * Run with `run-desktop.ps1 -Scenario tests/e2e/flash-attention-demo.mjs -KeepApp`.
 */
export default async function flashAttentionDemo({ page, setViewport, sleep }) {
  page.setDefaultTimeout(30000);
  await setViewport(1600, 1000);
  await page.locator(".recent-row").first().click();
  await page.locator(".reading-desk").waitFor();
  if (!(await page.locator("#desk-library").isVisible())) await page.locator(".desk-toggle").click();
  await page.locator("#desk-library").waitFor();
  await page.locator(".index-document").filter({ hasText: "flash-attention.pdf" }).first().click();
  await page.locator(".pdf-reader").waitFor();
  await page.locator('.pdf-page[data-page="0"] .pdf-text span').first().waitFor({ timeout: 40000 });
  const hint = page.getByRole("button", { name: "关闭分栏使用提示" });
  if ((await hint.count()) && (await hint.isVisible())) await hint.click();
  await sleep(500);
  const io = page.locator(".index-card").filter({ hasText: "IO-aware 分块注意力" }).first();
  const box = await io.boundingBox();
  if (box) await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await page.locator(".source-path-text").filter({ hasText: "flash_attn_triton.py" }).waitFor();
  await page.waitForFunction(() => {
    const lines = [...document.querySelectorAll(".source-editor-root .view-line")];
    return lines.some((line) => /blk|lse_i|m_i/.test(line.textContent ?? ""));
  });
  await sleep(700);
  if (await page.locator("#desk-library").isVisible()) {
    await page.locator(".desk-toggle").click();
    await sleep(350);
  }
  console.log("DEMO_READY", JSON.stringify({
    project: (await page.locator(".project-switcher-name").innerText()).trim(),
    source: (await page.locator('.source-path-text[title^="code/"]').innerText()).trim(),
    cards: await page.locator(".index-card").count(),
  }));
}
