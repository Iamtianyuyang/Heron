import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { seedRegionFrameFixture } from "./frame-fixture.mjs";

// Real-window coverage for issue #5: the grouped theory and code selection
// menus, their AI submenus, the AI partition scope submenu, note/link actions,
// and both the 1440 and 960 layouts. The fixture is the shared DDPM project
// with saved regions and links, so every menu acts on real registry data.
export default async function run({ page, setViewport, shot, sleep }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1", "Use an isolated project and application data directory");
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(shots, "Set HERON_E2E_SHOTS");
  mkdirSync(shots, { recursive: true });

  const root = seedRegionFrameFixture();
  await page.reload();
  await sleep(700);
  await openWorkspace(page);
  await setViewport(1440, 900);
  await page.waitForTimeout(400);
  await openPair(page);

  const results = { root, steps: [], consoleErrors: [] };
  page.on("console", (message) => {
    if (message.type() === "error") results.consoleErrors.push(message.text());
  });
  page.on("pageerror", (error) => results.consoleErrors.push(String(error)));
  const save = () =>
    writeFileSync(path.join(shots, "issue5-menus.json"), JSON.stringify(results, null, 2));
  save();

  const passage = "DDPM learns to reverse a gradual noising process.";

  // Theory selection menu: grouped basics, associations, AI intents, note.
  await selectTheoryPassage(page, passage);
  await page.keyboard.press("Shift+F10");
  await page.waitForSelector('[role="menu"]', { timeout: 10000 });
  const theoryLabels = await menuLabels(page);
  assert.deepEqual(theoryLabels, [
    "复制选区",
    "创建理论区域",
    "关联代码",
    "查找对应实现",
    "编辑区域",
    "拆分区域",
    "定位关联代码",
    "编辑关联",
    "解除关联",
    "AI 解读",
    "发送至 Agent",
    "添加笔记",
  ]);
  assertMenuInsideViewport(await menuBox(page), "theory menu at 1440");
  await shot(path.join(shots, "issue5-theory-menu-1440.png"));

  await page.getByRole("menuitem", { name: "AI 解读", exact: true }).click();
  await page.waitForSelector(".context-submenu", { timeout: 5000 });
  const theoryIntents = await submenuLabels(page);
  assert.deepEqual(theoryIntents, [
    "解释理论",
    "推导公式",
    "解释符号与变量",
    "生成伪代码",
    "对照代码实现",
  ]);
  assertMenuInsideViewport(await submenuBox(page), "theory AI submenu at 1440");
  await shot(path.join(shots, "issue5-theory-ai-1440.png"));
  results.steps.push({ step: "theory-menu", labels: theoryLabels, intents: theoryIntents });
  save();
  await closeMenus(page);

  // Note action reuses the existing region summary form; close without saving.
  await selectTheoryPassage(page, passage);
  await page.keyboard.press("Shift+F10");
  await page.waitForSelector('[role="menu"]', { timeout: 10000 });
  await page.getByRole("menuitem", { name: "添加笔记", exact: true }).click();
  await page.waitForSelector(".region-card", { timeout: 5000 });
  const noteDialog = await page.evaluate(() => ({
    title: document.querySelector(".region-card-header h2")?.textContent?.trim() ?? "",
    summary: document.querySelector(".region-card textarea")?.value ?? "",
  }));
  assert.equal(noteDialog.title, "编辑原理区域");
  results.steps.push({ step: "note", ...noteDialog });
  await shot(path.join(shots, "issue5-note-1440.png"));
  await page.locator(".region-card .region-dialog-close").click();
  await page.waitForSelector(".region-card", { state: "detached", timeout: 5000 });

  // Jump to the linked code through the theory menu, then open the code menu
  // with the keyboard on a real Monaco selection.
  await selectTheoryPassage(page, passage);
  await page.keyboard.press("Shift+F10");
  await page.waitForSelector('[role="menu"]', { timeout: 10000 });
  await page.getByRole("menuitem", { name: "定位关联代码", exact: true }).click();
  await page.waitForFunction(
    () => [...document.querySelectorAll(".view-line")].some((line) => line.textContent?.replace(/ /g, " ").includes("def train_ddpm(")),
    undefined,
    { timeout: 15000 },
  );
  await sleep(500);
  const codeLine = page.locator(".view-line", { hasText: "def train_ddpm(" }).first();
  const lineBox = await codeLine.boundingBox();
  assert.ok(lineBox, "the linked code line should be visible after 定位关联代码");
  await page.mouse.click(lineBox.x + 140, lineBox.y + lineBox.height / 2);
  await page.keyboard.down("Shift");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.up("Shift");
  await page.waitForTimeout(250);
  await page.keyboard.press("Shift+F10");
  await page.waitForSelector('[role="menu"]', { timeout: 10000 });
  const codeLabels = await menuLabels(page);
  assert.deepEqual(codeLabels, [
    "复制代码",
    "复制代码与位置",
    "定位对应理论",
    "编辑关联",
    "解除关联",
    "关联理论 / 检索候选",
    "AI 解读",
    "发送至 Agent",
    "添加笔记",
  ]);
  assertMenuInsideViewport(await menuBox(page), "code menu at 1440");
  await shot(path.join(shots, "issue5-code-menu-1440.png"));

  await page.getByRole("menuitem", { name: "AI 解读", exact: true }).click();
  await page.waitForSelector(".context-submenu", { timeout: 5000 });
  const codeIntents = await submenuLabels(page);
  assert.deepEqual(codeIntents, [
    "解释代码",
    "还原数学公式",
    "分析算法流程",
    "时间与空间复杂度",
    "检查理论与实现是否一致",
  ]);
  assertMenuInsideViewport(await submenuBox(page), "code AI submenu at 1440");
  await shot(path.join(shots, "issue5-code-ai-1440.png"));
  results.steps.push({ step: "code-menu", labels: codeLabels, intents: codeIntents });
  save();
  await closeMenus(page);

  // AI partition submenu: whole document is available, the short selection is
  // not silently expanded, and the reason names the real character count.
  await selectTheoryPassage(page, passage);
  await page.locator(".doc-path-row button", { hasText: "更多" }).click();
  await page.waitForSelector('[role="menu"]', { timeout: 10000 });
  await page.getByRole("menuitem", { name: "AI 分区", exact: true }).click();
  await page.waitForSelector(".context-submenu", { timeout: 5000 });
  const partitionLabels = await submenuLabels(page);
  assert.deepEqual(partitionLabels, ["整篇文档", "仅当前选段"]);
  const selectionScope = page.getByRole("menuitem", { name: "仅当前选段", exact: true });
  assert.equal(await selectionScope.getAttribute("aria-disabled"), "true");
  const selectionReason = await page.evaluate(() => {
    const item = [...document.querySelectorAll("[data-context-subaction]")]
      .find((entry) => entry.querySelector(".context-menu-label")?.textContent === "仅当前选段");
    const id = item?.getAttribute("aria-describedby") ?? "";
    return document.getElementById(id)?.textContent?.trim() ?? "";
  });
  assert.match(selectionReason, /当前选区只有 \d+ 字，至少需要 200 字/);
  assertMenuInsideViewport(await submenuBox(page), "partition submenu at 1440");
  await shot(path.join(shots, "issue5-partition-1440.png"));
  results.steps.push({ step: "partition", labels: partitionLabels, reason: selectionReason });
  save();
  await closeMenus(page);

  // Narrow window: the grouped menu and its submenu stay inside the viewport.
  await setViewport(960, 760);
  await sleep(500);
  await selectTheoryPassage(page, passage);
  await page.keyboard.press("Shift+F10");
  await page.waitForSelector('[role="menu"]', { timeout: 10000 });
  assertMenuInsideViewport(await menuBox(page), "theory menu at 960");
  await shot(path.join(shots, "issue5-theory-menu-960.png"));
  await page.getByRole("menuitem", { name: "AI 解读", exact: true }).click();
  await page.waitForSelector(".context-submenu", { timeout: 5000 });
  assertMenuInsideViewport(await submenuBox(page), "theory AI submenu at 960");
  await shot(path.join(shots, "issue5-theory-ai-960.png"));
  results.steps.push({
    step: "narrow",
    menu: await menuBox(page),
    submenu: await submenuBox(page),
  });
  save();
  await closeMenus(page);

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
}

