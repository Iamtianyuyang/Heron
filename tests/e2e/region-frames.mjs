import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { seedRegionFrameFixture } from "./frame-fixture.mjs";

// Real-window coverage for the region-frame linkage: frames, tint, handles,
// persisted padding, hover pairing, stale links, and the 1440/960 widths.
export default async function run({ page, setViewport, shot, sleep }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1", "Use an isolated project and application data directory");
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(shots, "Set HERON_E2E_SHOTS");
  mkdirSync(shots, { recursive: true });

  const root = seedRegionFrameFixture();
  await page.evaluate(() => {
    for (const key of Object.keys(localStorage)) {
      if (key.startsWith("heron.region-frames")) {
        localStorage.removeItem(key);
      }
    }
  });
  await page.reload();
  await sleep(600);
  await openWorkspace(page);

  const results = { root, steps: [], storageKey: null, consoleErrors: [] };
  page.on("console", (message) => {
    if (message.type() === "error") results.consoleErrors.push(message.text());
  });
  page.on("pageerror", (error) => results.consoleErrors.push(String(error)));
  const save = () =>
    writeFileSync(path.join(shots, "region-frames.json"), JSON.stringify(results, null, 2));
  save();

  await setViewport(1440, 900);
  await sleep(400);
  await selectPair(page);
  await revealRegion(page, "reg_forward");
  await page.mouse.move(20, 20);
  await page.waitForSelector('.region-frame.is-theory[data-region-id="reg_forward"]', { timeout: 15000 });
  await page.waitForSelector('.region-frame.is-code[data-link-id="lnk_forward"]', { timeout: 15000 });
  await sleep(350);
  await shot(path.join(shots, "region-frames-1440.png"));

  const first = await frameState(page);
  assert.ok(first.theory, "the live theory region should have a frame");
  assert.ok(first.code, "the linked code range should have a frame");
  assert.ok(first.theory.tint.a > 0 && first.theory.tint.a < 0.2, `frame tint stays translucent: ${JSON.stringify(first.theory.tint)}`);
  assert.ok(first.code.tint.a > 0 && first.code.tint.a < 0.2, `code tint stays translucent: ${JSON.stringify(first.code.tint)}`);
  assert.ok(first.connectors >= 1, "a live pair should draw a connector");
  assert.deepEqual(first.brackets, [["0px", "2px"], ["2px", "0px"]], "block facing edges use the 2px visual standard");
  assert.ok(first.theory.tone);
  assert.equal(first.code.tone, first.theory.tone, "a connected pair shares one tone");
  assert.equal(first.grip, "0", "selection alone should not show resize controls");
  results.steps.push({ step: "frames", ...first });
  save();

  // Hover the theory frame; the pair's code frame and connector must activate.
  await page.mouse.move(first.theory.box.left + first.theory.box.width / 2, first.theory.box.top + first.theory.box.height / 2);
  await page.waitForFunction(
    () =>
      document.querySelectorAll(".unified-connectors path.is-active").length > 0 &&
      Boolean(document.querySelector('.region-frame.is-code[data-link-id="lnk_forward"].is-active')),
    undefined,
    { timeout: 5000 },
  );
  await sleep(250);
  assert.equal((await frameState(page)).grip, "1");
  await shot(path.join(shots, "region-frames-hover.png"));
  results.steps.push({ step: "hover", active: await page.evaluate(() => document.querySelectorAll(".unified-connectors path.is-active").length) });
  save();

  // Drag the south-east handle; the frame grows and the padding lands in storage.
  const handle = page.locator('.region-frame.is-theory[data-region-id="reg_forward"] .region-frame-handle.is-se');
  const handleBox = await handle.boundingBox();
  assert.ok(handleBox, "the active frame should expose its handles");
  const beforeDrag = await frameState(page);
  await page.mouse.move(handleBox.x + handleBox.width / 2, handleBox.y + handleBox.height / 2);
  await page.mouse.down();
  await page.mouse.move(handleBox.x + handleBox.width / 2 + 28, handleBox.y + handleBox.height / 2 + 14, { steps: 6 });
  await page.mouse.up();
  await sleep(500);

  const resized = await frameState(page);
  assert.ok(
    resized.theory.box.width > beforeDrag.theory.box.width + 10 &&
      resized.theory.box.height > beforeDrag.theory.box.height + 5,
    `dragging should grow the frame: ${beforeDrag.theory.box.width}x${beforeDrag.theory.box.height} -> ${resized.theory.box.width}x${resized.theory.box.height}`,
  );
  const stored = await readStorage(page);
  results.steps.push({ step: "drag", before: beforeDrag.theory.box, after: resized.theory.box, stored });
  save();
  assert.ok(stored && stored.key, "the drag should persist frame padding");
  assert.equal(stored.value["region:reg_forward"]?.right, 40, "right padding grows by the drag distance");
  assert.equal(stored.value["region:reg_forward"]?.bottom, 24, "bottom padding grows by the drag distance");

  // Reload: the saved padding returns for the same project.
  await page.reload();
  await sleep(700);
  await openWorkspace(page);
  await setViewport(1440, 900);
  await sleep(300);
  await selectPair(page);
  await revealRegion(page, "reg_forward");
  await page.waitForSelector('.region-frame.is-theory[data-region-id="reg_forward"]', { timeout: 15000 });
  await sleep(350);
  const reopened = await frameState(page);
  assert.ok(
    Math.abs(reopened.theory.box.width - resized.theory.box.width) <= 2 &&
      Math.abs(reopened.theory.box.height - resized.theory.box.height) <= 2,
    `frame size should survive a reload: ${JSON.stringify(reopened.theory.box)} vs ${JSON.stringify(resized.theory.box)}`,
  );
  results.steps.push({ step: "reload", box: reopened.theory.box });
  await shot(path.join(shots, "region-frames-restored.png"));
  save();

  // Aggregated offscreen links: several tone families share one neutral marker,
  // and the picker reaches every target instead of only the first.
  await page.evaluate(() => {
    const scroller = document.querySelector(".theory-scroll");
    if (scroller) scroller.scrollTop = scroller.scrollHeight;
  });
  await sleep(700);
  const aggregate = page.locator(".unified-edge-stack.is-top .unified-edge-hint:not(.is-file)").first();
  await aggregate.waitFor({ timeout: 10000 });
  const aggregateState = await page.evaluate(() => {
    const hint = document.querySelector(".unified-edge-stack.is-top .unified-edge-hint:not(.is-file)");
    return {
      mixed: hint?.querySelector(".unified-edge-dot")?.classList.contains("is-mixed") ?? false,
      count: hint?.querySelector(".unified-edge-count")?.textContent?.trim() ?? "",
      label: hint?.getAttribute("aria-label") ?? "",
    };
  });
  assert.equal(aggregateState.mixed, true, `mixed tones must use the neutral marker: ${JSON.stringify(aggregateState)}`);
  assert.ok(Number(aggregateState.count) >= 2, `the marker should count grouped targets: ${aggregateState.count}`);
  await aggregate.click();
  await page.waitForSelector(".unified-hint-picker", { timeout: 5000 });
  const targetCount = await page.locator(".unified-hint-picker .unified-hint-target").count();
  assert.ok(targetCount >= 2, "the picker lists every aggregated target");
  await shot(path.join(shots, "region-hints-1440.png"));
  await page.keyboard.press("Escape");
  await page.waitForSelector(".unified-hint-picker", { state: "detached", timeout: 5000 });

  const scrollBefore = await page.evaluate(() => document.querySelector(".theory-scroll")?.scrollTop ?? 0);
  await aggregate.click();
  await page.waitForSelector(".unified-hint-picker", { timeout: 5000 });
  await page.locator(".unified-hint-picker .unified-hint-target").nth(1).click();
  await page.waitForSelector(".unified-hint-picker", { state: "detached", timeout: 5000 });
  await sleep(700);
  const scrollAfter = await page.evaluate(() => document.querySelector(".theory-scroll")?.scrollTop ?? 0);
  assert.ok(scrollAfter < scrollBefore, `picking another target should relocate: ${scrollBefore} -> ${scrollAfter}`);
  results.steps.push({ step: "aggregate", ...aggregateState, targets: targetCount, scrollBefore, scrollAfter });
  save();

  // Stale links keep a dashed theory outline and draw no code frame or line.
  await revealRegion(page, "reg_stale");
  await page.waitForSelector('.region-frame.is-theory[data-region-id="reg_stale"]', { timeout: 15000 });
  await sleep(250);
  const stale = await page.evaluate(() => ({
    dashed: document.querySelector('.region-frame.is-theory[data-region-id="reg_stale"]')?.classList.contains("is-dashed") ?? false,
    codeFrames: document.querySelectorAll('.region-frame.is-code[data-link-id="lnk_stale"]').length,
    paths: document.querySelectorAll(".unified-connectors path").length,
  }));
  assert.equal(stale.dashed, true, "a stale pair should stay dashed in the theory pane");
  assert.equal(stale.codeFrames, 0, "a stale pair should not outline code");
  await shot(path.join(shots, "region-frames-stale.png"));
  results.steps.push({ step: "stale", ...stale, connectors: stale.paths });
  save();

  // Narrow window: frames and the connector survive the constrained split.
  await setViewport(960, 760);
  await sleep(450);
  await revealRegion(page, "reg_forward");
  await page.waitForSelector('.region-frame.is-theory[data-region-id="reg_forward"]', { timeout: 15000 });
  await sleep(400);
  const narrow = await frameState(page);
  assert.ok(narrow.theory && narrow.code, "frames stay visible at 960");
  assert.ok(narrow.connectors >= 1, "the connector stays visible at 960");
  await shot(path.join(shots, "region-frames-960.png"));
  results.steps.push({ step: "narrow", ...narrow });
  save();

  assert.deepEqual(results.consoleErrors, [], `unexpected browser console errors: ${results.consoleErrors.join("; ")}`);
}

