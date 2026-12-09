import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";

export default async function run({ page, setViewport }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  const root = process.env.HERON_ISSUE46_PROJECT;
  const warningsFixture = process.env.HERON_ISSUE46_WARNINGS;
  const validFixture = process.env.HERON_ISSUE46_VALID;
  assert.ok(shots && root && warningsFixture && validFixture);
  assert.ok(path.resolve(root).startsWith(`${path.resolve("tmp/dev")}${path.sep}`));
  const registry = path.join(root, "theory/links.yaml");
  const warnings = readFileSync(warningsFixture);
  const valid = readFileSync(validFixture);
  const malformed = ": invalid yaml :\n  - broken\n";
  const hash = () => createHash("sha256").update(readFileSync(registry)).digest("hex");
  const status = page.locator(".doc-registry-status");
  const trigger = page.locator('[aria-controls="doc-regions-panel"]').first();
  const panel = page.locator("#doc-registry-panel");
  const results = {};

  async function openProject() {
    const recent = page.locator(".recent-row").first();
    const workspace = page.locator(".unified-workspace");
    await recent.or(workspace).first().waitFor({ timeout: 30000 });
    if (await recent.isVisible()) await recent.click();
    await workspace.waitFor();
    await page.waitForTimeout(650);
  }

  try {
    for (const [width, height] of [[1440, 900], [960, 640]]) {
      await setViewport(1440, 900);
      writeFileSync(registry, warnings);
      await page.reload();
      await openProject();
      await page.locator("#project-switcher-button").click();
      await page.getByRole("menuitem", { name: "重置布局" }).click();
      await page.waitForTimeout(500);
      await setViewport(width, height);
      await page.waitForTimeout(300);
      await status.waitFor();
      assert.match(await status.innerText(), /已读取 10 条，跳过 24 条/);
      await status.getByRole("button", { name: "关联文件详情" }).click();
      await panel.waitFor();
      const current = await panel.innerText();
      assert.match(current, /已读取 10 条，跳过 24 条/);
      assert.match(current, /reg_bad_0/);
      await page.screenshot({ path: path.join(shots, `reread-current-${width}x${height}.png`) });

      writeFileSync(registry, malformed);
      const broken = { hash: hash(), mtime: statSync(registry).mtimeMs };
      const retry = panel.getByRole("button", { name: "重新读取" });
      await retry.focus();
      await retry.click();
      await page.waitForFunction(() => document.querySelector("#doc-registry-panel")?.innerText.includes("读取失败"));
      const failedText = await panel.innerText();
      assert.match(failedText, /读取失败/);
      assert.match(failedText, /重新读取/);
      assert.doesNotMatch(failedText, /已读取 \d+ 条/);
      assert.doesNotMatch(failedText, /reg_bad_0/);
      assert.equal(await retry.evaluate(el => el === document.activeElement), true);
      assert.equal(hash(), broken.hash);
      assert.equal(statSync(registry).mtimeMs, broken.mtime);
      await page.screenshot({ path: path.join(shots, `reread-failed-${width}x${height}.png`) });

      writeFileSync(registry, valid);
      await retry.click();
      await panel.waitFor({ state: "detached" });
      assert.equal(await status.count(), 0);
      const beforeWrite = hash();
      await trigger.click();
      await page.locator("#doc-regions-panel .doc-region-tone").first().click();
      await page.locator("#doc-regions-panel").getByRole("button", { name: "颜色 8", exact: true }).click();
      await page.locator(".doc-link-notice.is-success").waitFor();
      assert.notEqual(hash(), beforeWrite);
      results[`${width}x${height}`] = { current, failedText, focus: "重新读取", broken, writeReady: true };
      writeFileSync(path.join(shots, "registry-reread.json"), JSON.stringify(results, null, 2));
    }
  } finally {
    writeFileSync(registry, warnings);
  }
}
