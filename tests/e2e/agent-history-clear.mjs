import assert from "node:assert/strict";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

export default async function run({ page, setViewport, shot, getEvents }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  const dataDir = process.env.HERON_DATA_DIR;
  assert.ok(shots && dataDir);
  mkdirSync(shots, { recursive: true });
  const config = JSON.parse(readFileSync(path.join(dataDir, "config.json"), "utf8"));
  const root = config.recent_projects[0].root;
  const backupKey = `heron.agent.history.backup.v1:${root}`;
  const evidence = { runningBlocked: false, cancelUnchanged: false, confirmedCleared: false, reloadEmpty: false, corruptWarning: false, corruptBackup: false, copyRecovery: false, quotaWarning: false, trimWarning: false };
  const sizes = [[1440, 900], [960, 640]];

  async function openAgent(width, height) {
    await setViewport(width, height);
    await page.waitForFunction(
      () => document.querySelector(".start-screen .recent-row") || document.querySelector(".workspace-dock"),
      null, { timeout: 30000 },
    );
    if (await page.locator(".start-screen").isVisible()) {
      await page.locator(".start-screen .recent-row").filter({ hasText: root }).click();
    }
    await page.locator(".unified-workspace").waitFor({ timeout: 30000 });
    const panel = page.locator(".agent-panel");
    const toggle = page.getByRole("button", { name: "显示或隐藏 Coding Agent" });
    if (!(await panel.isVisible())) await toggle.click();
    await panel.waitFor({ timeout: 30000 });
    return panel;
  }

  const storage = (key) => page.evaluate((k) => localStorage.getItem(k), key);
  const setStorage = (key, value) => page.evaluate(([k, v]) => localStorage.setItem(k, v), [key, value]);
  const findHistoryKey = () => page.evaluate((root) => {
    const prefix = "heron.agent.history";
    return Object.keys(localStorage).find((k) => k.endsWith(root) && !k.startsWith(prefix + ".backup"));
  }, root);

  // #45: clearing during an active reply is blocked.
  let panel = await openAgent(...sizes[0]);
  const prompt = panel.locator(".agent-prompt-textarea");
  await prompt.fill("wait for cancel");
  await panel.getByRole("button", { name: "发送消息" }).click();
  await panel.getByRole("button", { name: "停止" }).waitFor({ timeout: 30000 });
  const clear = panel.getByRole("button", { name: "清空对话" });
  assert.equal(await clear.isDisabled(), true, "clear must be disabled during a reply");
  assert.match(await clear.getAttribute("title"), /请先停止/);
  evidence.runningBlocked = true;
  await panel.getByRole("button", { name: "停止" }).click();
  await page.waitForFunction(() => {
    const clear = document.querySelector('.agent-panel button[aria-label="清空对话"]');
    return clear && !clear.disabled;
  }, null, { timeout: 60000 });
  await page.waitForTimeout(500);
  await shot(`${shots}/agent-clear-running-blocked-1440.png`);

  // Seed a known history, then cancel the confirmation.
  const key = await findHistoryKey();
  assert.ok(key, "history key not found");
  const seeded = JSON.stringify([{ id: 1, role: "user", text: "kept history", blocks: [{ type: "text", text: "kept history" }] }]);
  await setStorage(key, seeded);
  await page.reload();
  panel = await openAgent(...sizes[0]);
  await clear.click();
  await panel.locator(".agent-clear-confirm").waitFor({ timeout: 10000 });
  await panel.locator(".agent-clear-cancel").click();
  assert.equal(await storage(key), seeded, "cancel changed stored history");
  evidence.cancelUnchanged = true;
  await clear.click();
  await panel.locator(".agent-clear-confirm-action").click();
  await page.waitForTimeout(500);
  assert.equal(await storage(key), "[]", "confirmed clear did not empty history");
  evidence.confirmedCleared = true;
  await page.reload();
  panel = await openAgent(...sizes[0]);
  evidence.reloadEmpty = (await storage(key)) === "[]";

  // #31: corrupt stored JSON is backed up and reported, then recoverable.
  const corrupt = "{not valid json";
  await setStorage(key, corrupt);
  await page.reload();
  panel = await openAgent(...sizes[0]);
  const warning = panel.locator(".agent-history-warning");
  await warning.waitFor({ timeout: 15000 });
  assert.match(await warning.innerText(), /损坏/);
  assert.equal(await storage(backupKey), corrupt);
  evidence.corruptWarning = true;
  evidence.corruptBackup = true;
  await shot(`${shots}/agent-history-corrupt-1440.png`);
  await warning.getByRole("button", { name: "关闭" }).click();
  await page.waitForTimeout(500);
  assert.equal(await storage(backupKey), corrupt);
  assert.equal(await storage(key), "[]");
  evidence.copyRecovery = true;

  // #31: trimming is visible for an oversized stored history.
  const big = "z".repeat(150_000);
  await setStorage(key, JSON.stringify([
    { id: 1, role: "user", text: big, blocks: [{ type: "text", text: big }] },
    { id: 2, role: "agent", text: big, blocks: [{ type: "text", text: big }] },
  ]));
  await page.reload();
  panel = await openAgent(...sizes[0]);
  await prompt.fill("trim test");
  await panel.getByRole("button", { name: "发送消息" }).click();
  const trim = panel.locator(".agent-history-warning");
  await trim.waitFor({ timeout: 60000 });
  assert.match(await trim.innerText(), /只保留最近/);
  evidence.trimWarning = true;
  await shot(`${shots}/agent-history-trim-1440.png`);
  await setStorage(key, "[]");
  await page.reload();
  panel = await openAgent(...sizes[0]);

  // #31: quota failure is visible, not swallowed.
  const filled = await page.evaluate(() => {
    let count = 0;
    for (const size of [1024 * 1024, 1024]) {
      const chunk = "q".repeat(size);
      try {
        for (;;) {
          localStorage.setItem(`e2e-fill-${count}`, chunk);
          count += 1;
        }
      } catch {
        // keep the last successful fill; remaining slack is under `size`
      }
    }
    return count;
  });
  assert.ok(filled > 0, "could not fill the storage quota");
  await prompt.fill("quota test 2");
  await panel.getByRole("button", { name: "发送消息" }).click();
  await panel.locator(".agent-history-warning").waitFor({ timeout: 60000 });
  const quotaText = await panel.locator(".agent-history-warning").innerText();
  assert.match(quotaText, /保存失败/);
  assert.match(quotaText, /存储键/);
  assert.ok(quotaText.includes(root), "warning does not name the project key");
  evidence.quotaWarning = true;
  await shot(`${shots}/agent-history-quota-960.png`);
  await page.evaluate(() => {
    for (const key of Object.keys(localStorage)) {
      if (key.startsWith("e2e-fill-")) localStorage.removeItem(key);
    }
  });

  // 960 pass for the two-step confirmation.
  panel = await openAgent(...sizes[1]);
  await clear.click();
  await panel.locator(".agent-clear-confirm").waitFor({ timeout: 10000 });
  await shot(`${shots}/agent-clear-confirm-960.png`);
  await panel.locator(".agent-clear-cancel").click();

  const consoleErrors = (await getEvents()).map((event) => event.params?.text ?? event);
  writeFileSync(path.join(shots, "agent-history-clear.json"), JSON.stringify({
    run_sha: process.env.HERON_E2E_COMMIT ?? null,
    ...evidence,
    console_errors: consoleErrors,
  }, null, 2));
  console.log("agent-history-clear: #31 and #45 assertions passed");
}
