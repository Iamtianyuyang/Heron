import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

export default async function run({ page, setViewport }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  const fixture = process.env.HERON_DISCLOSURE_FIXTURE;
  const root = process.env.HERON_DISCLOSURE_PROJECT;
  assert.ok(shots && fixture && root);
  assert.ok(path.resolve(root).startsWith(`${path.resolve("tmp/dev")}${path.sep}`));
  mkdirSync(shots, { recursive: true });
  const yaml = path.join(root, "theory/links.yaml");
  const [, regions] = readFileSync(fixture, "utf8").replace(/\r\n/g, "\n").split(/^regions:\n|^links:/m);
  const samples = regions.trimEnd().split(/\n(?=- id: )/);
  assert.ok(samples.length >= 10);
  const clone = (index) => samples[2].replace(/^- id: .*/m, `- id: generated_${index}`)
    .replace(/^  label: .*/m, `  label: ${index % 2 ? "长标签".repeat(19) : "A long English label that is available through the row tooltip"}`);
  const broken = Array.from({ length: 24 }, (_, i) => clone(i + 50).replace(/^  label: .*/m, `  label: ${"长".repeat(80)}`));
  const digest = () => createHash("sha256").update(readFileSync(yaml)).digest("hex");
  const footer = page.locator(".doc-footer");
  const trigger = footer.locator('[aria-controls="doc-regions-panel"]');
  const panel = page.locator("#doc-regions-panel");
  const reader = page.locator(".theory-scroll");
  const summary = page.locator(".doc-registry-status");
  const details = page.locator("#doc-registry-panel");
  const detailsTrigger = summary.getByRole("button", { name: "关联文件详情" });
  const results = {};
  const snap = (name) => page.screenshot({ path: path.join(shots, `${name}.png`) });
  const read = () => page.evaluate(() => {
    const rect = s => document.querySelector(s)?.getBoundingClientRect().toJSON() ?? null;
    const el = document.querySelector(".theory-scroll");
    const css = getComputedStyle(el);
    const panel = document.querySelector("#doc-regions-panel, #doc-registry-panel");
    return { viewport: [innerWidth, innerHeight, devicePixelRatio], reader: rect(".theory-scroll"),
      net: el.clientHeight - parseFloat(css.paddingTop) - parseFloat(css.paddingBottom),
      panel: rect("#doc-regions-panel, #doc-registry-panel"), tabs: rect(".theory-panel .file-tabs"),
      pane: rect("#unified-theory-pane"), toolbar: rect(".unified-toolbar"), footer: rect(".doc-footer"),
      summary: rect(".doc-registry-status"), internalScroll: panel && panel.scrollHeight > panel.clientHeight };
  });
  const verifyLayout = async () => {
    const model = await read();
    assert.equal(model.footer.height, 32);
    assert.ok(model.tabs.top >= model.pane.top && model.toolbar.height > 0);
    assert.ok(model.panel.top >= model.tabs.bottom && model.panel.bottom <= model.pane.bottom);
    if (model.reader.height > 0) assert.ok(model.net >= 120, JSON.stringify(model));
    return model;
  };
  const reopen = async () => {
    if (await page.locator(".project-switcher-path").count() && await page.locator(".project-switcher-path").textContent() !== root) {
      await page.evaluate(async target => {
        const { commands } = await import("/src/lib/bindings.ts");
        await commands.openProjectAt(target);
      }, root);
    }
    await page.reload();
    const recent = page.locator(".recent-row").first();
    await recent.or(footer).first().waitFor();
    if (await recent.isVisible()) await recent.click();
    await footer.waitFor();
    assert.equal(await page.locator(".project-switcher-path").textContent(), root);
  };
  await setViewport(1440, 900);
  await reopen();
  await page.locator("#project-switcher-button").click();
  await page.getByRole("menuitem", { name: "重置布局" }).click();
  const help = page.getByRole("button", { name: "关闭分栏使用提示" });
  if (await help.isVisible()) await help.click();
  await setViewport(960, 640);
  if ((await page.locator(".out-toggle").getAttribute("aria-expanded")) === "false") {
    await page.locator(".out-toggle").click();
  }
  await page.locator(".out-resize").press("End");
  await page.waitForTimeout(350);
  const outputBefore = await page.locator(".output-panel").boundingBox();
  await trigger.click();
  await panel.waitFor();
  const outputLayout = await page.evaluate(() => {
    const box = selector => document.querySelector(selector)?.getBoundingClientRect().toJSON() ?? null;
    return { output: box(".output-panel"), panel: box("#doc-regions-panel"), pane: box("#unified-theory-pane"), footer: box(".doc-footer"), back: box(".doc-footer-return") };
  });
  assert.ok(outputLayout.output.height <= 140, JSON.stringify(outputLayout));
  assert.ok(outputLayout.panel.height > 200);
  assert.ok(outputLayout.panel.bottom <= outputLayout.pane.bottom);
  assert.equal(outputLayout.footer.height, 32);
  assert.ok(outputLayout.back.height >= 28);
  await snap("output-drawer-disclosure");
  await page.getByRole("button", { name: "返回正文" }).click();
  assert.ok(await trigger.evaluate(el => el === document.activeElement));
  assert.equal((await page.locator(".output-panel").boundingBox()).height, outputBefore.height);
  if ((await page.locator(".out-toggle").getAttribute("aria-expanded")) === "true") {
    await page.locator(".out-toggle").click();
  }
  await setViewport(1440, 900);
  results.outputDrawer = { outputBefore, outputLayout };

  try {
    for (const [count, partial] of [[0, false], [1, false], [10, false], [50, false], [10, true]]) {
      const records = Array.from({ length: count }, (_, i) => samples[i] ?? clone(i));
      const all = partial ? records.concat(broken) : records;
      writeFileSync(yaml, `schema: 3\nregions:${all.length ? `\n${all.join("\n")}` : " []"}\nlinks: []\n`);
      await reopen();
      await page.waitForFunction(count => document.querySelector('[aria-controls="doc-regions-panel"]')?.textContent.includes(String(count)), count);
      if (partial) await summary.getByRole("status").filter({ hasText: "已读取 10 条，跳过 24 条" }).waitFor();
      const before = digest();
      for (const [width, height] of [[1440, 900], [960, 760], [960, 640]]) {
        const name = `${count}${partial ? "-partial" : ""}-${width}x${height}`;
        await setViewport(width, height);
        await trigger.evaluate(el => el.focus({ preventScroll: true }));
        await reader.evaluate(el => { el.scrollTop = Math.min(160, el.scrollHeight - el.clientHeight); });
        await page.waitForTimeout(120);
        const previous = await reader.evaluate(el => el.scrollTop);
        await page.keyboard.press("Enter");
        await panel.waitFor();
        const layout = await verifyLayout();
        assert.equal(await panel.locator(".doc-region").count(), count);
        if (count === 50) assert.ok(layout.internalScroll);
        if (count >= 10) {
          const labels = await panel.locator(".doc-region-label").evaluateAll(rows => rows.map(el => ({
            text: el.textContent, title: el.closest("button").title, ellipsis: getComputedStyle(el).textOverflow,
          })));
          assert.ok(labels.some(label => /[\u4e00-\u9fa5]/.test(label.text) && label.title && label.ellipsis === "ellipsis"));
          assert.ok(labels.some(label => /[A-Za-z]/.test(label.text) && label.title));
          await snap(`${name}-regions`);
        }
        const returning = panel.getByRole("button", { name: "返回正文" });
        if (layout.reader.height === 0) {
          assert.ok((await returning.boundingBox()).height >= 28);
          await returning.click();
        } else {
          await page.keyboard.press("Escape");
        }
        await page.waitForTimeout(320);
        const restoredTop = await reader.evaluate(el => el.scrollTop);
        assert.ok(Math.abs(restoredTop - previous) <= 4, `${name}: previous ${previous}, restored ${restoredTop}`);
        assert.ok(await trigger.evaluate(el => el === document.activeElement));
        results[name] = { layout, previous };
        if (partial) {
          assert.ok((await detailsTrigger.boundingBox()).height >= 28);
          const scrollBefore = await reader.evaluate(el => el.scrollTop);
          await detailsTrigger.evaluate(el => el.focus({ preventScroll: true }));
          await page.keyboard.press("Enter");
          await details.waitFor();
          assert.equal((await verifyLayout()).reader.height, 0);
          assert.equal(await details.locator("li").count(), 24);
          const last = details.locator("li").last();
          await last.scrollIntoViewIfNeeded();
          assert.match(await last.textContent(), /generated_73.*label/);
          await snap(`${name}-details`);
          await setViewport(1440, 900);
          await page.waitForTimeout(120);
          assert.equal(await details.count(), 1);
          assert.ok((await details.boundingBox()).height > 0);
          await setViewport(width, height);
          await page.waitForTimeout(120);
          assert.equal(await details.count(), 1);
          await page.keyboard.press("Escape");
          assert.ok(await detailsTrigger.evaluate(el => el === document.activeElement));
          assert.ok(Math.abs((await reader.evaluate(el => el.scrollTop)) - scrollBefore) <= 4);
        }
      }
      if (partial) {
        await trigger.click();
        const short = await verifyLayout();
        await panel.locator(".doc-region").first().focus();
        await setViewport(1440, 900);
        await page.waitForFunction(() => document.querySelector(".theory-scroll").clientHeight > 0);
        const wide = await verifyLayout();
        await setViewport(960, 640);
        await page.waitForFunction(() => document.querySelector(".theory-scroll").clientHeight === 0);
        const resized = await verifyLayout();
        assert.ok(await panel.locator(".doc-region").first().evaluate(el => el === document.activeElement));
        await panel.locator(".doc-region-tone").first().click();
        await panel.getByRole("button", { name: "颜色 8", exact: true }).click();
        await panel.getByRole("alert").filter({ hasText: "未保存" }).waitFor();
        assert.equal(digest(), before);
        assert.match(await summary.textContent(), /未保存：请先修复无效记录/);
        assert.equal(await detailsTrigger.count(), 1);
        await snap("blocked-write");
        await panel.locator(".doc-region").first().click();
        const mark = reader.locator(".is-quote-target").first();
        await mark.waitFor();
        assert.ok(await trigger.evaluate(el => el === document.activeElement));
        const after = digest();
        assert.equal(after, before);
        results.partialTransition = { short, wide, resized, before, after };
      }
      writeFileSync(path.join(shots, "disclosures.json"), JSON.stringify(results, null, 2));
    }
    writeFileSync(yaml, ": not a mapping :\n  - broken\n");
    await reopen();
    const failure = summary.getByRole("status");
    await failure.filter({ hasText: "关联文件读取失败" }).waitFor();
    await detailsTrigger.click();
    await details.waitFor();
    assert.match(await details.innerText(), /theory\/links\.yaml/);
    assert.ok((await details.getByRole("button", { name: "重新读取" }).boundingBox()).height >= 28);
    await snap("load-failure-details");
    await page.keyboard.press("Escape");
    assert.ok(await detailsTrigger.evaluate(el => el === document.activeElement));
    results.loadFailure = await details.count();
  } finally {
    writeFileSync(yaml, readFileSync(fixture));
  }
}
