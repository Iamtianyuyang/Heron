import assert from "node:assert/strict";

const MARKER = "HERON-PLAYWRIGHT-OK";
// The OpenCode Zen credential can expire independently of the Go credential;
// default to a model served by the credential this test environment holds.
const MODEL = process.env.HERON_E2E_MODEL ?? "opencode-go/deepseek-v4-pro";

export default async function run({ page, shot }) {
  await page.waitForFunction(
    () => document.querySelector(".start-screen .recent-row") || document.querySelector(".workspace-dock"),
    null,
    { timeout: 30000 },
  );
  if (await page.locator(".start-screen").isVisible()) {
    await page.locator(".start-screen .recent-row").first().click();
  }
  // A fresh layout starts with the Agent dock closed, so open it through the
  // AppBar control instead of assuming the panel is already visible. Wait for
  // the workspace first: the start screen shares the same AppBar.
  await page.locator(".unified-workspace").waitFor({ timeout: 30000 });
  const agentPanel = page.locator(".agent-panel");
  const agentToggle = page.getByRole("button", { name: "显示或隐藏 Coding Agent" });
  await agentToggle.waitFor({ timeout: 30000 });
  if (!(await agentPanel.isVisible())) {
    await agentToggle.click();
  }
  await agentPanel.waitFor({ timeout: 30000 });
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
  // The scan runs asynchronously after the dialog opens; give it a moment so
  // the detected path is preferred over the fallback environment variable.
  await detected.first().waitFor({ timeout: 5000 }).catch(() => {});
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
  try {
    await refresh.click();
  } catch (error) {
    // Report which view replaced the model tab instead of only the click
    // timeout: the settings dialog resets its tab when the watched settings
    // object changes while it is open.
    const dialogs = await page.locator(".agent-settings").count();
    const tabs = await page
      .locator(".agent-settings-tab")
      .evaluateAll((items) => items.map((item) => `${item.textContent.trim()}:${item.getAttribute("aria-selected")}`));
    const body = dialogs ? (await page.locator(".agent-settings-body").innerText().catch(() => "")).slice(0, 500) : "";
    if (process.env.HERON_E2E_SHOTS) await shot(`${process.env.HERON_E2E_SHOTS}/agent-refresh-failed.png`);
    throw new Error(`refresh click failed (dialogs=${dialogs}, tabs=${tabs.join(",")}): ${body}\n${error.message}`);
  }
  try {
    await page.waitForFunction(() => document.querySelector(".model-list")?.dataset.modelState === "ready", null, { timeout: 120000 });
  } catch (error) {
    // A timeout here means discovery errored or returned nothing; report the
    // state and message instead of only the wait failure.
    const modelList = dialog.locator(".model-list");
    const state = await modelList.getAttribute("data-model-state").catch(() => null);
    const detail = await modelList.innerText().catch(() => "");
    if (process.env.HERON_E2E_SHOTS) await shot(`${process.env.HERON_E2E_SHOTS}/agent-models-failed.png`);
    throw new Error(`model list did not become ready for ${opencode} (state=${state}): ${detail.trim()}\n${error.message}`);
  }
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
    // Selecting a model reloads the ACP catalog (session/new) so the config
    // options match the new model; 保存 stays disabled until that finishes.
    // OpenCode's session/new has been measured at 12-35 s, so wait for the
    // refresh control to leave its loading state before saving.
    await page.waitForFunction(
      () => {
        const refresh = document.querySelector("[data-refresh-models]");
        return refresh instanceof HTMLButtonElement && !refresh.disabled;
      },
      null,
      { timeout: 120000 },
    );
    return id;
  }
  const chosen = (await pickModel(MODEL)) ?? (await pickModel("opencode-go/deepseek-v4.1-flash"));
  assert.ok(chosen, `OpenCode did not list a selectable model besides ${MODEL}`);
  try {
    await dialog.locator(".primary-button").click();
  } catch (error) {
    // 保存 is disabled while the catalog reload or a settings read is running,
    // or when a saved ACP config cannot be verified; report which one.
    const alert = await dialog.locator(".foot-alert").innerText().catch(() => "");
    const refreshState = await dialog
      .locator("[data-refresh-models]")
      .evaluate((element) => ({ disabled: element.disabled, text: element.textContent.trim() }))
      .catch(() => null);
    if (process.env.HERON_E2E_SHOTS) await shot(`${process.env.HERON_E2E_SHOTS}/agent-save-failed.png`);
    throw new Error(`save click failed (alert=${alert}, refresh=${JSON.stringify(refreshState)}): ${error.message}`);
  }
  await dialog.waitFor({ state: "hidden" });
  assert.ok((await page.locator(".agent-model").textContent()).includes(chosen), "composer does not show the selected model");

  // A fresh transcript has nothing to clear and the control is disabled.
  const clearConversation = page.getByRole("button", { name: "清空对话" });
  if (await clearConversation.isEnabled()) {
    await clearConversation.click();
  }
  await page.locator(".agent-prompt-textarea").fill(`请只回复：${MARKER}。不要解释，不要使用任何工具，不要读取文件。`);
  await page.getByRole("button", { name: "发送消息" }).click();
  try {
    await page.waitForFunction((marker) => [...document.querySelectorAll(".agent-message.is-agent .agent-markdown")].some((item) => item.textContent.includes(marker)), MARKER, { timeout: 180000 });
  } catch (error) {
    // Report what the turn actually produced instead of only the wait failure.
    const status = await page.locator(".agent-status").innerText().catch(() => "");
    const failure = await page.locator(".agent-failure").innerText().catch(() => "");
    const permission = await page.locator(".agent-confirmation").innerText().catch(() => "");
    const messages = await page.locator(".agent-message").allInnerTexts().catch(() => []);
    if (process.env.HERON_E2E_SHOTS) await shot(`${process.env.HERON_E2E_SHOTS}/agent-reply-failed.png`);
    throw new Error(`agent reply missing (status=${status}): ${failure}${permission ? `\npermission: ${permission}` : ""}\n${messages.slice(-6).join("\n---\n")}\n${error.message}`);
  }
  await page.waitForFunction(() => !document.querySelector(".agent-prompt .secondary-button"), null, { timeout: 120000 });
  const status = (await page.locator(".agent-status").innerText()).trim();
  assert.equal(status, "已连接");
  assert.equal(await page.locator(".agent-tool").count(), 0, "the turn produced a tool card");
  if (process.env.HERON_E2E_SHOTS) await shot(`${process.env.HERON_E2E_SHOTS}/agent-smoke.png`);
  console.log("PLAYWRIGHT-E2E:" + JSON.stringify({ runtimes, opencode, requestedModel: MODEL, model: chosen, modelCount, status, marker: MARKER }));
}
