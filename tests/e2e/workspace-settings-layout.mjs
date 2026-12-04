import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";

const focusable = 'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])';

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

  await page.reload({ waitUntil: "domcontentloaded" });
  await setViewport(1440, 760);
  await recent.or(workspace).waitFor({ timeout: 30000 });
  if (await recent.isVisible()) await recent.click();
  await workspace.waitFor();
  await page.locator("#project-switcher-button").click();
  await page.getByRole("menuitem", { name: "重置布局" }).click();
  await page.waitForTimeout(500);
  await page.locator('.unified-panes [role="separator"]').dblclick();

  const storageKey = await page.locator(".project-switcher-path").evaluate(
    (element) => `heron.workspace.layout.v5:project:${encodeURIComponent(element.textContent)}:responsive`,
  );

  // The layout save is debounced by 250 ms and reads the visible side widths when it
  // runs. Wait for that save to record the current viewport, auto-hide state, and
  // actual side widths instead of racing it with a fixed sleep.
  async function waitForSettled(autoClosed, label = "layout") {
    try {
      await page.waitForFunction(({ key, expected }) => {
        const saved = JSON.parse(localStorage.getItem(key) || "null");
        if (!saved || saved.viewportWidth !== innerWidth) return false;
        if (saved.autoClosed.left !== expected.left || saved.autoClosed.agent !== expected.agent) return false;
        const groupWidth = (selector) => {
          const panel = document.querySelector(selector);
          const group = panel?.closest(".dv-groupview");
          const rect = (group ?? panel)?.getBoundingClientRect();
          return rect?.width || null;
        };
        const left = groupWidth(".explorer-panel");
        const agentWidth = groupWidth(".agent-panel");
        if (innerWidth >= 1200 && expected.left !== (left === null)) return false;
        if (innerWidth >= 1200 && left !== null && Math.abs(saved.sideWidths.left - left) > 0.5) return false;
        if (innerWidth >= 1000 && agentWidth !== null && Math.abs(saved.sideWidths.agent - agentWidth) > 0.5) return false;
        return true;
      }, { key: storageKey, expected: autoClosed });
    } catch {
      const actual = await page.evaluate((key) => {
        const saved = JSON.parse(localStorage.getItem(key) || "null");
        const width = (selector) => document.querySelector(selector)?.closest(".dv-groupview")?.getBoundingClientRect().width ?? null;
        return { saved, viewport: innerWidth, left: width(".explorer-panel"), agent: width(".agent-panel") };
      }, storageKey);
      assert.fail(`${label}: saved layout did not settle to ${JSON.stringify(autoClosed)}: ${JSON.stringify(actual)}`);
    }
  }

  async function snapshot(name) {
    const result = await page.evaluate((key) => {
      const bounds = (selector) => {
        const rect = document.querySelector(selector)?.getBoundingClientRect();
        return rect ? { x: rect.x, y: rect.y, width: rect.width, height: rect.height } : null;
      };
      return {
        viewport: { width: innerWidth, height: innerHeight },
        center: bounds(".unified-panes"),
        switch: bounds(".unified-view-switch"),
        rail: bounds(".unified-rail"),
        footer: bounds(".doc-footer"),
        theory: bounds("#unified-theory-pane"),
        code: bounds("#unified-code-pane"),
        agent: bounds(".agent-panel"),
        navigation: bounds(".explorer-panel"),
        activeGroup: [...document.querySelectorAll(".dv-active-group .dv-tab")].map((tab) => tab.textContent.trim()),
        responsive: JSON.parse(localStorage.getItem(key) || "null"),
      };
    }, storageKey);
    measurements[name] = result;
    return result;
  }

  async function dialogFocusableCount() {
    return dialog.evaluate((element, selector) => {
      return [...element.querySelectorAll(selector)].filter(
        (item) => !item.hidden && getComputedStyle(item).display !== "none",
      ).length;
    }, focusable);
  }

  async function checkFocusTrap() {
    const count = await dialogFocusableCount();
    assert.ok(count > 1, "settings dialog must expose focusable controls");
    let steps = 0;
    do {
      await page.keyboard.press("Tab");
      steps += 1;
      assert.equal(
        await dialog.evaluate((element) => element.contains(document.activeElement)),
        true,
        `Tab ${steps} left the settings dialog`,
      );
    } while (!(await closeButton.evaluate((element) => element === document.activeElement)) && steps < 60);
    assert.equal(
      await closeButton.evaluate((element) => element === document.activeElement),
      true,
      `Tab cycle did not return to the first control after ${steps} steps for ${count} initially listed focusables`,
    );
    assert.ok(steps >= count, `Tab cycle covered ${steps} stops for ${count} initially listed focusables`);
    await page.keyboard.press("Shift+Tab");
    assert.equal(
      await dialog.evaluate((element, selector) => {
        const items = [...element.querySelectorAll(selector)].filter(
          (item) => !item.hidden && getComputedStyle(item).display !== "none",
        );
        return items[items.length - 1] === document.activeElement;
      }, focusable),
      true,
      "Shift+Tab from the first control did not wrap to the last",
    );
  }

  async function checkSettings(name, close, autoClosed, { checkNarrow = false } = {}) {
    await waitForSettled(autoClosed, `${name} before settings`);
    const before = await snapshot(`${name}.before`);
    const overflow = () => page.evaluate(() => [document.body.style.overflow, document.documentElement.style.overflow]);
    const originalOverflow = await overflow();
    if (shots) await page.screenshot({ path: path.join(shots, `${name}-before.png`) });
    await settings.click();
    await dialog.waitFor();
    assert.equal(await dialog.count(), 1);
    await page.waitForFunction(() => document.activeElement?.getAttribute("aria-label") === "关闭 Agent 设置");
    assert.deepEqual(await overflow(), ["hidden", "hidden"]);
    await checkFocusTrap();
    const open = await snapshot(`${name}.open`);
    if (checkNarrow) {
      const box = await dialog.boundingBox();
      const viewportHeight = await page.evaluate(() => innerHeight);
      assert.ok(box.x >= 0 && box.y >= 0 && box.x + box.width <= 960 && box.y + box.height <= viewportHeight, JSON.stringify(box));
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
    await waitForSettled(autoClosed, `${name} after settings`);
    const closed = await snapshot(`${name}.closed`);
    if (shots) await page.screenshot({ path: path.join(shots, `${name}-closed.png`) });
    return { name, before, open, closed };
  }

  const escape = () => page.keyboard.press("Escape");
  const closeByButton = () => closeButton.click();
  const closeByBackdrop = () => page.locator(".agent-settings-backdrop").click({ position: { x: 5, y: 5 } });
  const results = [];
  let custom;
  try {
    const navBox = await nav.boundingBox();
    await page.mouse.move(navBox.x + navBox.width, 300);
    await page.mouse.down();
    await page.mouse.move(navBox.x + navBox.width - 24, 300, { steps: 10 });
    await page.mouse.up();
    await waitForSettled({ left: false, agent: false });
    await page.getByRole("button", { name: "显示或隐藏 Coding Agent" }).click();
    await page.waitForFunction(() => document.querySelector(".agent-panel")?.getBoundingClientRect().width === 320);
    results.push(await checkSettings("wide", escape, { left: false, agent: false }));

    const box = await agent.boundingBox();
    await page.mouse.move(box.x, 300);
    await page.mouse.down();
    await page.mouse.move(1440 - 380, 300, { steps: 10 });
    await page.mouse.up();
    await page.waitForFunction(() => {
      const width = document.querySelector(".agent-panel")?.getBoundingClientRect().width;
      return width !== undefined && Math.abs(width - 380) <= 2;
    });
    await waitForSettled({ left: true, agent: false });
    custom = await snapshot("custom.before");
    assert.ok(Math.abs(custom.agent.width - 380) <= 2, `custom Agent width ${custom.agent.width}`);

    await setViewport(1280, 800);
    results.push(await checkSettings("medium", escape, { left: true, agent: false }));
    assert.equal(results.at(-1).before.agent.width, custom.agent.width, "1280: preserve the custom Agent width");

    await setViewport(960, 760);
    await agent.waitFor({ state: "detached" });
    await nav.waitFor({ state: "hidden" });
    results.push(await checkSettings("narrow", closeByButton, { left: true, agent: true }));

    await setViewport(1440, 760);
    results.push(await checkSettings("restored", escape, { left: true, agent: false }));

    await page.getByRole("button", { name: "显示或隐藏 Coding Agent" }).click();
    await agent.waitFor({ state: "detached" });
    results.push(await checkSettings("wide-collapsed", closeByBackdrop, { left: false, agent: false }));

    await setViewport(960, 640);
    await page.locator("#project-switcher-button").click();
    await page.getByRole("menuitem", { name: "重置布局" }).click();
    await agent.waitFor({ state: "detached" });
    results.push(await checkSettings("short", closeByButton, { left: true, agent: false }, { checkNarrow: true }));

    await page.setViewportSize({ width: 960, height: 639 });
    await page.waitForTimeout(300);
    results.push(await checkSettings("short-639", closeByButton, { left: true, agent: false }, { checkNarrow: true }));
  } finally {
    if (shots) writeFileSync(path.join(shots, "measurements.json"), JSON.stringify(measurements, null, 2) + "\n");
  }

  for (const { name, before, open, closed } of results) {
    const expectedAgent = ["wide", "medium", "restored"].includes(name);
    assert.equal(Boolean(before.agent), expectedAgent, `${name}: initial Agent presence`);
    assert.ok(before.center.width >= 896, `${name}: center meets reading budget`);
    assert.ok(before.theory.width >= 392 && before.code.width >= 480, `${name}: both reading panes must fit`);
    assert.equal(before.rail?.width, 24, `${name}: connector rail`);
    assert.equal(before.footer?.height, 32, `${name}: stable footer`);
    assert.equal(before.switch, null, `${name}: split needs no single-pane switch`);
    assert.deepEqual(open, before, `${name}: opening settings changed the workspace layout`);
    assert.deepEqual(closed, before, `${name}: closing settings changed the workspace layout`);
  }
  const restored = results.find(({ name }) => name === "restored").before;
  assert.ok(Math.abs(restored.agent.width - 380) <= 2, `restored Agent width ${restored.agent.width}`);
  for (const pane of ["theory", "code", "agent"]) {
    assert.deepEqual(restored[pane], custom[pane], `${pane} rectangle must return to the pre-960 380px layout`);
  }
  console.log("Settings preserves layout, focus trap, and scroll across all seven cases; a 380px Agent returns after 960→1440.");
}