async function openWorkspace(page) {
  const recent = page.locator(".start-screen .recent-row").first();
  const workspace = page.locator(".unified-workspace");
  await recent.or(workspace).waitFor({ timeout: 30000 });
  if (await recent.isVisible()) {
    await recent.click();
  }
  await workspace.waitFor({ timeout: 30000 });
  await page.locator(".unified-workspace").waitFor({ timeout: 30000 });
}

async function selectPair(page) {
  const code = page.locator('.explorer-row[data-path="code/ddpm.py"]');
  if (await code.count()) {
    await code.click();
  }
  const theory = page.locator('.explorer-row[data-path="theory/ddpm.md"]');
  if (await theory.count()) {
    await theory.click();
  }
  await page.waitForSelector(".theory-scroll .theory-region-mark", { timeout: 15000 });
}

async function revealRegion(page, regionId) {
  await page.evaluate((id) => {
    const mark = document.querySelector(`.theory-region-mark[data-region-id="${id}"]`);
    mark?.scrollIntoView({ block: "center" });
  }, regionId);
  await page.waitForTimeout(500);
}

async function frameState(page) {
  return page.evaluate(() => {
    const box = (element) => {
      const rect = element.getBoundingClientRect();
      return {
        left: Math.round(rect.left * 10) / 10,
        top: Math.round(rect.top * 10) / 10,
        width: Math.round(rect.width * 10) / 10,
        height: Math.round(rect.height * 10) / 10,
      };
    };
    const alpha = (color) => {
      const slash = color.match(/\/\s*([\d.]+)\s*\)/);
      if (slash) return Number.parseFloat(slash[1]);
      const match = color.match(/rgba?\(([^)]+)\)/);
      if (!match) return 0;
      const parts = match[1].split(",").map((part) => Number.parseFloat(part.trim()));
      return parts.length > 3 ? parts[3] : 1;
    };
    const theory = document.querySelector('.region-frame.is-theory[data-region-id="reg_forward"]');
    const code = document.querySelector('.region-frame.is-code[data-link-id="lnk_forward"]');
    const style = theory ? getComputedStyle(theory) : null;
    const codeStyle = code ? getComputedStyle(code) : null;
    return {
      viewport: { width: innerWidth, height: innerHeight, dpr: devicePixelRatio },
      brackets: [theory, code].filter(Boolean).map(frame => {
        const bracket = getComputedStyle(frame, "::after");
        return [bracket.borderLeftWidth, bracket.borderRightWidth];
      }),
      grip: theory && getComputedStyle(theory.querySelector(".region-frame-handle")).opacity,
      theory: theory
        ? {
            box: box(theory),
            classes: [...theory.classList],
            tone: style.getPropertyValue("--block-tone").trim(),
            tint: { color: style.backgroundColor, a: alpha(style.backgroundColor) },
            border: style.borderTopColor,
            handles: theory.querySelectorAll(".region-frame-handle").length,
          }
        : null,
      code: code
        ? {
            box: box(code),
            classes: [...code.classList],
            tone: codeStyle.getPropertyValue("--block-tone").trim(),
            tint: { color: codeStyle.backgroundColor, a: alpha(codeStyle.backgroundColor) },
            handles: code.querySelectorAll(".region-frame-handle").length,
          }
        : null,
      connectors: document.querySelectorAll(".unified-connectors path").length,
      activeConnectors: document.querySelectorAll(".unified-connectors path.is-active").length,
      storage: Object.keys(localStorage).filter((key) => key.startsWith("heron.region-frames:")),
    };
  });
}

async function readStorage(page) {
  return page.evaluate(() => {
    const key = Object.keys(localStorage).find((entry) => entry.startsWith("heron.region-frames:"));
    if (!key) return null;
    try {
      return { key, value: JSON.parse(localStorage.getItem(key) ?? "{}") };
    } catch {
      return { key, value: {} };
    }
  });
}
