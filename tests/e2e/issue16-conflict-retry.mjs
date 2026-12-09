import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";

export default async function run({ page, setViewport }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  const root = process.env.HERON_ISSUE16_PROJECT;
  const fixture = process.env.HERON_ISSUE16_BASE;
  assert.ok(shots && root && fixture, "Set HERON_E2E_SHOTS, HERON_ISSUE16_PROJECT and HERON_ISSUE16_BASE");
  assert.ok(path.resolve(root).startsWith(`${path.resolve("tmp/dev")}${path.sep}`));
  const registry = path.join(root, "theory/links.yaml");
  const base = readFileSync(fixture);
  const hash = () => createHash("sha256").update(readFileSync(registry)).digest("hex");
  const mtime = () => statSync(registry).mtimeMs;
  const candidate = page.locator(".source-theory-candidates");
  const notice = page.locator(".source-theory-candidates .source-context-notice");
  const results = {};

  async function openProject() {
    const recent = page.locator(".recent-row").first();
    const workspace = page.locator(".unified-workspace");
    await recent.or(workspace).first().waitFor({ timeout: 30000 });
    if (await recent.isVisible()) await recent.click();
    await workspace.waitFor();
    await page.waitForTimeout(700);
  }

  async function openCode() {
    const rows = page.locator(".explorer-row");
    if (!(await rows.count())) return;
    if (!(await page.locator('.explorer-row[data-path="code/ddpm.py"]').count())) {
      await page.evaluate(() => document.querySelector('.explorer-row[data-path="code"]')?.click());
    }
    await page.evaluate(() => document.querySelector('.explorer-row[data-path="code/ddpm.py"]')?.click());
    await page.waitForTimeout(400);
  }

  async function selectLines() {
    await page.locator("#unified-code-pane .monaco-editor").click({ position: { x: 150, y: 80 } });
    await page.keyboard.press("Control+Home");
    for (let index = 0; index < 20; index += 1) await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Home");
    for (let index = 0; index < 3; index += 1) await page.keyboard.press("Shift+ArrowDown");
    await page.waitForTimeout(200);
    assert.match(await page.locator("#unified-code-pane").innerText(), /已选 4 行/);
  }

  async function openCandidates() {
    await page.keyboard.press("Shift+F10");
    const item = page.locator(".context-menu-item", { hasText: "关联理论 / 检索候选" });
    await item.waitFor();
    await item.click();
    await candidate.waitFor();
    const select = candidate.locator("select");
    const option = await select.locator("option").evaluateAll(nodes => nodes.find(node => node.value)?.value ?? null);
    assert.ok(option);
    await select.selectOption(option);
    return option;
  }

  try {
  for (const [width, height] of [[1440, 900], [960, 640]]) {
    await setViewport(1440, 900);
    await page.waitForTimeout(300);
    writeFileSync(registry, base);
    await page.reload();
    await openProject();
    await page.locator("#project-switcher-button").click();
    await page.getByRole("menuitem", { name: "重置布局" }).click();
    await page.waitForTimeout(550);
    const help = page.getByRole("button", { name: "关闭分栏使用提示" });
    if (await help.isVisible()) await help.click();
    await openCode();
    await setViewport(width, height);
    await page.waitForTimeout(350);
    await selectLines();
    await openCandidates();

    const before = { hash: hash(), mtime: mtime(), regions: (readFileSync(registry, "utf8").match(/^- id: /gm) ?? []).length };
    const text = readFileSync(registry, "utf8").replace(/\r\n/g, "\n");
    const split = text.indexOf("\nlinks:");
    const regionText = text.slice(text.indexOf("regions:") + 9, split).trimEnd();
    const block = regionText.split(/\n(?=- id: )/).pop();
    const externalId = `reg_external_${Date.now()}`;
    const external = `- id: ${externalId}\n${block.split("\n").slice(1).join("\n").replace(/^(\s+)label:.*$/m, "$1label: 外部新增区域")}\n`;
    writeFileSync(registry, `${text.slice(0, split).trimEnd()}\n${external}links:${text.slice(split + "\nlinks:".length)}`);
    const afterExternal = { hash: hash(), mtime: mtime(), regions: before.regions + 1 };

    const button = candidate.getByRole("button", { name: "关联所选区域" });
    await button.click();
    await notice.waitFor();
    const firstText = await notice.innerText();
    assert.match(firstText, /外部改动已保留/);
    assert.match(firstText, /再次确认/);
    const firstBox = await notice.boundingBox();
    assert.ok(firstBox.width >= 120 && firstBox.height <= 90, JSON.stringify(firstBox));
    const hit = await page.evaluate(({ x, y }) => document.elementFromPoint(x, y)?.className ?? null, {
      x: firstBox.x + firstBox.width / 2,
      y: firstBox.y + firstBox.height / 2,
    });
    assert.match(String(hit), /source-context-notice/);
    await candidate.locator(".source-context-body").evaluate(el => { el.scrollTop = el.scrollHeight; });
    const scroll = await candidate.locator(".source-context-body").evaluate(el => ({
      scrollTop: el.scrollTop,
      scrollHeight: el.scrollHeight,
      clientHeight: el.clientHeight,
    }));
    assert.ok(scroll.scrollHeight > scroll.clientHeight, `candidate body does not overflow: ${JSON.stringify(scroll)}`);
    assert.ok(scroll.scrollTop > 0, `candidate body did not scroll: ${JSON.stringify(scroll)}`);
    const scrolledBox = await notice.boundingBox();
    assert.ok(scrolledBox && Math.abs(scrolledBox.y - firstBox.y) <= 1, JSON.stringify({ firstBox, scrolledBox }));
    assert.equal(await candidate.isVisible(), true);
    assert.equal(hash(), afterExternal.hash);
    assert.equal(mtime(), afterExternal.mtime);
    assert.match(readFileSync(registry, "utf8"), new RegExp(externalId));
    assert.match(readFileSync(registry, "utf8"), /links: \[\]/);
    await page.screenshot({ path: path.join(shots, `conflict-first-${width}x${height}.png`) });

    await button.click();
    await page.locator(".source-context-notice:not(.is-inline)").waitFor();
    await candidate.waitFor({ state: "detached" });
    const secondText = await page.locator(".source-context-notice").innerText();
    assert.match(secondText, /关联已保存/);
    const saved = readFileSync(registry, "utf8");
    assert.match(saved, new RegExp(externalId));
    assert.doesNotMatch(saved, /links: \[\]/);
    assert.equal((saved.split("\nlinks:")[1].match(/^- id: /gm) ?? []).length, 1);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    assert.equal(await page.evaluate(() => document.querySelector(".theory-scroll")?.scrollWidth <= document.querySelector(".theory-scroll")?.clientWidth), true);
    await page.screenshot({ path: path.join(shots, `conflict-retry-${width}x${height}.png`) });

    // Undo should restore the refreshed registry and retain the outside edit.
    await page.locator(".source-context-notice:not(.is-inline)").click();
    await page.keyboard.press("Control+z");
    await page.getByText("已撤销上一步改动。", { exact: true }).first().waitFor();
    const undone = readFileSync(registry, "utf8");
    assert.match(undone, new RegExp(externalId));
    assert.match(undone, /links: \[\]/);
    await page.keyboard.press("Control+y");
    await page.getByText("已重做上一步改动。", { exact: true }).first().waitFor();
    assert.equal(readFileSync(registry, "utf8"), saved);

    await page.evaluate(async () => {
      const { monaco } = await import("/src/lib/monaco.ts");
      monaco.editor.getEditors().find(editor => editor.getDomNode()?.closest("#unified-code-pane"))?.focus();
    });
    await page.keyboard.press("Shift+F10");
    const editItem = page.locator(".context-menu-item", { hasText: "编辑关联" });
    await editItem.waitFor();
    await editItem.click();
    const editor = page.locator(".source-link-editor");
    await editor.waitFor();
    await editor.locator("textarea").fill("本地竞态说明");
    const linked = readFileSync(registry, "utf8");
    const linksAt = linked.indexOf("\nlinks:");
    const linkPart = linked.slice(linksAt).replace(/^(\s+)note:.*$/m, "$1note: 外部修改说明").replace(/^(\s+)role:.*$/m, "$1role: validates");
    writeFileSync(registry, linked.slice(0, linksAt) + linkPart);
    await editor.locator(".primary-button").click();
    const editorNotice = editor.locator(".source-context-notice");
    await editorNotice.waitFor();
    const editorText = await editorNotice.innerText();
    assert.match(editorText, /外部改动已保留/);
    assert.match(editorText, /角色和说明/);
    assert.equal(await editor.locator("textarea").inputValue(), "外部修改说明");
    assert.equal(await editor.locator("select").inputValue(), "validates");
    const editorBox = await editorNotice.boundingBox();
    assert.ok(editorBox.width >= 120 && editorBox.height <= 90, JSON.stringify(editorBox));
    const editorHit = await page.evaluate(({ x, y }) => document.elementFromPoint(x, y)?.className ?? null, {
      x: editorBox.x + editorBox.width / 2,
      y: editorBox.y + editorBox.height / 2,
    });
    assert.match(String(editorHit), /source-context-notice/);
    await page.screenshot({ path: path.join(shots, `editor-conflict-${width}x${height}.png`) });
    await editor.locator(".primary-button").click();
    await editor.waitFor({ state: "detached" });
    await page.locator(".source-context-notice:not(.is-inline)").waitFor();
    const editorSaved = readFileSync(registry, "utf8");
    assert.match(editorSaved, /note: 外部修改说明/);
    assert.match(editorSaved, /role: validates/);
    assert.doesNotMatch(editorSaved, /本地竞态说明/);
    results[`${width}x${height}`] = { before, afterExternal, first: { text: firstText, box: firstBox, hit, scroll }, second: secondText, editor: { text: editorText, box: editorBox, hit: editorHit } };
    writeFileSync(path.join(shots, "conflict.json"), JSON.stringify(results, null, 2));
  }
  } finally {
    writeFileSync(registry, base);
  }
}
