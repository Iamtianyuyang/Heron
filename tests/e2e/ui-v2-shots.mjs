import assert from "node:assert/strict";
import { mkdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { seedRegionFrameFixture } from "./frame-fixture.mjs";

// Captures the two candidate skins for visual review in the real Tauri window:
// start screen, split workspace with region frames and connectors, the 960
// layout, and the theory selection menu. All eight images are DPR 1.
export default async function run({ page, setViewport, shot, sleep }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1", "Use an isolated project and application data directory");
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(shots, "Set HERON_E2E_SHOTS");
  const out = path.join(shots, "ui-v2");
  mkdirSync(path.join(out, "paper"), { recursive: true });
  mkdirSync(path.join(out, "console"), { recursive: true });

  seedRegionFrameFixture();
  const times = recentTimes();
  await page.evaluate((entries) => {
    localStorage.setItem("heron.recent-opened", JSON.stringify(entries));
  }, times);
  await page.reload();
  await sleep(700);

  await captureSkin("paper");
  await closeProject(page);
  await captureSkin("console");

  async function captureSkin(theme) {
    await page.evaluate((name) => {
      localStorage.setItem("heron.theme", name);
      localStorage.removeItem("heron.unified-workspace-hint");
      localStorage.removeItem("heron.workmode");
    }, theme);
    await page.reload();
    await sleep(800);
    await page.evaluate(() => document.fonts.ready);
    await setViewport(1440, 900);
    await sleep(500);

    const start = page.locator(".start-screen");
    await start.waitFor({ timeout: 30000 });
    await shot(path.join(out, theme, "start-recent-1440.png"));

    const recent = page.locator(".start-screen .recent-row").first();
    assert.ok(await recent.isVisible(), `${theme}: the seeded project should be the first recent row`);
    await recent.click();
    const workspace = page.locator(".unified-workspace");
    await workspace.waitFor({ timeout: 30000 });
    await sleep(800);

    const hintClose = page.getByRole("button", { name: "关闭分栏使用提示" });
    if (await hintClose.count()) {
      await hintClose.click();
      await sleep(150);
    }
    const agent = page.locator(".agent-panel");
    if (await agent.isVisible()) {
      await page.getByRole("button", { name: "显示或隐藏 Coding Agent" }).click();
      await agent.waitFor({ state: "detached" });
    }

    for (const file of ["code/ddpm.py", "theory/ddpm.md"]) {
      const row = page.locator(`.explorer-row[data-path="${file}"]`);
      if (await row.count()) {
        await row.click();
      }
    }
    await page.waitForSelector(".theory-scroll .doc-markdown", { timeout: 20000 });
    await sleep(700);

    await scrollCodeToForwardLink(page, sleep);
    await page.evaluate(() => {
      const scroll = document.querySelector(".theory-scroll");
      if (scroll) scroll.scrollTop = Math.round(scroll.scrollHeight * 0.32);
    });
    await sleep(600);
    const theoryTab = page.locator(".region-frame.is-theory .region-frame-tab").first();
    if (await theoryTab.count()) {
      await theoryTab.click();
      await sleep(600);
    }
    const theoryFrames = await page.locator(".region-frame.is-theory").count();
    const codeFrames = await page.locator(".region-frame.is-code").count();
    assert.ok(theoryFrames >= 2, `${theme}: expected at least two theory frames, saw ${theoryFrames}`);
    assert.ok(codeFrames >= 1, `${theme}: expected a visible code frame, saw ${codeFrames}`);
    assert.equal(
      await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
      true,
      `${theme}: the 1440 workspace must not scroll horizontally`,
    );
    await setViewport(1440, 900);
    await sleep(500);
    const wideChrome = await page.evaluate(() => {
      const toolbar = document.querySelector(".unified-toolbar");
      const output = document.querySelector(".output-panel");
      return {
        toolbar: toolbar ? getComputedStyle(toolbar).display : "none",
        output: output ? getComputedStyle(output).display : "none",
      };
    });
    assert.equal(wideChrome.toolbar, "none", `${theme}: no floating toolbar band at 1440`);
    assert.equal(wideChrome.output, "none", `${theme}: no empty output band`);
    await shot(path.join(out, theme, "workspace-region-frames-1440.png"));

    await setViewport(960, 760);
    await sleep(600);
    await page.evaluate(() => {
      const scroll = document.querySelector(".theory-scroll");
      const frame = document.querySelector(".region-frame.is-theory");
      if (!scroll || !frame) return;
      const top = frame.getBoundingClientRect().top - scroll.getBoundingClientRect().top;
      scroll.scrollTop = Math.max(0, scroll.scrollTop + top - 64);
    });
    await sleep(500);
    assert.equal(
      await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
      true,
      `${theme}: the 960 workspace must not scroll horizontally`,
    );
    assert.equal(await page.locator(".unified-pane:visible").count(), 1, `${theme}: one pane at 960`);
    assert.ok(await page.locator(".unified-view-switch").isVisible(), `${theme}: pane switch at 960`);
    assert.ok((await page.locator(".region-frame.is-theory").count()) >= 1, `${theme}: frames at 960`);
    assert.equal(
      await page.evaluate(() => getComputedStyle(document.querySelector(".unified-toolbar")).display),
      "flex",
      `${theme}: compact toolbar at 960`,
    );
    await shot(path.join(out, theme, "workspace-region-frames-960.png"));

    await setViewport(1440, 900);
    await sleep(600);
    await selectTheoryPassage(page, "DDPM learns to reverse a gradual noising process.");
    await page.keyboard.press("Shift+F10");
    await page.waitForSelector('[role="menu"]', { timeout: 10000 });
    await sleep(250);
    const menu = await page.evaluate(() => {
      const element = document.querySelector('[role="menu"]');
      if (!element) return null;
      const rect = element.getBoundingClientRect();
      return { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom, width: rect.width, height: rect.height };
    });
    assert.ok(menu && menu.right <= 1440 - 8 && menu.bottom <= 900 - 8, `${theme}: menu inside the viewport`);
    await shot(path.join(out, theme, "theory-selection-menu-1440.png"));
    await page.keyboard.press("Escape");
    await sleep(200);
  }
}

async function closeProject(page) {
  const switcher = page.locator("#project-switcher-button");
  if (!(await switcher.count())) {
    return;
  }
  await switcher.click();
  await page.getByRole("menuitem", { name: "关闭项目" }).click();
  await page.locator(".start-screen").waitFor({ timeout: 20000 });
  await page.waitForTimeout(400);
}

function recentTimes() {
  const dataDir = process.env.HERON_DATA_DIR;
  assert.ok(dataDir, "HERON_DATA_DIR is required");
  const rootsPath = path.join(path.dirname(dataDir), "ui-v2-roots.json");
  const roots = JSON.parse(readFileSync(rootsPath, "utf8"));
  assert.ok(roots.length >= 4, "HERON_SEED_UI_V2 must add three extra recent projects");
  const now = Date.now();
  const times = {};
  roots.forEach((item, index) => {
    times[normalize(item.root)] =
      index === 0 ? now - 1000 * 60 * 42 : now - 1000 * 60 * (60 * 5 + (index - 1) * 60 * 26);
  });
  return times;
}

function normalize(root) {
  return root.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
}

async function scrollCodeToForwardLink(page, sleep) {
  const scroller = page.locator("#unified-code-pane .monaco-scrollable-element").first();
  await scroller.waitFor({ timeout: 15000 });
  await scroller.hover();
  // Three wheel steps land near line 110, where the 105-123 frame is on
  // screen together with several theory regions.
  for (let step = 0; step < 3; step += 1) {
    await page.mouse.wheel(0, 700);
    await sleep(220);
  }
  for (let attempt = 0; attempt < 6; attempt += 1) {
    if ((await page.locator(".region-frame.is-code").count()) > 0) {
      return;
    }
    await page.mouse.wheel(0, 260);
    await sleep(220);
  }
}

async function selectTheoryPassage(page, needle) {
  const found = await page.evaluate((text) => {
    const container = document.querySelector(".theory-scroll .doc-markdown");
    if (!container) return false;
    const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT);
    let node = null;
    while (walker.nextNode()) {
      if (walker.currentNode.textContent?.includes(text)) {
        node = walker.currentNode;
        break;
      }
    }
    if (!node?.textContent) return false;
    const start = node.textContent.indexOf(text);
    const range = document.createRange();
    range.setStart(node, start);
    range.setEnd(node, start + text.length);
    range.startContainer.parentElement?.scrollIntoView({ block: "center" });
    const selection = window.getSelection();
    selection?.removeAllRanges();
    selection?.addRange(range);
    document.querySelector(".theory-scroll")?.focus();
    return true;
  }, needle);
  assert.equal(found, true, `theory passage not found: ${needle}`);
  await page.waitForTimeout(250);
}
