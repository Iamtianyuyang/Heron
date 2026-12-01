import assert from "node:assert/strict";

const MARKER = "HERON-PLAYWRIGHT-OK";
const MODEL = process.env.HERON_E2E_MODEL ?? "opencode/deepseek-v4.1-flash";

export default async function run({ page, shot }) {
  await page.waitForFunction(
    () => document.querySelector(".start-screen .recent-row") || document.querySelector(".workspace-dock"),
    null,
    { timeout: 30000 },
  );
  if (await page.locator(".start-screen").isVisible()) {
    await page.locator(".start-screen .recent-row").first().click();
  }
  await page.locator(".agent-panel").waitFor({ timeout: 30000 });
  const dialog = page.locator(".agent-settings");
  if (await dialog.isVisible()) {
    await dialog.getByRole("button", { name: "关闭 Agent 设置" }).click();
  }
  await page.getByRole("button", { name: "Agent 设置" }).click();
  await dialog.locator(".agent-settings-tab", { hasText: "连接" }).click();
  const runtime = dialog.locator("select[data-runtime-select]");
  const runtimes = await runtime.locator("option").evaluateAll((options) => options.map((option) => option.value));
  assert.ok(runtimes.includes("acp"), "runtime selector is missing the generic ACP entry");
  for (const expected of ["gemini", "qwen", "copilot", "goose", "droid", "cline", "cursor"]) {
    assert.ok(runtimes.includes(expected), `runtime selector is missing ${expected}`);
  }

  const detected = dialog.locator(".detected-agent").filter({ has: dialog.locator(".detected-command", { hasText: /^opencode$/ }) });
  const opencode = (await detected.count())
    ? (await detected.first().locator(".detected-path").innerText()).trim()
    : process.env.HERON_E2E_OPENCODE;
  assert.ok(opencode, "OpenCode was not detected; set HERON_E2E_OPENCODE to its executable path");
  await runtime.selectOption("opencode");
  // Changing runtimes loads its saved settings asynchronously before editing.
  await page.waitForTimeout(1000);
  await dialog.locator('input[type="text"]:not([list])').first().fill(opencode);
  await dialog.locator(".agent-settings-tab", { hasText: "模型" }).click();
  const refresh = dialog.locator("[data-refresh-models]");
  await refresh.waitFor({ state: "visible" });
  await page.waitForFunction(() => !document.querySelector("[data-refresh-models]")?.disabled, null, { timeout: 120000 });
  await refresh.click();
  await page.waitForFunction(() => document.querySelector(".model-list")?.dataset.modelState === "ready", null, { timeout: 120000 });
  const modelCount = await dialog.locator(".model-option").count();
  assert.ok(modelCount > 0, "OpenCode did not return a model list");
  // Clicking the row that is already in use clears the explicit selection, so
  // pick a model that is not the current one.
  async function pickModel(id) {
    await dialog.locator('input[type="search"]').fill(id);
    const option = dialog.locator(".model-option").filter({
      has: page.locator(".model-option-id").filter({ hasText: new RegExp(`^${id.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`) }),
    });
    await option.waitFor({ timeout: 30000 });
    if ((await option.getAttribute("aria-selected")) === "true") return null;
    await option.click();
    await dialog.getByText(`已选择 ${id}`).waitFor({ timeout: 120000 });
    return id;
  }
  const chosen = (await pickModel(MODEL)) ?? (await pickModel("opencode-go/deepseek-v4-pro"));
  assert.ok(chosen, `OpenCode did not list a selectable model besides ${MODEL}`);
  await dialog.locator(".primary-button").click();
  await dialog.waitFor({ state: "hidden" });
  assert.ok((await page.locator(".agent-model").textContent()).includes(chosen), "composer does not show the selected model");

  await page.getByRole("button", { name: "清空对话" }).click();
  await page.locator(".agent-prompt-textarea").fill(`请只回复：${MARKER}。不要解释，不要使用任何工具，不要读取文件。`);
  await page.getByRole("button", { name: "发送消息" }).click();
  await page.waitForFunction((marker) => [...document.querySelectorAll(".agent-message.is-agent .agent-markdown")].some((item) => item.textContent.includes(marker)), MARKER, { timeout: 180000 });
  await page.waitForFunction(() => !document.querySelector(".agent-prompt .secondary-button"), null, { timeout: 120000 });
  const status = (await page.locator(".agent-status").innerText()).trim();
  assert.equal(status, "已连接");
  assert.equal(await page.locator(".agent-tool").count(), 0, "the turn produced a tool card");
  if (process.env.HERON_E2E_SHOTS) await shot(`${process.env.HERON_E2E_SHOTS}/agent-smoke.png`);
  console.log("PLAYWRIGHT-E2E:" + JSON.stringify({ runtimes, opencode, requestedModel: MODEL, model: chosen, modelCount, status, marker: MARKER }));
}
