import assert from "node:assert/strict";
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
  const target = clone.replace(/^- id: .*/m, "- id: reg_intro_target")
    .replaceAll("Tests check schedule monotonicity", "DDPM learns to reverse a gradual noising process.")
    .replace(/^  label: .*/m, "  label: Intro target");
  const bad = clone.replace(/^- id: .*/m, "- id: reg_bad")
    .replace(/^  label: .*/m, `  label: ${"长".repeat(82)}`);
  const reader = page.locator(".theory-scroll");
  const trigger = page.locator('[aria-controls="doc-regions-panel"]').first();
  const panel = page.locator("#doc-regions-panel");
  try {
    writeFileSync(yaml, `${regions}${target}\n${bad}\nlinks:${tail}`);
    await page.reload();
    const recent = page.locator(".recent-row").first();
    await recent.or(trigger).first().waitFor();
    if (await recent.isVisible()) await recent.click();
    await trigger.waitFor();
    await page.waitForTimeout(400);
    await setViewport(960, 640);
    await page.waitForTimeout(200);
    if ((await page.locator(".out-toggle").getAttribute("aria-expanded")) === "false") {
      await page.locator(".out-toggle").click();
    }
    await page.locator(".out-resize").press("End");
    await page.waitForTimeout(350);
    const scrollHeight = await reader.evaluate((element) => element.scrollHeight);
    await reader.evaluate((element) => { element.scrollTo({ top: element.scrollHeight, behavior: "instant" }); });
    await page.waitForTimeout(650);
    const clamped = await reader.evaluate((element) => ({ top: element.scrollTop, max: element.scrollHeight - element.clientHeight }));
    assert.ok(clamped.max > 400 && clamped.top > clamped.max - 8, JSON.stringify(clamped));
    await trigger.click();
    await panel.waitFor();
    assert.equal(await reader.isVisible(), false);
    await setViewport(1440, 900);
    await page.waitForTimeout(250);
    assert.equal(await reader.isVisible(), true);
    const row = panel.locator(".doc-region").filter({ hasText: "Intro target" });
    await row.focus();
    await page.keyboard.press("Enter");
    await page.waitForTimeout(900);
    const result = await page.evaluate(() => {
      const scroll = document.querySelector(".theory-scroll").getBoundingClientRect();
      const mark = document.querySelector(".is-quote-target")?.getBoundingClientRect();
      return {
        top: document.querySelector(".theory-scroll").scrollTop,
        reader: scroll.toJSON(),
        mark: mark?.toJSON() ?? null,
        panel: Boolean(document.querySelector("#doc-regions-panel")),
        focus: document.activeElement?.getAttribute("aria-label"),
      };
    });
    console.log("NAV_RESULT", JSON.stringify(result));
    assert.equal(result.panel, false);
    assert.ok(result.mark && result.mark.top >= result.reader.top && result.mark.bottom <= result.reader.bottom,
      JSON.stringify(result));
    assert.equal(result.focus, "原理区域 11 个，打开列表与操作");
    assert.ok(scrollHeight > 0);
    if ((await page.locator(".out-toggle").getAttribute("aria-expanded")) === "true") {
      await page.locator(".out-toggle").click();
    }
    await page.screenshot({ path: path.join(shots, "distant-anchor-after-resize.png") });
    writeFileSync(path.join(shots, "navigation.json"), JSON.stringify({ clamped, result }, null, 2));
  } finally {
    writeFileSync(yaml, original);
  }
}
