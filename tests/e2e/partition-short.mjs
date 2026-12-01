import assert from "node:assert/strict";

export default async function ({ page, shot }) {
  await page.waitForFunction(
    () => document.querySelector(".start-screen .recent-row") || document.querySelector(".workspace-dock"),
    null,
    { timeout: 30000 },
  );
  const recent = page.locator(".start-screen .recent-row").first();
  if (await recent.isVisible().catch(() => false)) {
    await recent.click();
  }
  await page.waitForSelector(".doc-markdown p", { timeout: 30000 });
  const paragraph = page.locator(".doc-markdown p").first();
  await paragraph.click({ clickCount: 3 });
  await page.waitForTimeout(300);
  const selected = await page.evaluate(() => window.getSelection()?.toString() ?? "");
  assert.ok(selected.length > 0, "triple click did not select the paragraph");

  await page.locator(".doc-tool", { hasText: "更多" }).click();
  const before = await page.locator(".agent-message").count();
  await page.getByRole("menuitem", { name: "AI 分区" }).click();
  await page.waitForFunction(
    () => document.body.innerText.includes("当前选区只有"),
    null,
    { timeout: 15000 },
  );
  const notice = await page.evaluate(() => document.body.innerText);
  assert.match(notice, /当前选区只有 \d+ 字/);
  assert.match(notice, /清除选区后明确对整篇文档分区/);
  const agentMessages = await page.locator(".agent-message").count();
  assert.equal(agentMessages, before, "short selection must not send a partition request");
  await shot("partition-short-960.png", 960, 900);
}
