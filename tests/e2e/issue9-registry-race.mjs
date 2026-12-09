import assert from "node:assert/strict";
import { readFile, realpath, writeFile } from "node:fs/promises";
import path from "node:path";

// Verifies the issue #9 fix in the real desktop window: a code-link request
// opened from an old registry snapshot must not overwrite a newer registry
// written outside Heron. Run against an isolated instance whose project copy
// still has two unbound theory regions.
export default async function ({ page, sleep, shot, setViewport }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const requestedProject = process.env.HERON_ISSUE9_PROJECT;
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(requestedProject && shots, "Set HERON_ISSUE9_PROJECT and HERON_E2E_SHOTS");
  const projectRoot = await realpath(requestedProject);
  const relative = path.relative(await realpath(path.resolve("tmp", "dev")), projectRoot);
  assert.ok(relative && relative.split(path.sep)[0] !== ".." && !path.isAbsolute(relative),
    "the disposable project must be under tmp/dev");
  const linksPath = path.join(projectRoot, "theory", "links.yaml");
  assert.equal(await realpath(linksPath), linksPath, "the test registry must be inside the disposable project");
  await setViewport(1440, 900);
  await page.reload();
  await sleep(1200);

  const recent = page.locator(".start-screen .recent-row").first();
  const workspace = page.locator(".unified-workspace");
  await recent.or(workspace).waitFor({ timeout: 30000 });
  if (await recent.isVisible()) await recent.click();
  await workspace.waitFor({ timeout: 30000 });
  await sleep(1200);

  // The scenario needs the code pane mounted; open it if a restored layout
  // does not already contain it.
  if (!(await page.locator("#unified-code-pane .view-line").count())) {
    const codeDir = page.locator('.explorer-row[data-path="code"]');
    if (await codeDir.count()) await codeDir.click();
    await sleep(300);
    const codeFile = page.locator('.explorer-row[data-path="code/ddpm.py"]');
    assert.ok(await codeFile.count(), "the disposable project must contain code/ddpm.py");
    await codeFile.click();
    await page.locator("#unified-code-pane .view-line").first().waitFor({ timeout: 15000 });
    await sleep(400);
  }

  const baseline = await readFile(linksPath);
  const before = baseline.toString("utf8");
  assert.match(before, /links: \[\]/, "scenario needs a registry with no links yet");
  const beforeRegions = (before.match(/^- id: /gm) ?? []).length;
  assert.ok(beforeRegions >= 2, "scenario needs saved theory regions");

  // Select a few lines in the code pane and open the custom context menu.
  const line = page.locator("#unified-code-pane .view-line").nth(20);
  await line.click();
  await page.keyboard.press("Home");
  for (let index = 0; index < 3; index += 1) await page.keyboard.press("Shift+ArrowDown");
  await sleep(300);
  const header = await page.locator("#unified-code-pane").innerText();
  assert.match(header, /已选 [1-9]\d* 行/, "code selection was not registered");

  await page.keyboard.press("Shift+F10");
  const item = page.locator(".context-menu-item", { hasText: "关联理论 / 检索候选" });
  await item.waitFor({ timeout: 10000 });
  await item.click();
  const candidates = page.locator(".source-theory-candidates");
  await candidates.waitFor({ timeout: 10000 });

  const select = candidates.locator("select");
  const options = await select.locator("option").evaluateAll(nodes =>
    nodes.map(node => ({ value: node.value, label: node.textContent?.trim() ?? "" }))
  );
  const region = options.find(option => option.value);
  assert.ok(region, "the snapshot should offer at least one saved theory region");
  await select.selectOption(region.value);

  // Write a new region outside Heron while the menu still holds its snapshot.
  const marker = "\nlinks:";
  const split = before.indexOf(marker);
  assert.ok(split > 0, "registry should have a links key");
  const regionBlock = before.slice(0, split).trimEnd().split(/^- id: /m).pop();
  assert.ok(regionBlock, "registry should have a region block to copy");
  const externalId = `reg_external_${Date.now()}`;
  const externalBlock = `- id: ${externalId}\n${regionBlock.split("\n").slice(1).join("\n")
    .replace(/^(\s+)label:.*$/m, "$1label: 外部新增区域")
    .replace(/^(\s+)created_at:.*$/m, `$1created_at: ${new Date().toISOString()}`)
    .replace(/^(\s+)updated_at:.*$/m, `$1updated_at: ${new Date().toISOString()}`)}\n`;
  const external = `${before.slice(0, split).trimEnd()}\n${externalBlock}${before.slice(split)}`;
  try {
    await writeFile(linksPath, external, "utf8");
    assert.match(await readFile(linksPath, "utf8"), new RegExp(externalId));
    await candidates.getByRole("button", { name: "关联所选区域" }).click();

    const notice = page.locator(".source-context-notice");
    await notice.waitFor({ timeout: 15000 });
    const noticeText = await notice.innerText();
    assert.match(noticeText, /外部改动已保留/, `unexpected notice: ${noticeText}`);
    assert.match(noticeText, /再次确认/, `unexpected notice: ${noticeText}`);
    const panelError = page.locator(".doc-registry-status").first();
    await panelError.waitFor({ timeout: 15000 });
    const panelText = await panelError.innerText();
    assert.match(panelText, /关联数据已更新/, `unexpected panel error: ${panelText}`);
    const panelBox = await panelError.boundingBox();
    assert.ok(panelBox && panelBox.width >= 120 && panelBox.height <= 90, `panel status is squeezed: ${JSON.stringify(panelBox)}`);
    const box = await notice.boundingBox();
    assert.ok(box && box.width >= 120 && box.height <= 90, `error message is squeezed: ${JSON.stringify(box)}`);

    const after = await readFile(linksPath, "utf8");
    assert.match(after, new RegExp(externalId), "the outside region was overwritten");
    assert.match(after, /links: \[\]/, "the stale snapshot wrote a link");
    assert.equal(
      (after.match(/^- id: /gm) ?? []).length,
      beforeRegions + 1,
      "registry should keep every earlier region plus the outside one",
    );

    await shot(`${shots}/issue9-race-1440.png`);
    await setViewport(960, 760);
    await sleep(400);
    await shot(`${shots}/issue9-race-960.png`);
    console.log("ISSUE9_RACE_OK", { noticeText, panelText, regions: beforeRegions + 1 });
  } finally {
    await writeFile(linksPath, baseline);
  }
}
