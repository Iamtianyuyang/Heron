import assert from "node:assert/strict";
import { mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(shots, "HERON_E2E_SHOTS is required");
  mkdirSync(shots, { recursive: true });
  const config = JSON.parse(readFileSync(path.join(process.env.HERON_DATA_DIR, "config.json"), "utf8"));
  const root = config.recent_projects[0].root;
  const rel = "code/heron-real-adapter.txt";
  const file = path.join(root, rel);
  const before = "HERON-REAL-BEFORE";
  const after = "HERON-REAL-AFTER";
  writeFileSync(file, `${before}\n`);
  const result = { commit: process.env.HERON_E2E_COMMIT ?? null, runtime: config.agent_runtime, program: config.agent_program, model: config.agent_model, path: rel, error: null };
  await setViewport(1440, 900);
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
  const clear = panel.getByRole("button", { name: "清空对话" });
  if (await clear.count() && await clear.isEnabled()) await clear.click();
  const prompt = panel.locator(".agent-prompt-textarea");
  try {
    await prompt.fill(`Use your edit tool to replace ${before} with ${after} in ${rel}.`);
    await prompt.press("Enter");
    const card = panel.locator(".agent-tool").filter({ hasText: "heron-real-adapter.txt" }).last();
    await card.waitFor({ timeout: 180000 });
    result.cardText = (await card.innerText()).slice(-500);
    result.applyButton = await card.getByRole("button", { name: "应用修改" }).count();
    if (result.applyButton) {
      const beforeApply = statSync(file);
      await card.getByRole("button", { name: "应用修改" }).click();
      await card.locator(".agent-tool-apply-result").waitFor({ timeout: 30000 });
      result.applyResult = (await card.locator(".agent-tool-apply-result").innerText()).trim();
      result.appliedByHeron = result.applyResult.includes("已应用") || result.applyResult.includes("已创建");
      result.applyMtimeBefore = beforeApply.mtimeMs;
      result.applyMtimeAfter = statSync(file).mtimeMs;
      result.applyMtimeUnchanged = result.applyMtimeBefore === result.applyMtimeAfter;
    }
    await page.waitForTimeout(500);
    result.disk = readFileSync(file, "utf8");
    result.preWrittenByAdapter = result.disk.includes(after);
    const historyKey = `heron.agent.history.v1:${root}`;
    await page.waitForFunction((key) => { try { return (JSON.parse(localStorage.getItem(key) ?? "[]")).length >= 2; } catch { return false; } }, historyKey, { timeout: 15000 });
    const history = await page.evaluate((key) => localStorage.getItem(key), historyKey);
    const messages = history ? JSON.parse(history) : [];
    result.messageCount = messages.length;
    const changes = messages.flatMap((message) => message.changes ?? []);
    result.changes = changes.filter((change) => String(change.path).replaceAll("\\", "/").endsWith(rel)).map((change) => ({ applied: change.applied === true, created: change.created === true, toolCallId: change.toolCallId ?? null }));
    await shot(`${shots}/real-adapter-1440.png`);
  } catch (error) {
    result.error = String(error?.stack ?? error);
    await shot(`${shots}/real-adapter-failed-1440.png`);
    writeFileSync(path.join(shots, "real-adapter.json"), JSON.stringify(result, null, 2));
    throw error;
  }
  writeFileSync(path.join(shots, "real-adapter.json"), JSON.stringify(result, null, 2));
  console.log(`real-adapter: ${result.runtime} diskUpdated=${result.preWrittenByAdapter} changes=${JSON.stringify(result.changes)}`);
}
