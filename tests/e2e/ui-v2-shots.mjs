import assert from "node:assert/strict";
import { mkdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { seedRegionFrameFixture } from "./frame-fixture.mjs";

// Captures and checks the B 工作台 surface in the real Tauri window:
// start page, split workspace with paired region frames and connectors, the
// 960 split with compact pane heads, the selection menu, the review drawer,
// settings, the Agent panel's empty state, and a search empty state.
// Every image is DPR 1, at 1440x900 or 960x760.
export default async function run({ page, setViewport, shot, sleep }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1", "Use an isolated project and application data directory");
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(shots, "Set HERON_E2E_SHOTS");
  const out = path.join(shots, "ui-v2", "b");
  mkdirSync(out, { recursive: true });

  seedRegionFrameFixture();
  const times = recentTimes();
  await page.evaluate((entries) => {
    localStorage.setItem("heron.recent-opened", JSON.stringify(entries));
    localStorage.removeItem("heron.theme");
    localStorage.removeItem("heron.unified-workspace-hint");
    localStorage.removeItem("heron.workmode");
    localStorage.removeItem("heron.region-frames-enabled");
  }, times);
  await page.reload();
  await sleep(700);

  await setViewport(1440, 900);
  await sleep(400);
  assert.equal(
    await page.evaluate(() => devicePixelRatio),
    1,
    "the window must run at DPR 1",
  );
  await page.evaluate(() => document.fonts.ready);

  const start = page.locator(".start-screen");
  await start.waitFor({ timeout: 30000 });
  assert.ok(await page.locator(".start-anchor .start-wordmark").isVisible(), "start anchor is visible");
  await shot(path.join(out, "start-1440.png"));

  const recent = page.locator(".start-screen .recent-row").first();
  assert.ok(await recent.isVisible(), "the seeded project should be the first recent row");
  await recent.click();
  await page.locator(".unified-workspace").waitFor({ timeout: 30000 });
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

  // The adjacent training and gradient ranges share a paragraph. Navigate
  // to their boundary instead of assuming wheel deltas map to line numbers.
  await page.locator('.theory-region-mark[data-region-id="reg_draft"]').first().click();
  await page.waitForFunction(() => document.querySelectorAll(".unified-connectors path").length >= 2);
  await sleep(600);
  const theoryFrames = await page.locator(".region-frame.is-theory").count();
  const codeFrames = await page.locator(".region-frame.is-code").count();
  assert.ok(theoryFrames >= 2, `expected at least two theory frames, saw ${theoryFrames}`);
  assert.ok(codeFrames >= 1, `expected a visible code frame, saw ${codeFrames}`);
  const connectorCount = await page.locator(".unified-connectors path").count();
  assert.ok(connectorCount >= 2, `expected paired connectors, saw ${connectorCount}`);
  assert.equal(await page.locator(".region-frame-dot").count(), 0, "frame labels carry no dot");
  const frameLabels = await page.evaluate(() => {
    const nav = document.querySelector(".pair-nav");
    const label = nav?.querySelector(".region-frame-label");
    const range = nav?.querySelector(".region-frame-range");
    const title = nav?.querySelector(".pair-theory");
    if (!nav || !label || !range || !title) return null;
    const band = nav.getBoundingClientRect();
    const content = document.querySelectorAll(".theory-scroll, .monaco-editor, .unified-panes");
    return {
      label: label.textContent?.trim() ?? "",
      range: range.textContent?.trim() ?? "",
      title: title.textContent.trim(),
      transparent: getComputedStyle(label.parentElement).backgroundColor,
      insideBand: [label, range, title].every(el => {
        const box = el.getBoundingClientRect();
        return box.width > 0 && box.top >= band.top && box.bottom <= band.bottom;
      }) && [...content].every(el => el.getBoundingClientRect().top >= band.bottom - 1),
      emptyFrames: [...document.querySelectorAll(".region-frame")].every(el => !el.textContent.trim()),
      monoRange: getComputedStyle(range).fontFamily.toLowerCase().includes("mono"),
    };
  });
  assert.ok(frameLabels, "the code frame renders a name and a line range");
  assert.match(frameLabels.range, /^L\d+–L\d+$/);
  assert.equal(frameLabels.transparent, "rgba(0, 0, 0, 0)", "the frame label is not a pill");
  assert.equal(frameLabels.insideBand, true, "labels occupy their own row above both readers");
  assert.equal(frameLabels.emptyFrames, true, "no labels cover formulas or editor lines");
  assert.equal(frameLabels.label, "code/ddpm.py");
  assert.ok(frameLabels.title, "the navigation row names the theory region");
  assert.equal(frameLabels.monoRange, true, "the range uses the mono family");

  const pairTones = await page.evaluate(() => {
    const toneOf = (element) => getComputedStyle(element).getPropertyValue("--frame-tone").trim();
    const theory = new Map();
    document.querySelectorAll(".region-frame.is-theory").forEach((frame) => {
      theory.set(frame.getAttribute("data-region-id"), toneOf(frame));
    });
    return Array.from(document.querySelectorAll(".region-frame.is-code")).map((frame) => ({
      region: frame.getAttribute("data-region-id"),
      tone: toneOf(frame),
      expected: theory.get(frame.getAttribute("data-region-id")) ?? null,
    }));
  });
  assert.ok(pairTones.length > 0, "code frames are measurable");
  for (const pair of pairTones) {
    assert.equal(pair.expected, pair.tone, `pair ${pair.region} must use one tone on both sides`);
  }

  assert.equal(
    await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
    true,
    "the 1440 workspace must not scroll horizontally",
  );
  const wideChrome = await page.evaluate(() => {
    const toolbar = document.querySelector(".unified-toolbar");
    const output = document.querySelector(".output-panel");
    return {
      toolbar: toolbar ? getComputedStyle(toolbar).display : "none",
      output: output ? getComputedStyle(output).display : "none",
      panes: document.querySelectorAll(".unified-pane:not([style*='display: none'])").length,
    };
  });
  assert.equal(wideChrome.toolbar, "none", "no floating toolbar band at 1440");
  assert.equal(wideChrome.output, "none", "no empty output band");
  assert.equal(wideChrome.panes, 2, "both panes are visible at 1440");
  await shot(path.join(out, "workspace-1440.png"));

  await selectTheoryPassage(page, "DDPM learns to reverse a gradual noising process.");
  await page.keyboard.press("Shift+F10");
  await page.waitForSelector('[role="menu"]', { timeout: 10000 });
  await sleep(250);
  const menu = await page.evaluate(() => {
    const element = document.querySelector('[role="menu"]');
    if (!element) return null;
    const rect = element.getBoundingClientRect();
    return { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom, width: rect.width };
  });
  assert.ok(menu && menu.right <= 1440 - 8 && menu.bottom <= 900 - 8, "menu stays inside the viewport");
  await shot(path.join(out, "context-menu-1440.png"));
  await page.keyboard.press("Escape");
  await sleep(250);

  // Review drawer through the theory pane's own ⋯ menu.
  await page.locator("#unified-theory-pane .panel-more").click();
  await page.waitForSelector('[role="menu"]', { timeout: 10000 });
  await page.getByRole("menuitem", { name: /复核关联/ }).click();
  const drawer = page.locator(".doc-review-drawer");
  await drawer.waitFor({ timeout: 10000 });
  await sleep(350);
  await shot(path.join(out, "review-drawer-1440.png"));
  await page.getByRole("button", { name: "关闭复核" }).click();
  await drawer.waitFor({ state: "detached" });
  await sleep(250);

  // Settings dialog: a global surface, independent of any dock panel.
  await page.locator('.app-bar [aria-label="设置"]').click();
  const settings = page.locator(".agent-settings");
  await settings.waitFor({ timeout: 15000 });
  await sleep(350);
  await shot(path.join(out, "settings-1440.png"));
  await page.getByRole("button", { name: "关闭 Agent 设置" }).click();
  await settings.waitFor({ state: "detached" });
  await sleep(250);

  // Agent panel and its empty state.
  await page.getByRole("button", { name: "显示或隐藏 Coding Agent" }).click();
  await agent.waitFor({ timeout: 15000 });
  await sleep(500);
  assert.ok(await page.locator(".agent-empty").isVisible(), "the Agent panel shows its empty state");
  await shot(path.join(out, "agent-1440.png"));

  // A real search empty state.
  await page.keyboard.press("Control+k");
  const search = page.locator(".search-dialog");
  await search.waitFor({ timeout: 10000 });
  await page.locator(".search-dialog input").fill("zzz-no-such-project-file");
  await sleep(400);
  await shot(path.join(out, "empty-state-1440.png"));
  await page.keyboard.press("Escape");
  await search.waitFor({ state: "detached" });
  await sleep(250);

  if (await agent.isVisible()) {
    await page.getByRole("button", { name: "显示或隐藏 Coding Agent" }).click();
    await agent.waitFor({ state: "detached" });
  }

  // 960: navigation yields, both reading panes stay visible, and only the
  // pane in use keeps its full head.
  await setViewport(960, 760);
  await sleep(700);
  assert.ok(
    !(await page.locator(".explorer-panel").isVisible()),
    "the dark project tree hides below 1280",
  );
  assert.equal(await page.locator(".unified-pane:visible").count(), 2, "two panes at 960");
  assert.equal(
    await page.evaluate(() => getComputedStyle(document.querySelector(".unified-toolbar")).display),
    "none",
    "no single-pane toolbar at 960",
  );
  assert.ok((await page.locator(".unified-connectors path").count()) > 0, "connectors at 960");
  assert.ok((await page.locator(".region-frame.is-code").count()) > 0, "code frame at 960");
  assert.equal(
    await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
    true,
    "the 960 workspace must not scroll horizontally",
  );

  await page.locator("#unified-theory-pane .panel-head .source-path-text").click();
  await sleep(300);
  assert.ok(
    await page.locator("#unified-theory-pane .panel-action:not(.panel-more)").first().isVisible(),
    "the active theory head keeps its actions",
  );
  await page.locator("#unified-code-pane .panel-head .source-path-text").click();
  await sleep(300);
  assert.ok(
    !(await page.locator("#unified-theory-pane .panel-action:not(.panel-more)").first().isVisible()),
    "the inactive theory head hides its actions in ⋯",
  );
  assert.ok(
    await page.locator("#unified-theory-pane .panel-more").isVisible(),
    "the inactive head keeps its ⋯ menu",
  );
  await page.locator("#unified-theory-pane .panel-head .source-path-text").click();
  await sleep(300);
  await shot(path.join(out, "workspace-960.png"));

  // The start page at 960, then leave the app on it.
  const switcher = page.locator("#project-switcher-button");
  await switcher.click();
  await page.getByRole("menuitem", { name: "关闭项目" }).click();
  await page.locator(".start-screen").waitFor({ timeout: 20000 });
  await sleep(400);
  await shot(path.join(out, "start-960.png"));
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

async function selectTheoryPassage(page, needle) {
  await page.locator(".theory-scroll").focus();
  await page.locator('.theory-region-mark[data-region-id="reg_forward"]').first().scrollIntoViewIfNeeded();
  await page.waitForTimeout(400);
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
    const selection = window.getSelection();
    selection?.removeAllRanges();
    selection?.addRange(range);
    return true;
  }, needle);
  assert.equal(found, true, `theory passage not found: ${needle}`);
  assert.equal(await page.evaluate(() => window.getSelection()?.toString()), needle);
}
