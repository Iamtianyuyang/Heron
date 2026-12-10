import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(shots, "HERON_E2E_SHOTS is required");
  mkdirSync(shots, { recursive: true });
  const dataDir = process.env.HERON_DATA_DIR;
  const config = JSON.parse(readFileSync(path.join(dataDir, "config.json"), "utf8"));
  const root = config.recent_projects[0].root;
  assert.equal(config.agent_runtime, "acp");
  const created = path.join(root, "src", "agent_created.py");
  const absoluteCreated = path.join(root, "src", "agent_created_absolute.py");
  const refreshed = path.join(root, "src", "agent_refresh.py");
  const numerics = path.join(root, "src", "numerics.py");
  const marker = path.join(dataDir, "e2e-fail-get-project-tree-once");
  const sizes = [[1440, 900], [960, 640]];
  const records = [];
  const consoleErrors = [];
  let step = "boot";
  page.on("console", (message) => {
    if (message.type() === "error") consoleErrors.push({ step, text: message.text(), location: message.location() });
  });

  async function openWorkspace() {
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
    return { panel, toggle };
  }

  for (const [width, height] of sizes) {
    rmSync(created, { force: true });
    rmSync(absoluteCreated, { force: true });
    rmSync(refreshed, { force: true });
    rmSync(marker, { force: true });
    writeFileSync(numerics, "a = 1\n");
    await setViewport(width, height);
    await page.reload({ waitUntil: "domcontentloaded" });
    const { panel, toggle } = await openWorkspace();
    await setViewport(width, height);
    if (!(await panel.isVisible())) await toggle.click();
    await panel.waitFor({ timeout: 30000 });
    const clear = panel.getByRole("button", { name: "清空对话" });
    if (await clear.count() && await clear.isEnabled()) await clear.click();
    const prompt = panel.locator(".agent-prompt-textarea");
    const send = async (text, file) => {
      await prompt.fill(text);
      await prompt.press("Enter");
      const card = panel.locator(".agent-tool").filter({ hasText: file }).last();
      await card.waitFor({ timeout: 60000 });
      await card.locator(".agent-tool-diff").waitFor({ timeout: 60000 });
      await page.waitForTimeout(300);
      return card;
    };
    const treeFile = (name) => page.locator(`.explorer-row[data-path="${name}"]`);
    const fileTab = (name) => page.locator(`.file-tab-main[title^="${name}（只读）"]`);
    async function assertFileTab(name) {
      const tab = fileTab(name);
      await tab.waitFor({ state: "attached", timeout: 30000 });
      assert.equal(await tab.getAttribute("aria-selected"), "true", `${name} is the selected source tab`);
    }
    async function ensureTreeFile(name) {
      let dir = page.locator('.explorer-row[data-path="src"]');
      if (!(await dir.count())) {
        const navigation = page.getByRole("button", { name: "导航" });
        if (await navigation.count()) await navigation.click();
      }
      dir = page.locator('.explorer-row[data-path="src"]');
      await dir.waitFor({ timeout: 30000 });
      if ((await dir.getAttribute("aria-expanded")) !== "true") {
        await dir.click();
        await page.waitForTimeout(500);
        if ((await dir.getAttribute("aria-expanded")) !== "true") await dir.click();
      }
      await treeFile(name).waitFor({ timeout: 30000 });
    }

    step = "new-file";
    // 1. New-file success.
    const create = await send("create file", "src/agent_created.py");
    await create.getByRole("button", { name: "应用修改" }).click();
    await create.getByText("已写入", { exact: true }).waitFor({ timeout: 30000 });
    assert.equal(readFileSync(created, "utf8"), "# created by agent proposal\nVALUE = 7\n");
    await ensureTreeFile("src/agent_created.py");
    await assertFileTab("src/agent_created.py");
    await shot(`${shots}/issue8-acp-new-${width}.png`);
    records.push({ step: "new-file", width, height, bytes: readFileSync(created, "utf8"), tree: true, sourceTab: true });

    step = "conflict";
    // 2. Absolute ACP path is normalized before it reaches the card/apply.
    step = "absolute-path";
    const absolute = await send("create file absolute", "src/agent_created_absolute.py");
    const absoluteText = await absolute.innerText();
    assert.ok(absoluteText.includes("src/agent_created_absolute.py"));
    assert.ok(!absoluteText.includes(root), "card does not expose the project root");
    assert.ok(!/[A-Za-z]:[\/]/.test(absoluteText), "card does not expose a drive-letter path");
    const historyKey = `heron.agent.history.v1:${root}`;
    await page.waitForFunction(({ key, rel }) => {
      try {
        return (JSON.parse(localStorage.getItem(key) ?? "[]")).some((message) =>
          (message.changes ?? []).some((change) => change.path === rel));
      } catch { return false; }
    }, { key: historyKey, rel: "src/agent_created_absolute.py" }, { timeout: 30000 });
    const recorded = await page.evaluate(({ key, rel }) => {
      const messages = JSON.parse(localStorage.getItem(key) ?? "[]");
      return messages.flatMap((message) => message.changes ?? []).find((change) => change.path === rel) ?? null;
    }, { key: historyKey, rel: "src/agent_created_absolute.py" });
    const recordedApplied = recorded?.applied === true;
    assert.equal(recordedApplied, false);
    assert.ok(recorded?.toolCallId, "absolute proposal keeps its toolCallId");
    await absolute.getByRole("button", { name: "应用修改" }).click();
    await absolute.getByText("已创建", { exact: false }).waitFor({ timeout: 30000 });
    assert.equal(readFileSync(absoluteCreated, "utf8"), "# created from an absolute path\nVALUE = 13\n");
    await ensureTreeFile("src/agent_created_absolute.py");
    await assertFileTab("src/agent_created_absolute.py");
    await shot(`${shots}/issue8-acp-absolute-${width}.png`);
    records.push({
      step: "absolute-path",
      width,
      height,
      cardPath: "src/agent_created_absolute.py",
      bytes: readFileSync(absoluteCreated, "utf8"),
      recordedBeforeApply: { applied: recordedApplied, toolCallId: recorded.toolCallId },
      tree: true,
      sourceTab: true,
    });

    // 3. Conflict against the existing target.
    writeFileSync(created, "# manual conflict\n");
    const conflict = await send("create file", "src/agent_created.py");
    await conflict.getByRole("button", { name: "应用修改" }).click();
    await conflict.getByText("应用失败", { exact: false }).waitFor({ timeout: 30000 });
    assert.equal(readFileSync(created, "utf8"), "# manual conflict\n");
    assert.match(await conflict.innerText(), /已存在|已变化/);
    await shot(`${shots}/issue8-acp-conflict-${width}.png`);
    records.push({ step: "conflict", width, height, bytes: readFileSync(created, "utf8"), diffVisible: await conflict.locator(".agent-tool-diff").isVisible() });

    step = "refresh-failure";
    // 4. New file + one-shot tree failure, then refresh-only retry.
    writeFileSync(marker, "once\n");
    const faulted = await send("create refresh file", "src/agent_refresh.py");
    await faulted.getByRole("button", { name: "应用修改" }).click();
    await faulted.locator(".agent-tool-change-foot").getByText("已写入，但刷新失败", { exact: true }).waitFor({ timeout: 30000 });
    assert.equal(readFileSync(refreshed, "utf8"), "# refresh fault proposal\nVALUE = 11\n");
    assert.equal(existsSync(marker), false, "the one-shot marker is consumed");
    assert.equal(await treeFile("src/agent_refresh.py").count(), 0, "tree stays stale after the failed refresh");
    assert.equal(await fileTab("src/agent_refresh.py").count(), 0);
    const retry = faulted.getByRole("button", { name: "重试刷新" });
    await retry.waitFor({ timeout: 5000 });
    assert.equal(await retry.isEnabled(), true);
    const beforeRetry = statSync(refreshed);
    await shot(`${shots}/issue8-acp-refresh-failed-${width}.png`);

    step = "refresh-retry";
    await retry.click();
    await faulted.locator(".agent-tool-change-foot").getByText(/已刷新/).waitFor({ timeout: 30000 });
    await ensureTreeFile("src/agent_refresh.py");
    await assertFileTab("src/agent_refresh.py");
    const afterRetry = statSync(refreshed);
    assert.equal(readFileSync(refreshed, "utf8"), "# refresh fault proposal\nVALUE = 11\n");
    assert.equal(afterRetry.mtimeMs, beforeRetry.mtimeMs, "refresh retry does not rewrite the file");
    await shot(`${shots}/issue8-acp-refreshed-${width}.png`);
    records.push({
      step: "refresh-retry",
      width,
      height,
      bytes: readFileSync(refreshed, "utf8"),
      markerConsumed: !existsSync(marker),
      treeBeforeRetry: false,
      treeAfterRetry: true,
      sourceAfterRetry: true,
      mtimeBeforeRetry: beforeRetry.mtimeMs,
      mtimeAfterRetry: afterRetry.mtimeMs,
      retryEnabled: true,
    });

    step = "existing-file";
    // 5. Existing-file apply, with the file selected first so the source reload is observable.
    await treeFile("src/numerics.py").click();
    await assertFileTab("src/numerics.py");
    const edit = await send("ask permission", "src/numerics.py");
    await edit.getByRole("button", { name: "应用修改" }).click();
    await edit.getByText("已应用", { exact: false }).waitFor({ timeout: 30000 });
    assert.equal(readFileSync(numerics, "utf8"), "a = 2\n");
    await ensureTreeFile("src/numerics.py");
    await assertFileTab("src/numerics.py");
    await shot(`${shots}/issue8-acp-existing-${width}.png`);
    records.push({ step: "existing-file", width, height, bytes: readFileSync(numerics, "utf8"), tree: true, sourceTab: true });
  }

  writeFileSync(path.join(shots, "issue8-acp-apply.json"), JSON.stringify({
    commit: process.env.HERON_E2E_COMMIT ?? null,
    runtime: config.agent_runtime,
    fixture: config.agent_args[0],
    sizes,
    records,
    consoleErrors,
    allowedConsoleErrors: process.env.HERON_E2E_ALLOW_CONSOLE_ERRORS
      ? { pattern: process.env.HERON_E2E_ALLOW_CONSOLE_ERRORS, count: Number(process.env.HERON_E2E_ALLOWED_COUNT ?? 1) }
      : { pattern: null, count: 0 },
  }, null, 2));
  console.log("issue8-acp: new file, conflict, refresh failure/retry and existing-file apply passed at both sizes");
}
