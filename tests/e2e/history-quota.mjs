import assert from "node:assert/strict";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(shots, "HERON_E2E_SHOTS is required");
  mkdirSync(shots, { recursive: true });
  const config = JSON.parse(readFileSync(path.join(process.env.HERON_DATA_DIR, "config.json"), "utf8"));
  const root = config.recent_projects[0].root;
  const historyKey = `heron.agent.history.v1:${root}`;

  await page.waitForFunction(
    () => document.querySelector(".start-screen .recent-row") || document.querySelector(".workspace-dock"),
    null,
    { timeout: 30000 },
  );
  if (await page.locator(".start-screen").isVisible()) {
    await page.locator(".start-screen .recent-row").filter({ hasText: root }).click();
  }
  await page.locator(".unified-workspace").waitFor({ timeout: 30000 });
  const panel = page.locator(".agent-panel");
  const toggle = page.getByRole("button", { name: "显示或隐藏 Coding Agent" });
  if (!(await panel.isVisible())) await toggle.click();
  await panel.waitFor({ timeout: 30000 });
  const prompt = panel.locator(".agent-prompt-textarea");
  const warning = panel.locator(".agent-history-warning");
  const connected = panel.locator(".agent-status").filter({ hasText: /已连接|已配置/ });
  const sizes = [[1440, 900], [960, 640]];
  const results = [];

  for (const [width, height] of sizes) {
    await setViewport(width, height);
    if (!(await panel.isVisible())) await toggle.click();
    await panel.waitFor({ timeout: 30000 });
    const before = await page.evaluate((key) => localStorage.getItem(key), historyKey);
    const fill = await page.evaluate(() => {
      for (const key of Object.keys(localStorage)) {
        if (key.startsWith("batch3-quota-fill-")) localStorage.removeItem(key);
      }
      const sizes = [262144, 131072, 65536, 32768, 8192, 2048, 512, 64, 8, 1];
      let count = 0;
      let bytes = 0;
      let lastError = { name: "none", message: "fill did not reach quota" };
      for (const size of sizes) {
        while (true) {
          try {
            localStorage.setItem(`batch3-quota-fill-${count}`, "x".repeat(size));
            count += 1;
            bytes += size;
          } catch (error) {
            lastError = {
              name: error?.name ?? "Error",
              message: error?.message ?? String(error),
            };
            break;
          }
        }
      }
      return { ...lastError, count, bytes };
    });
    assert.match(fill.name, /QuotaExceededError/);

    await prompt.fill(`Reply with exactly QUOTA-ONE-${width}.`);
    await prompt.press("Enter");
    await warning.waitFor({ timeout: 180000 });
    const warningText = (await warning.innerText()).trim();
    assert.match(warningText, /保存失败/);
    assert.match(warningText, /quota|Quota/i);
    const during = await page.evaluate((key) => localStorage.getItem(key), historyKey);
    assert.equal(during, before, "the prior saved history stays intact");
    const conversationUsable = await panel.locator(".agent-message").count();
    assert.ok(conversationUsable > 0, "the current conversation remains visible");
    await shot(`${shots}/history-quota-${width}.png`);

    const removed = await page.evaluate(() => {
      const keys = Object.keys(localStorage).filter((key) => key.startsWith("batch3-quota-fill-"));
      for (const key of keys) localStorage.removeItem(key);
      return keys.length;
    });
    assert.ok(removed > 0);

    await prompt.fill(`Reply with exactly QUOTA-TWO-${width}.`);
    await prompt.press("Enter");
    await warning.waitFor({ state: "hidden", timeout: 180000 });
    await page.waitForFunction(
      ({ key, before }) => localStorage.getItem(key) !== before,
      { key: historyKey, before },
      { timeout: 30000 },
    );
    const after = await page.evaluate((key) => localStorage.getItem(key), historyKey);
    assert.ok(after && after.length <= 200000);
    await connected.first().waitFor({ timeout: 4000 }).catch(() => {});
    results.push({ width, height, fill, warningText, beforeLength: before?.length ?? 0, duringLength: during?.length ?? 0, afterLength: after.length, fillerKeysRemoved: removed });
    await shot(`${shots}/history-quota-recovered-${width}.png`);
  }

  writeFileSync(path.join(shots, "history-quota.json"), JSON.stringify({
    commit: process.env.HERON_E2E_COMMIT ?? null,
    root,
    historyKey,
    sizes,
    results,
  }, null, 2));
  console.log("agent-history-quota: real quota exhaustion warns, preserves the prior value, and recovers after freeing space at both sizes");
}
