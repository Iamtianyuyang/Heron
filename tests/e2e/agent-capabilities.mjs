import assert from "node:assert/strict";

export default async function run({ page, setViewport, shot, getEvents }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1", "Use isolated application data and a disposable project");
  await page.reload({ waitUntil: "domcontentloaded" });
  const recent = page.locator(".start-screen .recent-row").first();
  const workspace = page.locator(".unified-workspace");
  await recent.or(workspace).waitFor({ timeout: 30000 });
  if (await recent.isVisible()) await recent.click();

  const backend = await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("list_runtime_capabilities"));
  const runtimes = [
    ["acp", "not_integrated", "Heron 未接入"],
    ["codex", "runtime_managed", "运行时自行管理"],
    ["codex-app-server", "runtime_managed", "运行时自行管理"],
  ];
  const interactive = 'button, input, select, textarea, [role="button"], [role="switch"], [role="checkbox"], [role="combobox"]';

  for (const width of [960, 1440]) {
    await setViewport(width, 900);
    const existing = page.getByRole("dialog", { name: "Coding Agent 设置" });
    if (await existing.count()) {
      await page.keyboard.press("Escape");
      await existing.waitFor({ state: "detached" });
    }
    const agentToggle = page.getByRole("button", { name: "显示或隐藏 Coding Agent" });
    await agentToggle.waitFor();
    const settings = page.getByRole("button", { name: "Agent 设置", exact: true });
    if (!await settings.isVisible()) await agentToggle.click();
    await settings.focus();
    await settings.click();
    const dialog = page.getByRole("dialog", { name: "Coding Agent 设置" });
    await dialog.waitFor();
    assert.ok(await dialog.evaluate((element) => element.contains(document.activeElement)), `${width}: focus did not enter dialog`);
    assert.equal(await page.evaluate(() => document.body.style.overflow), "hidden");
    assert.equal(await page.evaluate(() => document.documentElement.style.overflow), "hidden");
    const layout = await dialog.evaluate((element) => {
      const rect = element.getBoundingClientRect();
      const backdrop = element.parentElement;
      const hits = [];
      for (let x = rect.left + 2; x < rect.right - 2; x += 2) {
        const hit = document.elementFromPoint(x, rect.top + rect.height / 2);
        if (!element.contains(hit)) hits.push({ x, tag: hit?.tagName, className: hit?.className });
      }
      return { parentIsBody: backdrop?.parentElement === document.body, left: rect.left, right: rect.right, center: (rect.left + rect.right) / 2, width: innerWidth, hits };
    });
    assert.ok(layout.left >= 0 && layout.right <= layout.width && Math.abs(layout.center - layout.width / 2) < 2, `${width}: dialog is clipped or off-center`);
    assert.deepEqual(layout.hits, [], `${width}: another surface covers the dialog`);
    assert.ok(layout.parentIsBody, `${width}: dialog is trapped in a panel stacking context`);

    for (const [id, state, label] of runtimes) {
      await page.getByRole("tab", { name: "连接" }).click();
      await page.locator("[data-runtime-select]").selectOption(id);
      await page.getByRole("tab", { name: "高级参数" }).click();
      const notes = page.locator(".capability-notes");
      await notes.waitFor();
      const actual = backend.find((runtime) => runtime.runtime === id);
      assert.ok(actual, `missing runtime ${id}`);
      assert.equal(actual.tools.state, "session_events");
      assert.equal(actual.plugins.state, state);
      assert.equal(actual.mcp.state, state);
      const text = await notes.innerText();
      assert.ok(text.includes(`工具：仅会话事件。${actual.tools.detail}`), `${id}: tool state or detail mismatch`);
      assert.ok(text.includes(`插件：${label}。${actual.plugins.detail}`), `${id}: plugin state or detail mismatch`);
      assert.ok(text.includes(`MCP：${label}。${actual.mcp.detail}`), `${id}: MCP state or detail mismatch`);
      assert.ok(text.includes("类型识别有限") && text.includes("绝不是完整工具清单"));
      assert.equal(await notes.locator(interactive).count(), 0, `${id}: unexpected capability control`);
      if (process.env.HERON_E2E_SHOTS) {
        await shot(`${process.env.HERON_E2E_SHOTS}/capability-${id}-${width}.png`);
      }
    }
    if (width === 960) {
      await page.keyboard.press("Escape");
    } else {
      await page.locator(".agent-settings-backdrop").click({ position: { x: 5, y: 5 } });
    }
    await dialog.waitFor({ state: "detached" });
    assert.ok(await settings.evaluate((element) => element === document.activeElement), `${width}: focus was not restored`);
    assert.notEqual(await page.evaluate(() => document.body.style.overflow), "hidden");
    assert.notEqual(await page.evaluate(() => document.documentElement.style.overflow), "hidden");
  }
  assert.deepEqual(getEvents(), [], "unexpected console or page errors");
}