async function openPair(page) {
  for (const file of ["code/ddpm.py", "theory/ddpm.md"]) {
    const row = page.locator(`.explorer-row[data-path="${file}"]`);
    if (await row.count()) {
      await row.click();
    }
  }
  await page.waitForSelector(".theory-scroll .theory-region-mark", { timeout: 15000 });
  await page.waitForTimeout(400);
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

async function menuLabels(page) {
  return page.$$eval('[role="menuitem"] .context-menu-label', (labels) => labels.map((label) => label.textContent));
}

async function submenuLabels(page) {
  return page.$$eval(".context-submenu [data-context-subaction] .context-menu-label", (labels) => labels.map((label) => label.textContent));
}

async function menuBox(page) {
  return page.evaluate(() => {
    const menu = document.querySelector('[role="menu"]:not(.context-submenu)');
    if (!menu) return null;
    const rect = menu.getBoundingClientRect();
    return { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom, width: rect.width, height: rect.height, viewportWidth: innerWidth, viewportHeight: innerHeight };
  });
}

async function submenuBox(page) {
  return page.evaluate(() => {
    const menu = document.querySelector(".context-submenu");
    if (!menu) return null;
    const rect = menu.getBoundingClientRect();
    return { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom, width: rect.width, height: rect.height, viewportWidth: innerWidth, viewportHeight: innerHeight };
  });
}

function assertMenuInsideViewport(box, name) {
  assert.ok(box, `${name} should render`);
  const tolerance = 1;
  assert.ok(box.left >= 8 - tolerance, `${name} left edge ${box.left} stays inside`);
  assert.ok(box.top >= 8 - tolerance, `${name} top edge ${box.top} stays inside`);
  assert.ok(box.right <= box.viewportWidth - 8 + tolerance, `${name} right edge ${box.right} stays inside ${box.viewportWidth}`);
  assert.ok(box.bottom <= box.viewportHeight - 8 + tolerance, `${name} bottom edge ${box.bottom} stays inside ${box.viewportHeight}`);
}

async function closeMenus(page) {
  for (let attempt = 0; attempt < 3; attempt += 1) {
    if ((await page.locator('[role="menu"]').count()) === 0) {
      return;
    }
    await page.keyboard.press("Escape");
    await page.waitForTimeout(120);
  }
  await page.waitForSelector('[role="menu"]', { state: "detached", timeout: 5000 });
}
