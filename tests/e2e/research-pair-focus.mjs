import assert from "node:assert/strict";
import path from "node:path";
import { writeFileSync } from "node:fs";
import { seed } from "./research-resume.mjs";
import { checkReadingMetrics } from "./reading-metrics.mjs";

export default async function run({ page, setViewport, sleep, shot }) {
  seed();
  const q = selector => page.locator(selector);
  const button = name => page.getByRole("button", { name, exact: true });
  const capture = name => shot(path.join(process.env.HERON_E2E_SHOTS, name + ".png"));
  const algorithm = q(".index-card").filter({ hasText: "反向采样" });
  const ready = () => q(".pdf-reader[data-text-ready=true]").waitFor({ timeout: 30000 });
  const symbol = q(".pair-code strong");
  const activePage = n => q(`.page-index [aria-current=page][aria-label="前往第 ${n} 页"]`).waitFor();
  page.setDefaultTimeout(12000);
  const checkSignature = async stage => {
    const lines = await page.evaluate(() => {
      const line = [...document.querySelectorAll(".source-editor-root .view-line")].find(el => el.textContent.includes("p_sample_loop("));
      return {
        stageWidth: innerWidth,
        firstLine: document.querySelector(".source-editor-root .line-numbers")?.textContent,
        y: line && line.getBoundingClientRect().top - line.closest(".monaco-editor").getBoundingClientRect().top,
      };
    });
    console.log(stage, lines);
    assert.ok(lines.y >= 0 && lines.y < 200, "Keep the selected function visible " + stage);
  };
  const startup = await page.evaluate(() => [innerWidth, innerHeight, screen.availWidth, screen.availHeight]);
  console.log("Initial viewport and display work area:", startup);
  await setViewport(1920, 1009);
  await q(".recent-row").first().click();
  await q(".index-document").filter({ hasText: "ddpm.pdf" }).click();
  await ready();
  await algorithm.click();
  await page.mouse.move(3, 100);

  async function checkPair(name, first, last) {
    await symbol.filter({ hasText: new RegExp("^" + name + "$") }).waitFor();
    assert.match(await q(".pair-theory strong").innerText(), /第 4 页.*反向采样/);
    assert.match(await q(".pair-code .region-frame-range").innerText(), new RegExp(`L${first}.*L${last}`));
    await q(".region-frame.is-code.is-current").waitFor();
    await q(".unified-connectors path.is-current").waitFor();
    const bar = await q(".pair-nav").boundingBox();
    const panes = await q(".unified-panes").boundingBox();
    assert.ok(bar.y + bar.height <= panes.y + 1);
  }

  async function checkScreen(width, font, line) {
    await ready();
    await checkPair("p_sample_loop", 190, 207);
    await sleep(450);
    await capture("focus-" + width);
    await checkReadingMetrics(page);
    if (width >= 1920) {
      const rail = await q(".index-scroll").evaluate(el => el.scrollHeight - el.clientHeight);
      assert.ok(rail <= 1, "avoid nested scrolling on the desktop: " + rail);
      const cutRows = await q(".paper-sections").evaluate(list => {
        const { top, bottom } = list.getBoundingClientRect();
        return [...list.children].filter(el => {
          const r = el.getBoundingClientRect();
          return r.bottom > top + 1 && r.top < bottom - 1 && (r.top < top - 1 || r.bottom > bottom + 1);
        }).length;
      });
      assert.equal(cutRows, 0, "keep chapter labels whole after a display change");
      const active = await q(".index-card[aria-current=location]").boundingBox();
      const list = await q(".index-cards").boundingBox();
      assert.ok(active.y >= list.y - 1 && active.y + active.height <= list.y + list.height + 1);
    }
    const sizes = await page.evaluate(() => {
      const canvas = document.querySelector('.pdf-page[data-page="3"] canvas');
      const code = document.querySelector(".source-editor-root .view-lines");
      const signature = [...code.querySelectorAll(".view-line")].find(el => el.textContent.includes("p_sample_loop("));
      return {
        width: innerWidth, document: document.documentElement.scrollWidth,
        font: parseFloat(getComputedStyle(code).fontSize),
        line: parseFloat(getComputedStyle(code).lineHeight),
        signature: signature?.getBoundingClientRect().top - code.closest(".monaco-editor").getBoundingClientRect().top,
        paper: canvas.clientWidth, bitmap: canvas.width, pixels: canvas.width * canvas.height,
      };
    });
    console.log("Screen measurements:", sizes);
    assert.equal(sizes.width, width);
    assert.equal(sizes.document, width);
    assert.equal(sizes.font, font);
    assert.equal(sizes.line, line);
    assert.ok(sizes.signature >= 0 && sizes.signature < 165, "Keep the function signature in view");
    assert.ok(sizes.bitmap >= sizes.paper * 1.98 && sizes.paper > 0);
    assert.ok(sizes.pixels <= 8 * 1024 * 1024);
  }

  await checkScreen(1920, 14, 21);
  await setViewport(1920, 1080);
  await sleep(520);
  await capture("focus-1080p");
  await checkReadingMetrics(page);

  // Simulate 4K at 200% in this isolated WebView. Never change the OS display.
  const session = await page.context().newCDPSession(page);
  try {
    await session.send("Emulation.setDeviceMetricsOverride", {
      width: 1920, height: 1080, deviceScaleFactor: 2, mobile: false,
    });
    await page.waitForFunction(() => devicePixelRatio === 2);
    await sleep(600);
    await ready();
    await checkPair("p_sample_loop", 190, 207);
    await checkReadingMetrics(page);
    await checkSignature("at 200% scaling");
    // Capturing beyond the viewport transiently resizes WebView2 to 1×1,
    // making the editor rewrap. Read the native surface at its emulated DPR.
    const { data } = await session.send("Page.captureScreenshot", { format: "png" });
    const png = Buffer.from(data, "base64");
    await checkSignature("after high-DPI capture");
    assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [3840, 2160]);
    writeFileSync(path.join(process.env.HERON_E2E_SHOTS, "focus-4k.png"), png);
  } finally {
    await session.send("Emulation.clearDeviceMetricsOverride");
    await session.detach();
    await setViewport(1920, 1080);
    await sleep(600);
    await ready();
  }
  await activePage(4);
  assert.equal(await q(".page-index button[aria-label^=前往]").count(), 5);
  await button("下一条关联").click();
  await checkPair("p_sample", 179, 188);
  await button("上一条关联").click();
  await checkPair("p_sample_loop", 190, 207);
  await button("前往第 5 页").click();
  await activePage(5);
  await button("展开页码索引").click();
  assert.equal(await q(".page-index button").count(), 25);
  await capture("page-index");
  await button("前往第 21 页").click();
  await activePage(21);
  await page.waitForFunction(() => document.querySelector('.pdf-page[data-page="3"] canvas').width === 0);
  await button("展开页码索引").click();
  await button("前往第 4 页").click();
  await activePage(4);
  await algorithm.click();

  for (const [width, height, font, line] of [[2560, 1440, 14, 22], [960, 640, 13, 20]]) {
    await setViewport(width, height);
    await sleep(600);
    await ready();
    if (width === 2560) await checkSignature("after enlarging the window");
    if (width === 960) {
      await page.keyboard.press("Control+b");
      await q(".outline-trigger").click();
      await activePage(4);
      await button("前往第 5 页").click();
      await q(".desk-scrim").waitFor({ state: "hidden" });
      await page.keyboard.press("Control+b");
    }
    await algorithm.click();
    await page.mouse.move(3, 100);
    await checkScreen(width, font, line);
    if (width === 2560) {
      const paper = q('.pdf-page[data-page="3"] canvas');
      const size = await paper.evaluate(el => el.clientWidth);
      await page.keyboard.press("Control+b");
      await page.waitForFunction(w => document.querySelector('.pdf-page[data-page="3"] canvas')?.clientWidth > w, size);
      await ready();
      await page.keyboard.press("Control+b");
      await page.waitForFunction(w => document.querySelector('.pdf-page[data-page="3"] canvas')?.clientWidth === w, size);
      await ready();
      await activePage(4);
      await checkSignature("after toggling the sidebar");
      await q(".pdf-zoom button").last().click({ clickCount: 3 });
      await page.waitForFunction(w => document.querySelector('.pdf-page[data-page="3"] canvas')?.clientWidth > w * 1.25, size);
      await ready();
      await activePage(4);
      const pixels = await paper.evaluate(el => el.width * el.height);
      assert.ok(pixels > 8_000_000 && pixels <= 8 * 1024 * 1024);
      await q(".pdf-zoom-value").click();
      await page.waitForFunction(w => document.querySelector('.pdf-page[data-page="3"] canvas')?.clientWidth === w, size);
      await ready();
      await checkPair("p_sample_loop", 190, 207);
    }
  }
}

