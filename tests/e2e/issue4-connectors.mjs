import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";

async function measure(page) {
  return page.evaluate(() => {
    const box = (element) => {
      const rect = element.getBoundingClientRect();
      return {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
        width: rect.width,
        height: rect.height,
      };
    };
    const panes = document.querySelector(".unified-panes");
    const theory = document.querySelector("#unified-theory-pane");
    const code = document.querySelector("#unified-code-pane");
    const paths = [...document.querySelectorAll(".unified-connectors path")].map((path) => {
      const numbers = (path.getAttribute("d") ?? "").match(/-?\d+(?:\.\d+)?/g)?.map(Number) ?? [];
      const target=[...document.querySelectorAll(".region-frame.is-code")].find(el=>el.dataset.linkId===path.dataset.linkId);
      const origin=target && [...document.querySelectorAll(".region-frame.is-theory")].find(el=>el.dataset.regionId===target.dataset.regionId);
      return {
        origin:origin ? box(origin) : null,
        target:target ? box(target) : null,
        d: path.getAttribute("d"),
        first: [numbers[0], numbers[1]],
        last: [numbers[numbers.length - 2], numbers[numbers.length - 1]],
      };
    });
    return {
      panes: panes ? box(panes) : null,
      theory: theory ? box(theory) : null,
      code: code ? box(code) : null,
      paths,
      hints: [...document.querySelectorAll(".unified-edge-hint")].map((hint) => hint.getAttribute("aria-label")),
      divider: document.querySelector('.unified-panes [role="separator"]')?.getAttribute("aria-valuenow") ?? null,
      rail: document.querySelector(".unified-rail")?.getBoundingClientRect().width ?? 0,
      switchVisible: Boolean(document.querySelector(".unified-view-switch")),
      footerHeight: document.querySelector(".doc-footer")?.getBoundingClientRect().height ?? 0,
    };
  });
}

function assertPathsInsideRail(state, label) {
  assert.ok(state.panes && state.theory && state.code, `${label}: panes must be measurable`);
  assert.ok(state.paths.length > 0, `${label}: expected at least one connector line`);
  const theoryEdge = state.theory.right - state.panes.left;
  const codeEdge = state.code.left - state.panes.left;
  for (const path of state.paths) {
    assert.ok(path.first[0] <= theoryEdge, `${label}: ${path.d} starts right of the theory edge`);
    // The reading column has a max width. On wide screens the endpoint
    // belongs on the block edge, even when the column has wider margins.
    if (path.origin && path.target) {
      for (const [pt,frame,edge] of [[path.first,path.origin,"right"],[path.last,path.target,"left"]]) {
        assert.ok(Math.abs(pt[0]+state.panes.left-frame[edge])<=1,label+" misses the "+edge+" block edge");
        assert.ok(pt[1]+state.panes.top>=frame.top-1 && pt[1]+state.panes.top<=frame.bottom+1,label+" misses the block vertically");
      }
    } else assert.ok(path.first[0]>=theoryEdge-24,label+" unframed line must start inside the gutter");
    const middle = path.d.match(/C ([\d.]+) [\d.]+ ([\d.]+)/);
    assert.ok(middle, `${label}: ${path.d} has no bezier control points`);
    for (const control of [Number(middle[1]), Number(middle[2])]) {
      assert.ok(control >= theoryEdge && control <= codeEdge, `${label}: ${path.d} control leaves the rail`);
    }
    assert.ok(path.last[0] >= codeEdge, `${label}: ${path.d} ends before the code edge`);
    assert.ok(path.last[0] <= state.code.right - state.panes.left, `${label}: ${path.d} ends outside code`);
    assert.ok(path.first[1] >= 0 && path.first[1] <= state.panes.height, `${label}: theory anchor outside height`);
    assert.ok(path.last[1] >= 0 && path.last[1] <= state.panes.height, `${label}: code anchor outside height`);
  }
}

async function dragCodeScrollbar(page, sleep, target) {
  const track = await page.locator("#unified-code-pane .scrollbar.vertical").boundingBox();
  const slider = await page.locator("#unified-code-pane .scrollbar.vertical .slider").boundingBox();
  assert.ok(track && slider, "code scrollbar must be draggable");
  const x = slider.x + slider.width / 2;
  const from = slider.y + slider.height / 2;
  const to = target === "bottom"
    ? track.y + track.height - slider.height / 2
    : target === "top"
      ? track.y + slider.height / 2
      : track.y + track.height * 0.08 + slider.height / 2;
  await page.mouse.move(x, from);
  await page.mouse.down();
  await page.mouse.move(x, to, { steps: 14 });
  await page.mouse.up();
  await sleep(600);
}

