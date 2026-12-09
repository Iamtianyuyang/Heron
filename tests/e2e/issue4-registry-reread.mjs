import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

export default async function run({ page, setViewport }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  const root = process.env.HERON_DISCLOSURE_PROJECT;
  const fixture = process.env.HERON_DISCLOSURE_FIXTURE;
  assert.ok(shots && root && fixture);
  assert.ok(path.resolve(root).startsWith(`${path.resolve("tmp/dev")}${path.sep}`));
  const yaml = path.join(root, "theory/links.yaml");
  const original = readFileSync(fixture, "utf8");
  const [regions, tail] = original.replace(/\r\n/g, "\n").split(/^links:/m);
  const clone = regions.split(/\n(?=- id: )/)[2];
  const bad = clone.replace(/^- id: .*/m, "- id: reg_bad")
    .replace(/^  label: .*/m, `  label: ${"长".repeat(82)}`);
  const status = page.locator(".doc-registry-status");
  const trigger = page.locator('[aria-controls="doc-regions-panel"]').first();
  const details = page.locator("#doc-registry-panel");
  try {
    writeFileSync(yaml, `${regions}${bad}\nlinks:${tail}`);
    await page.reload();
    const recent = page.locator(".recent-row").first();
    await recent.or(trigger).first().waitFor();
    if (await recent.isVisible()) await recent.click();
    await status.waitFor();
    await setViewport(960, 640);
    await page.waitForTimeout(200);
    await status.getByRole("button").click();
    await details.waitFor();
    assert.match(await details.innerText(), /跳过 1 条/);
    const retry = details.getByRole("button", { name: "重新读取" });
    await retry.focus();
    writeFileSync(yaml, ": not a mapping :\n  - broken\n");
    await retry.click();
    await page.waitForTimeout(300);
    assert.equal(await details.count(), 1);
    assert.match(await status.innerText(), /关联文件读取失败/);
    assert.match(await details.innerText(), /读取失败：.*theory\/links\.yaml/);
    assert.ok(await details.getByRole("button", { name: "重新读取" }).isVisible());
    assert.ok(await details.getByRole("button", { name: "重新读取" }).evaluate(el => el === document.activeElement));
    await page.screenshot({ path: path.join(shots, "reread-failed.png") });
    writeFileSync(yaml, original);
    await details.getByRole("button", { name: "重新读取" }).click();
    await details.waitFor({ state: "detached" });
    assert.equal(await status.count(), 0);
    assert.ok(await page.locator(".theory-scroll").evaluate(el => el === document.activeElement));
    const before = createHash("sha256").update(readFileSync(yaml)).digest("hex");
    await trigger.click();
    await page.locator("#doc-regions-panel .doc-region-tone").first().click();
    await page.locator("#doc-regions-panel").getByRole("button", { name: "颜色 8", exact: true }).click();
    await page.locator(".doc-link-notice.is-success").waitFor();
    const after = createHash("sha256").update(readFileSync(yaml)).digest("hex");
    assert.notEqual(before, after);
    await page.screenshot({ path: path.join(shots, "reread-clean-write.png") });
    writeFileSync(path.join(shots, "reread.json"), JSON.stringify({ failedRetryKeptOpen: true, cleanSuccessClosed: true, writeReady: true }, null, 2));
  } finally {
    writeFileSync(yaml, original);
  }
}
