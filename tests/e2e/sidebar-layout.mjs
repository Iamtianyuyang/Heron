import assert from "node:assert/strict";
import path from "node:path";

/**
 * Exercises the desktop chrome and left navigation: one brand lockup in the
 * custom titlebar, resizable sidebar width, draggable section heights, and the
 * standard hierarchical file tree.
 */
export default async function sidebarLayout(h) {
  const { page, setViewport, sleep, shot } = h;
  const shots = process.env.HERON_E2E_SHOTS;
  page.setDefaultTimeout(15000);
  await setViewport(1440, 900);
  const capture = (name) => shot(path.join(shots, name));
  const report = {};

  await page.locator(".start-anchor").waitFor();
  assert.equal(await page.locator(".app-bar").isVisible(), false, "start screen AppBar stays hidden");
  assert.equal(await page.locator(".brand-lockup:visible").count(), 0);
  assert.equal(await page.locator(".start-anchor").count(), 1);
  assert.equal(await page.locator(".start-window-controls .window-control").count(), 3);
  assert.equal(await page.locator('.window-drag-strip[data-tauri-drag-region]').count(), 1);
  await capture("sidebar-home.png");

  await page.locator(".recent-row").first().click();
  await page.locator(".reading-desk").waitFor();
  await page.locator(".index-document").first().waitFor();
  assert.equal(await page.locator(".brand-lockup").count(), 1);
  assert.equal(await page.locator(".app-bar .window-control").count(), 3);
  assert.equal(await page.locator(".app-bar[data-tauri-drag-region]").count(), 1);
  assert.equal(await page.locator(".brand-name[data-tauri-drag-region]").count(), 1);
  const tokens = await page.evaluate(() => {
    const style = getComputedStyle(document.documentElement);
    return {
      tap: style.getPropertyValue("--duration-tap").trim(),
      select: style.getPropertyValue("--duration-select").trim(),
      drawer: style.getPropertyValue("--duration-drawer").trim(),
    };
  });
  assert.deepEqual(tokens, { tap: "100ms", select: "155ms", drawer: "240ms" });
  const controlTransition = await page
    .locator(".window-control")
    .first()
    .evaluate((node) => getComputedStyle(node).transitionProperty);
  assert.ok(controlTransition.includes("transform"), `window control transition: ${controlTransition}`);

  // Folded sections animate their height; the handle stays responsive
  // by canceling the transition while a drag is active.
  const accordion = await page.evaluate(async () => {
    const details = document.querySelector(".index-docs");
    const summary = details.querySelector("summary");
    const height = () => details.getBoundingClientRect().height;
    const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
    const open = height();
    summary.click();
    const samples = [];
    const start = performance.now();
    await new Promise((resolve) => {
      const tick = () => {
        samples.push(height());
        if (performance.now() - start < 260) requestAnimationFrame(tick);
        else resolve();
      };
      requestAnimationFrame(tick);
    });
    const closed = height();
    summary.click();
    await new Promise((resolve) => setTimeout(resolve, 280));
    return { open, closed, reopened: height(), reduce, hadMid: samples.some((h) => h < open - 1 && h > closed + 1) };
  });
  assert.ok(accordion.closed < accordion.open - 12, `closed section height ${accordion.open} -> ${accordion.closed}`);
  assert.ok(Math.abs(accordion.reopened - accordion.open) <= 3, `reopened ${accordion.reopened} vs ${accordion.open}`);
  if (!accordion.reduce) assert.ok(accordion.hadMid, "section collapse should animate through an intermediate height");
  report.accordion = { open: Math.round(accordion.open), closed: Math.round(accordion.closed), animated: accordion.hadMid };

  await page.locator("#project-switcher-button").click();
  const menu = page.locator("#project-menu");
  await menu.waitFor();
  const menuMotion = await menu.evaluate((node) => {
    const style = getComputedStyle(node);
    return { name: style.animationName, origin: style.transformOrigin };
  });
  assert.equal(menuMotion.name, "menu-drop");
  assert.match(menuMotion.origin, /^(0px 0px|left top)$/);
  await page.keyboard.press("Escape");
  await menu.waitFor({ state: "detached" });

  // Sidebar width: drag, check aligned titlebar segment and persistence, reset.
  const aside = page.locator(".desk-library");
  const handle = page.locator(".library-resize-handle");
  await handle.waitFor();
  const before = await aside.boundingBox();
  const handleBox = await handle.boundingBox();
  const startX = handleBox.x + handleBox.width / 2;
  const startY = handleBox.y + Math.min(160, handleBox.height / 2);
  await page.mouse.move(startX, startY);
  await page.mouse.down();
  await page.mouse.move(startX + 80, startY, { steps: 8 });
  await page.mouse.up();
  await sleep(150);
  const after = await aside.boundingBox();
  assert.ok(
    after.width >= before.width + 60 && after.width <= before.width + 100,
    `sidebar width ${before.width} -> ${after.width}`,
  );
  const brandWidth = (await page.locator(".desk-brand").boundingBox()).width;
  assert.ok(Math.abs(brandWidth - after.width) <= 2, `titlebar segment ${brandWidth} vs sidebar ${after.width}`);
  const storedWidth = Number(await page.evaluate(() => localStorage.getItem("heron.library.width")));
  assert.ok(Math.abs(storedWidth - after.width) <= 1, `stored width ${storedWidth}`);
  await handle.dblclick();
  await sleep(120);
  const resetWidth = (await aside.boundingBox()).width;
  assert.ok(Math.abs(resetWidth - before.width) <= 2, `reset width ${resetWidth} vs ${before.width}`);
  assert.equal(await page.evaluate(() => localStorage.getItem("heron.library.width")), null);
  report.sidebarWidth = { before: before.width, dragged: after.width, reset: resetWidth };

  // Reading index sections: drag the docs and cards bodies, verify height and
  // double-click reset restores the default sizing.
  const docsBody = page.locator(".index-docs .index-body");
  const docsHandle = page.locator('.section-resize-handle[aria-label="调整论文与文档区域高度"]');
  await docsHandle.waitFor();
  const docsBefore = (await docsBody.boundingBox()).height;
  const docsBox = await docsHandle.boundingBox();
  await page.mouse.move(docsBox.x + docsBox.width / 2, docsBox.y + docsBox.height / 2);
  await page.mouse.down();
  await page.mouse.move(docsBox.x + docsBox.width / 2, docsBox.y + docsBox.height / 2 + 64, { steps: 8 });
  await page.mouse.up();
  await sleep(120);
  const docsAfter = (await docsBody.boundingBox()).height;
  assert.ok(docsAfter >= docsBefore + 46, `docs region ${docsBefore} -> ${docsAfter}`);
  const storedSections = JSON.parse(await page.evaluate(() => localStorage.getItem("heron.nav.sections")) || "{}");
  assert.ok(storedSections.docs >= Math.round(docsAfter) - 2, "section height should persist");

  const cards = page.locator(".index-cards");
  const cardsHandle = page.locator('.section-resize-handle[aria-label="调整原理与实现区域高度"]');
  await cardsHandle.waitFor();
  const cardsBefore = (await cards.boundingBox()).height;
  const cardsBox = await cardsHandle.boundingBox();
  await page.mouse.move(cardsBox.x + cardsBox.width / 2, cardsBox.y + cardsBox.height / 2);
  await page.mouse.down();
  await page.mouse.move(cardsBox.x + cardsBox.width / 2, cardsBox.y + cardsBox.height / 2 - 40, { steps: 8 });
  await page.mouse.up();
  await sleep(120);
  const cardsAfter = (await cards.boundingBox()).height;
  assert.ok(cardsAfter <= cardsBefore - 25, `cards region ${cardsBefore} -> ${cardsAfter}`);
  await capture("sidebar-sections.png");
  await docsHandle.dblclick();
  await cardsHandle.dblclick();
  await sleep(120);
  assert.equal(await page.evaluate(() => localStorage.getItem("heron.nav.sections")), null);
  report.sections = {
    docs: [Math.round(docsBefore), Math.round(docsAfter)],
    cards: [Math.round(cardsBefore), Math.round(cardsAfter)],
  };

  // Standard hierarchical file tree: folder icons, nested indentation,
  // click-to-expand/collapse, and opening a nested file.
  await page.getByRole("button", { name: "全部文件", exact: true }).click();
  await page.locator(".deep-tree").waitFor();
  const codeRow = page.locator('.deep-row[data-path="code"]');
  await codeRow.waitFor();
  assert.equal(await codeRow.locator(".explorer-icon.is-folder").count(), 1);
  if ((await codeRow.getAttribute("aria-expanded")) !== "true") await codeRow.click();
  await page.locator('.deep-row[data-path="code/ddpm.py"]').waitFor();
  const subRow = page.locator('.deep-row[data-path="code/sub"]');
  await subRow.waitFor();
  await subRow.click();
  await page.locator('.deep-row[data-path="code/sub/attention.py"]').waitFor();
  const rootPad = parseFloat(await codeRow.evaluate((el) => getComputedStyle(el).paddingLeft));
  const nestedPad = parseFloat(
    await page.locator('.deep-row[data-path="code/sub/attention.py"]').evaluate((el) => getComputedStyle(el).paddingLeft),
  );
  assert.ok(nestedPad > rootPad + 20, `nested indentation ${rootPad} -> ${nestedPad}`);
  await page.locator('.deep-row[data-path="code/sub/attention.py"]').click();
  await page.locator(".source-path-text").filter({ hasText: "attention.py" }).waitFor();
  await page.locator('.deep-row[data-path="code/sub/attention.py"]').waitFor();
  await codeRow.click();
  await page.waitForFunction(() => !document.querySelector('.deep-row[data-path="code/ddpm.py"]'));
  await capture("sidebar-files.png");
  report.tree = { rootPad, nestedPad };

  // Custom titlebar maximize control uses the desktop bridge.
  const windowControls = await page
    .locator(".app-bar .window-control")
    .evaluateAll((nodes) => nodes.map((node) => node.getAttribute("aria-label")));
  const outer = await page.evaluate(() => ({
    innerWidth: window.innerWidth,
    innerHeight: window.innerHeight,
    outerWidth: window.outerWidth,
    outerHeight: window.outerHeight,
  }));
  report.window = { labels: windowControls, outer };
  const maximize = page.locator('.app-bar .window-control[aria-label="最大化窗口"]');
  const restore = page.locator('.app-bar .window-control[aria-label="还原窗口"]');
  if (await maximize.count()) {
    await maximize.click();
    await restore.waitFor({ timeout: 6000 });
    await restore.click();
    await maximize.waitFor({ timeout: 6000 });
    report.maximize = "toggled";
  } else if (await restore.count()) {
    await restore.click();
    await maximize.waitFor({ timeout: 6000 });
    await maximize.click();
    await restore.waitFor({ timeout: 6000 });
    report.maximize = "toggled-from-maximized";
  } else {
    report.maximize = "missing";
    assert.fail("window maximize control is missing");
  }

  // Narrow layout: the navigation opens as an animated drawer from the left.
  await setViewport(960, 640);
  await sleep(180);
  await page.locator(".desk-toggle").click();
  await page.locator(".reading-desk.is-drawer").waitFor();
  const drawer = await page.evaluate(async () => {
    const aside = document.querySelector(".desk-library");
    const xs = [];
    const start = performance.now();
    await new Promise((resolve) => {
      const tick = () => {
        xs.push(aside.getBoundingClientRect().x);
        if (performance.now() - start < 320) requestAnimationFrame(tick);
        else resolve();
      };
      requestAnimationFrame(tick);
    });
    return { first: xs[0], min: Math.min(...xs), last: xs.at(-1) };
  });
  assert.ok(drawer.min < -1, `drawer should slide from the left: ${JSON.stringify(drawer)}`);
  assert.ok(Math.abs(drawer.last) <= 1, `drawer should settle at the left edge: ${JSON.stringify(drawer)}`);
  await page.keyboard.press("Escape");
  await page.locator(".desk-library").waitFor({ state: "hidden" });
  report.drawer = { from: Math.round(drawer.min), to: Math.round(drawer.last) };

  await page.emulateMedia({ reducedMotion: "reduce" });
  const reduced = await page.evaluate(() => ({
    panel: getComputedStyle(document.querySelector(".reading-index")).animationName,
  }));
  assert.equal(reduced.panel, "none");
  await page.emulateMedia({ reducedMotion: null });

  console.log("SIDEBAR_LAYOUT", JSON.stringify(report));
}
