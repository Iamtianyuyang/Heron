import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";

export default async function run({ page, setViewport }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1", "Use an isolated project and data directory");
  const shots = process.env.HERON_E2E_SHOTS;
  if (shots) mkdirSync(shots, { recursive: true });

  const workspace = page.locator(".unified-workspace");
  const recent = page.locator(".start-screen .recent-row").first();
  const agent = page.locator(".agent-panel");
  const nav = page.locator(".explorer-panel");
  const settings = page.getByRole("button", { name: "设置", exact: true });
  const dialog = page.getByRole("dialog", { name: "Coding Agent 设置" });
  const closeButton = dialog.getByRole("button", { name: "关闭 Agent 设置" });
  const measurements = {};

  await setViewport(1440, 760);
  await recent.or(workspace).waitFor({ timeout: 30000 });
  if (await recent.isVisible()) await recent.click();
  await workspace.waitFor();
  await page.locator("#project-switcher-button").click();
  await page.getByRole("menuitem", { name: "重置布局" }).click();
  await page.locator('.unified-panes [role="separator"]').dblclick();
  await page.waitForFunction(() => document.querySelector(".agent-panel")?.getBoundingClientRect().width === 320);

  const storageKey = await page.locator(".project-switcher-path").evaluate(
    (element) => `heron.workspace.layout.v5:project:${encodeURIComponent(element.textContent)}:responsive`,
  );
  async function snapshot(name) {
    const result = await page.evaluate((key) => {
      const bounds = (selector) => {
        const rect = document.querySelector(selector)?.getBoundingClientRect();
        return rect ? { x: rect.x, y: rect.y, width: rect.width, height: rect.height } : null;
      };
      return {
        viewport: { width: innerWidth, height: innerHeight },
        theory: bounds("#unified-theory-pane"),
        code: bounds("#unified-code-pane"),
        agent: bounds(".agent-panel"),
        activeGroup: [...document.querySelectorAll(".dv-active-group .dv-tab")].map((tab) => tab.textContent.trim()),
        responsive: JSON.parse(localStorage.getItem(key) || "null"),
      };
    }, storageKey);
    measurements[name] = result;
    return result;
  }

  async function waitForSavedLayout(width, autoClosedAgent) {
    await page.waitForFunction(({ key, width, autoClosedAgent }) => {
      const saved = JSON.parse(localStorage.getItem(key) || "null");
      return saved?.viewportWidth === width && saved.autoClosed.agent === autoClosedAgent;
    }, { key: storageKey, width, autoClosedAgent });
  }

  async function checkSettings(name, close, { checkNarrow = false } = {}) {
    const before = await snapshot(`${name}.before`);
    const overflow = () => page.evaluate(() => [document.body.style.overflow, document.documentElement.style.overflow]);
    const originalOverflow = await overflow();
    if (shots) await page.screenshot({ path: path.join(shots, `${name}-before.png`) });
    await settings.click();
    await dialog.waitFor();
    assert.equal(await dialog.count(), 1);
    await page.waitForFunction(() => document.activeElement?.getAttribute("aria-label") === "关闭 Agent 设置");
    assert.deepEqual(await overflow(), ["hidden", "hidden"]);
    await page.keyboard.press("Shift+Tab");
    assert.equal(await dialog.evaluate((element) => element.contains(document.activeElement)), true);
    await page.keyboard.press("Tab");
    assert.equal(await closeButton.evaluate((element) => element === document.activeElement), true);
    const open = await snapshot(`${name}.open`);
    if (checkNarrow) {
      const box = await dialog.boundingBox();
      assert.ok(box.x >= 0 && box.y >= 0 && box.x + box.width <= 960 && box.y + box.height <= 639, JSON.stringify(box));
      await dialog.getByRole("tab", { name: "模型", exact: true }).click();
      await dialog.getByRole("tabpanel", { name: "模型", exact: true }).waitFor();
      await dialog.getByRole("tab", { name: "连接", exact: true }).click();
      assert.ok(await dialog.locator(".agent-settings-foot").evaluate((element) => element.getBoundingClientRect().bottom <= innerHeight));
    }
    if (shots) await page.screenshot({ path: path.join(shots, `${name}-open.png`) });
    await close();
    await dialog.waitFor({ state: "detached" });
    assert.deepEqual(await overflow(), originalOverflow);
    assert.equal(await settings.evaluate((element) => element === document.activeElement), true);
    const closed = await snapshot(`${name}.closed`);
    if (shots) await page.screenshot({ path: path.join(shots, `${name}-closed.png`) });
    return { name, before, open, closed };
  }

  const escape = () => page.keyboard.press("Escape");
  const closeByButton = () => closeButton.click();
  const results = [];
  let initial;
  let restored;
  try {
    await waitForSavedLayout(1440, false);
    results.push(await checkSettings("wide", escape));
    initial = results[0].before;
    await setViewport(960, 760);
    await agent.waitFor({ state: "detached" });
    await nav.waitFor({ state: "detached" });
    await waitForSavedLayout(960, true);
    results.push(await checkSettings("narrow", closeByButton));
    await setViewport(1440, 760);
    await nav.waitFor();
    await waitForSavedLayout(1440, false);
    results.push(await checkSettings("restored", escape));
    restored = results.at(-1).before;

    await page.getByRole("button", { name: "显示或隐藏 Coding Agent" }).click();
    await agent.waitFor({ state: "detached" });
    results.push(await checkSettings("wide-collapsed", () => page.mouse.click(5, 5)));
    await setViewport(960, 639);
    await page.locator("#project-switcher-button").click();
    await page.getByRole("menuitem", { name: "重置布局" }).click();
    await agent.waitFor({ state: "detached" });
    await waitForSavedLayout(960, true);
    results.push(await checkSettings("short", closeByButton, { checkNarrow: true }));
  } finally {
    if (shots) writeFileSync(path.join(shots, "measurements.json"), JSON.stringify(measurements, null, 2) + "\n");
  }

  for (const { name, before, open, closed } of results) {
    assert.equal(Boolean(before.agent), name === "wide" || name === "restored", `${name}: initial Agent presence`);
    assert.ok(before.theory?.width > 0 && before.code?.width > 0, `${name}: theory and code must render`);
    assert.deepEqual(open, before, `${name}: opening settings changed the workspace layout`);
    assert.deepEqual(closed, before, `${name}: closing settings changed the workspace layout`);
  }
  for (const pane of ["theory", "code", "agent"]) {
    assert.deepEqual(restored[pane], initial[pane], `${pane} rectangle must survive the 960→1440 resize`);
  }
  console.log("Settings preserves workspace layout, focus, and scroll across all five cases.");
}
