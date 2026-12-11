import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { seedRegionFrameFixture } from "./frame-fixture.mjs";

// Captures the start screen and the split workspace at 1440 and 960 CSS
// pixels for before/after visual review. Run it against an isolated desktop
// instance whose recent project is a disposable DDPM copy. With
// HERON_SEED_FRAMES=1 it also writes the shared region/link fixture.
export default async function run({ page, setViewport, shot, sleep }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1", "Use an isolated project and application data directory");
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(shots, "Set HERON_E2E_SHOTS");
  mkdirSync(shots, { recursive: true });
  const prefix = process.env.HERON_VISUAL_PREFIX ?? "workspace";

  if (process.env.HERON_SEED_FRAMES === "1") {
    seedRegionFrameFixture();
    await page.reload();
    await sleep(500);
  }
  await page.evaluate(() => {
    localStorage.removeItem("heron.unified-workspace-hint");
    localStorage.removeItem("heron.workmode");
  });
  await page.reload();
  await sleep(600);

  const recent = page.locator(".start-screen .recent-row").first();
  const workspace = page.locator(".unified-workspace");
  await recent.or(workspace).waitFor({ timeout: 30000 });
  if (await recent.isVisible()) {
    await setViewport(1440, 900);
    await sleep(400);
    await shot(`${shots}/${prefix}-start-1440.png`);
    await setViewport(960, 760);
    await sleep(300);
    await shot(`${shots}/${prefix}-start-960.png`);
    await recent.click();
  }
  await workspace.waitFor({ timeout: 30000 });
  await sleep(800);

  const shotWidths = async (suffix) => {
    for (const [width, height] of [[1440, 900], [960, 760]]) {
      await setViewport(width, height);
      await sleep(450);
      await shot(`${shots}/${prefix}-${suffix}-${width}.png`);
    }
  };

  const hintClose = page.getByRole("button", { name: "关闭分栏使用提示" });
  if (await hintClose.count()) {
    await hintClose.click();
    await sleep(200);
  }
  const agent = page.locator(".agent-panel");
  if (await agent.isVisible()) {
    await page.getByRole("button", { name: "显示或隐藏 Coding Agent" }).click();
    await agent.waitFor({ state: "detached" });
  }
  const theoryMode = page.getByRole("button", { name: "显示理论文档", exact: true });
  if (await theoryMode.isVisible()) await theoryMode.click();
  const expandCode = page.getByRole("button", { name: "在分栏工具栏展开代码窗格" });
  const expandTheory = page.getByRole("button", { name: "在分栏工具栏展开理论窗格" });
  if (await expandCode.count()) await expandCode.click();
  if (await expandTheory.count()) await expandTheory.click();

  // The left navigation auto-hides below 1200px, so reveal the tree wide first.
  await setViewport(1440, 900);
  await sleep(400);
  const codeRow = page.locator('.explorer-row[data-path="code/ddpm.py"]');
  await codeRow.waitFor({ timeout: 15000 });
  await codeRow.click();
  const theoryRow = page.locator('.explorer-row[data-path="theory/ddpm.md"]');
  if (await theoryRow.count()) await theoryRow.click();
  await sleep(800);

  await setViewport(1440, 900);
  await sleep(450);
  await page.evaluate(() => {
    const scroll = document.querySelector(".theory-scroll");
    if (scroll) scroll.scrollTop = Math.max(0, scroll.scrollHeight * 0.12);
  });
  await sleep(500);
  await shotWidths("workspace");

  const regionsTrigger = page.locator('[aria-controls="doc-regions-panel"]');
  if (await regionsTrigger.count()) {
    await regionsTrigger.click();
    await page.locator("#doc-regions-panel").waitFor();
    await setViewport(1440, 900);
    await sleep(350);
    await shot(`${shots}/${prefix}-regions-1440.png`);
    await setViewport(960, 760);
    await sleep(350);
    await shot(`${shots}/${prefix}-regions-960.png`);
    await regionsTrigger.click();
  }

  const reviewTrigger = page.locator('[aria-controls="doc-links-panel"]');
  if (await reviewTrigger.count()) {
    await reviewTrigger.click();
    await page.locator("#doc-links-panel").waitFor();
    await setViewport(1440, 900);
    await sleep(350);
    await shot(`${shots}/${prefix}-links-1440.png`);
    await reviewTrigger.click();
  }
}