async function countAssociationLinks(page) {
  const trigger = page.locator('[aria-controls="doc-links-panel"]');
  await trigger.click();
  const panel = page.locator("#doc-links-panel");
  await panel.waitFor();
  const count = await panel.locator(".doc-association").count();
  await trigger.click();
  await panel.waitFor({ state: "detached" });
  return count;
}

async function revealAssociation(page, sleep, index) {
  const trigger = page.locator('[aria-controls="doc-links-panel"]');
  await trigger.click();
  const panel = page.locator("#doc-links-panel");
  await panel.waitFor();
  const rows = panel.locator(".doc-association");
  assert.ok(await rows.count() > index, `association row ${index} must exist`);
  await rows.nth(index).click();
  await panel.waitFor({ state: "detached" });
  await sleep(500);
  const chip = page.locator("#unified-code-pane .source-chip.is-region").first();
  if (await chip.count()) {
    await chip.click();
    await sleep(500);
  }
}

async function waitForPaths(page, count = 1) {
  await page.waitForFunction(
    (minimum) => document.querySelectorAll(".unified-connectors path").length >= minimum,
    count,
    { timeout: 15000 },
  );
}

export default async function run({ page, setViewport, shot, sleep }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1", "Use an isolated project and application data directory");
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(shots, "Set HERON_E2E_SHOTS");
  mkdirSync(shots, { recursive: true });
  const measurements = {};

  await page.evaluate(() => localStorage.removeItem("heron.unified-workspace-hint"));
  await page.reload();
  await sleep(500);

  const recent = page.locator(".start-screen .recent-row").first();
  const workspace = page.locator(".unified-workspace");
  await recent.or(workspace).waitFor({ timeout: 30000 });
  if (await recent.isVisible()) await recent.click();
  await workspace.waitFor();
  await setViewport(1280, 800);
  await sleep(500);

  page.setDefaultTimeout(7000);
  const reading = await page.locator(".reading-desk").isVisible();
  const chooseTool = async name => {
    await page.locator('#unified-theory-pane [title="更多文档操作"]').click();
    await page.getByRole("menuitem",{name, exact:true}).click();
  };
  const agent = page.locator(".agent-panel");
  const toggleAgent = page.getByRole("button", { name: "显示或隐藏 Coding Agent" });
  if (await agent.isVisible()) {
    await toggleAgent.click();
    await agent.waitFor({ state: "detached" });
  }

  const theoryMode = page.getByRole("button", { name: "显示理论文档", exact: true });
  if (await theoryMode.isVisible()) await theoryMode.click();

  const expandCode = page.getByRole("button", { name: "在分栏工具栏展开代码窗格" });
  const expandTheory = page.getByRole("button", { name: "在分栏工具栏展开理论窗格" });
  if (await expandCode.count()) await expandCode.click();
  if (await expandTheory.count()) await expandTheory.click();

  if (reading) await page.getByRole("button",{name:"全部文件",exact:true}).click();
  const codeRow = page.locator('.explorer-row[data-path="code/ddpm.py"]');
  if (!(await codeRow.count())) {
    await page.locator('.explorer-row[data-path="code"]').click();
    await sleep(250);
  }
  await codeRow.click();
  const theoryRow = page.locator('.explorer-row[data-path="theory/ddpm.md"]');
  if (await theoryRow.count()) await theoryRow.click();
  await sleep(500);

  const sourcePath = await page.locator("#unified-code-pane .source-path-text").innerText();
  assert.match(sourcePath, /ddpm\.py/, `selected code file is ${sourcePath}`);

  if (reading) await page.getByRole("button",{name:"对照目录",exact:true}).click();
  const associationCount = await countAssociationLinks(page);
  const sequentialLinks = associationCount <= 2;
  if (sequentialLinks) {
    // The 2-link fixture places its regions and code endpoints far apart, so
    // two simultaneous paths are impossible. Verify both links one by one.
    await revealAssociation(page, sleep, 0);
    await waitForPaths(page, 1);
    assertPathsInsideRail(await measure(page), "1280x800 first association");
    await revealAssociation(page, sleep, 1);
    await waitForPaths(page, 1);
    assertPathsInsideRail(await measure(page), "1280x800 second association");
    await revealAssociation(page, sleep, 0);
    await waitForPaths(page, 1);
  } else {
    await revealAssociation(page, sleep, 0);
    await waitForPaths(page, 2);
  }
  const initial = await measure(page);
  measurements.initial = initial;
  assertPathsInsideRail(initial, "1280x800");
  if (reading) {
    assert.equal(await page.locator(".unified-hint").count(),0,"the desk keeps help on demand");
    await chooseTool("分栏使用提示");
  }
  await page.locator(".unified-hint").waitFor();
  await shot(`${shots}/issue4-first-use-1280.png`);
  await page.getByRole("button", { name: "关闭分栏使用提示" }).click();
  await sleep(250);
  assert.equal(await page.locator(".unified-hint").count(), 0, "hint dismisses");
  await shot(`${shots}/issue4-connectors-1280.png`);

  for (const [width, height] of [[1440, 900], [1920, 1080]]) {
    await setViewport(width, height);
    await sleep(500);
    const state = await measure(page);
    measurements[`${width}x${height}`] = state;
    assertPathsInsideRail(state, `${width}x${height}`);
    await shot(`${shots}/issue4-connectors-${width}.png`);
  }

  await setViewport(1440, 900);
  await sleep(400);
  const divider = page.locator('.unified-panes [role="separator"]');
  await divider.dblclick();
  await divider.press("ArrowLeft");
  await revealAssociation(page, sleep, 0);
  await waitForPaths(page, 1);
  const fractional = await measure(page);
  assert.notEqual(fractional.theory.width, Math.floor(fractional.theory.width));
  assertPathsInsideRail(fractional, "fractional theory boundary");
  measurements.fractional = fractional;
  await divider.dblclick();
  await sleep(300);
  const before = await measure(page);
  const box = await divider.boundingBox();
  assert.ok(box, "divider must be draggable");
  const y = box.y + box.height * 0.5;
  await page.mouse.move(box.x + box.width / 2, y);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2 - 110, y, { steps: 14 });
  await page.mouse.up();
  await sleep(450);
  await revealAssociation(page, sleep, 0);
  await waitForPaths(page, 1);
  const after = await measure(page);
  measurements.dragged = after;
  assert.ok(Number(after.divider) < Number(before.divider) - 5, "splitter drag moves the ratio");
  assert.ok(after.theory.width < before.theory.width - 60, "theory pane narrows by drag");
  assertPathsInsideRail(after, "after splitter drag");
  await shot(`${shots}/issue4-split-drag-1440.png`);

  const dragged = await divider.boundingBox();
  const panes = await page.locator(".unified-panes").boundingBox();
  assert.ok(dragged && panes);
  await page.mouse.move(dragged.x + dragged.width / 2, y);
  await page.mouse.down();
  await page.mouse.move(panes.x + 1, y, { steps: 12 });
  await page.mouse.up();
  await sleep(500);
  assert.equal(await page.locator("#unified-theory-pane").isVisible(), false, "drag to the edge collapses theory");
  assert.equal(await page.locator(".unified-connectors").count(), 0, "collapsed pane hides connectors");
  await shot(`${shots}/issue4-collapsed-theory-1440.png`);
  await page.getByRole("button", { name: reading?"展开理论窗格":"在分栏工具栏展开理论窗格", exact:true }).click();
  await sleep(500);
  await revealAssociation(page, sleep, 0);
  await waitForPaths(page, 1);
  assertPathsInsideRail(await measure(page), "after toolbar restore");

  if (reading) await chooseTool("收起代码");
  else await page.getByRole("button", { name: "收起代码窗格" }).click();
  await sleep(400);
  assert.equal(await page.locator("#unified-code-pane").isVisible(), false, "toolbar collapses code");
  assert.equal(await page.locator(".unified-connectors").count(), 0, "collapsed code hides connectors");
  await shot(`${shots}/issue4-collapsed-code-1440.png`);
  await page.getByRole("button", { name: "展开代码窗格", exact: true }).click();
  await sleep(500);
  await revealAssociation(page, sleep, 0);
  await waitForPaths(page, 1);
  assertPathsInsideRail(await measure(page), "after strip restore");

  await dragCodeScrollbar(page, sleep, "bottom");
  const offscreen = await measure(page);
  assert.equal(offscreen.paths.length, 0, "offscreen code endpoint hides its line");
  assert.ok(offscreen.hints.length > 0, "offscreen endpoint shows an edge hint");
  await shot(`${shots}/issue4-code-offscreen-1440.png`);
  await page.locator(".unified-edge-hint").first().click();
  const option = page.locator(".unified-hint-picker .unified-hint-target").first();
  if(await option.isVisible()) await option.click();
  await sleep(700);
  assertPathsInsideRail(await measure(page), "after code edge hint");
  await shot(`${shots}/issue4-code-hint-restored-1440.png`);

  await setViewport(1280, 800);
  await sleep(500);
  const reader = page.locator("#unified-theory-pane .theory-scroll");
  const beforeScroll = await measure(page);
  await reader.evaluate((element) => {
    element.scrollTop = 0;
  });
  let scrolled = 0;
  for (let attempt = 0; attempt < 3 && scrolled === 0; attempt += 1) {
    await reader.hover();
    await page.mouse.wheel(0, 220);
    await sleep(400);
    scrolled = await reader.evaluate((element) => element.scrollTop);
  }
  const afterScroll = await measure(page);
  assert.ok(scrolled > 0, "theory pane scrolls under real wheel input");
  if (beforeScroll.paths.length && afterScroll.paths.length) {
    assert.notEqual(
      Math.round(afterScroll.paths[0].first[1]),
      Math.round(beforeScroll.paths[0].first[1]),
      "theory scroll moves connector anchors",
    );
  }

  await setViewport(1440, 900);
  await reader.evaluate(element => { element.scrollTop = 0; });
  await sleep(400);
  if (reading) {
    // The current desk opens agent review on demand. Exercise resizing by
    // collapsing/reopening the navigation, also at a fractional divider.
    for (const [i,width] of [1440,1280].entries()) {
      await setViewport(width,i?800:900);
      await page.keyboard.press("Control+b");
      await sleep(500);
      assert.equal(await page.locator(".reading-index").isVisible(),!!i);
      await revealAssociation(page,sleep,0);
      await waitForPaths(page,1);
      const state = await measure(page);
      assert.ok(state.theory.width>=392&&state.code.width>=480,"no crushed controls after sidebar toggle");
      assert.equal(state.rail,24);
      assert.equal(state.switchVisible,false);
      assertPathsInsideRail(state,"after sidebar toggle "+width);
      measurements["sidebar-"+width]=state;
      await shot(shots+"/issue4-sidebar-"+width+".png");
    }
    writeFileSync(shots+"/connectors.json",JSON.stringify(measurements,null,2));
    return;
  }
  const nav = page.locator(".explorer-panel");
  const navBox = await nav.boundingBox();
  await page.mouse.move(navBox.x + navBox.width, 300);
  await page.mouse.down();
  await page.mouse.move(navBox.x + navBox.width - 24, 300, { steps: 10 });
  await page.mouse.up();
  await sleep(400);
  await toggleAgent.click();
  try {
    await agent.waitFor();
    for (const [width, height] of [[1440, 900], [1280, 800]]) {
      await setViewport(width, height);
      await sleep(500);
      await revealAssociation(page, sleep, 0);
      await waitForPaths(page, 1);
      const state = await measure(page);
      measurements[`agent-${width}`] = state;
      assert.ok(state.theory.width >= 392 && state.code.width >= 480, `${width}: both reading panes meet their minimums`);
      assert.equal(state.rail, 24);
      assert.equal(state.footerHeight, 32);
      assert.equal(state.switchVisible, false);
      assertPathsInsideRail(state, `${width} with Agent open`);
      if (width === 1280) assert.equal(await nav.isVisible(), false, "navigation yields at 1280");
      await shot(`${shots}/issue4-agent-open-${width}.png`);
    }
  } finally {
    await toggleAgent.click();
    await agent.waitFor({ state: "detached" });
    await nav.waitFor();
  }
  writeFileSync(`${shots}/connectors.json`, JSON.stringify(measurements, null, 2));
}
