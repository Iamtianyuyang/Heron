import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { seedRegionFrameFixture } from "./frame-fixture.mjs";

// Real-window DOM measurements for the workspace reading layout (#175) and
// region-frame labels (#174): pane widths, unused whitespace, label vs text
// row intersections, gap under the label, rendered line length in characters,
// legacy padding upgrade, and a 1440 -> 960 -> 1440 roundtrip.
export default async function run({ page, setViewport, shot, sleep }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(shots, "Set HERON_E2E_SHOTS");
  mkdirSync(shots, { recursive: true });

  const root = seedRegionFrameFixture();
  await page.evaluate(() => {
    for (const key of Object.keys(localStorage)) {
      if (key.startsWith("heron.region-frames")) localStorage.removeItem(key);
    }
  });
  await page.reload();
  await sleep(600);
  await openWorkspace(page);

  const results = { root, run_sha: process.env.HERON_E2E_COMMIT ?? null, viewports: [], upgrade: null, roundtrip: null, consoleErrors: [] };
  page.on("console", (message) => {
    if (message.type() === "error") results.consoleErrors.push(message.text());
  });
  page.on("pageerror", (error) => results.consoleErrors.push(String(error)));
  const save = () => writeFileSync(path.join(shots, "workspace-p1-measure.json"), JSON.stringify(results, null, 2));
  save();

  const agentToggle = page.getByRole("button", { name: "显示或隐藏 Coding Agent" });
  const agentOpen = async () => (await page.locator(".agent-panel").count()) > 0;

  async function measure(width, height, agent) {
    await setViewport(width, height);
    await sleep(500);
    if (agent && !(await agentOpen()) && (await agentToggle.count())) {
      await agentToggle.first().click();
      await sleep(600);
    } else if (!agent && (await agentOpen()) && (await agentToggle.count())) {
      await agentToggle.first().click();
      await sleep(600);
    }
    await selectPair(page);
    // Scroll both readers like a user would, so frames and labels settle on
    // the lines now under the pane tops.
    const codePane = page.locator("#unified-code-pane");
    if (await codePane.count()) {
      const box = await codePane.boundingBox();
      if (box) {
        await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
        await page.mouse.wheel(0, 900);
      }
    }
    const theoryPane = page.locator(".theory-scroll");
    if (await theoryPane.count()) {
      const box = await theoryPane.boundingBox();
      if (box) {
        await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
        await page.mouse.wheel(0, 600);
      }
    }
    // Park the pointer: a hovered frame tab is revealed by CSS and would
    // measure an interaction state instead of the resting layout.
    await page.mouse.move(2, 2);
    await sleep(900);
    return page.evaluate(() => {
      const box = (selector) => {
        const el = document.querySelector(selector);
        if (!el) return null;
        const b = el.getBoundingClientRect();
        return { left: b.left, right: b.right, top: b.top, bottom: b.bottom, width: b.width, height: b.height, visible: b.width > 0 && b.height > 0 };
      };
      const theory = box("#unified-theory-pane");
      const navigation = box(".explorer-panel");
      const code = box("#unified-code-pane");
      const agent = box(".agent-panel");
      const panes = box(".unified-panes");
      const boundaryRight = agent ? agent.left : panes ? panes.right : 0;
      const usedRight = Math.max(theory?.right ?? 0, code?.right ?? 0);
      const unused = Math.max(0, boundaryRight - usedRight);
      // Connector rail between the two reading panes is used space.
      const railWidth = theory && code ? Math.max(0, code.left - theory.right) : 0;
      const doc = document.querySelector(".doc-markdown");
      const docRect = doc?.getBoundingClientRect();
      const styles = doc ? getComputedStyle(doc) : null;
      const canvas = document.createElement("canvas").getContext("2d");
      if (styles && canvas) canvas.font = `${styles.fontSize} ${styles.fontFamily}`;
      const charWidth = canvas ? canvas.measureText("0").width : 0;
      const chars = docRect && charWidth ? docRect.width / charWidth : null;
      const allTabs = [...document.querySelectorAll(".region-frame-tab")].map((el) => {
        const b = el.getBoundingClientRect();
        return {
          frame: el.closest(".region-frame")?.getAttribute("data-region-id") ?? el.closest(".region-frame")?.getAttribute("data-link-id"),
          left: b.left, right: b.right, top: b.top, bottom: b.bottom,
          opacity: Number(getComputedStyle(el).opacity),
          blocked: Boolean(el.closest(".region-frame")?.classList.contains("is-label-blocked")),
        };
      });
      const labels = allTabs.filter((label) => label.right > label.left && label.opacity !== 0);
      const rows = [];
      const docRoot = document.querySelector(".doc-markdown");
      if (docRoot) {
        const walker = document.createTreeWalker(docRoot, NodeFilter.SHOW_TEXT);
        while (walker.nextNode()) {
          const range = document.createRange();
          range.selectNodeContents(walker.currentNode);
          for (const rect of range.getClientRects()) {
            if (rect.width > 1 && rect.height > 1) rows.push({ left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom });
          }
        }
      }
      for (const line of document.querySelectorAll(".monaco-editor .view-line")) {
        const b = line.getBoundingClientRect();
        if (b.width > 0) rows.push({ left: b.left, right: b.right, top: b.top, bottom: b.bottom });
      }
      const probe = labels.map((label) => {
        const x = (label.left + label.right) / 2;
        const y = (label.top + label.bottom) / 2;
        const stack = document.elementsFromPoint(x, y).map((el) => el.className || el.tagName).slice(0, 5);
        const overText = document.elementsFromPoint(x, y).some((el) => el.closest(".doc-markdown, .pdf-pages, .monaco-editor") && !el.closest(".region-frame-tab"));
        return { x, y, overText, stack };
      });
      const overlaps = labels.flatMap((label) =>
        rows
          .filter((row) => label.left < row.right && label.right > row.left && label.top < row.bottom && label.bottom > row.top)
          .map((row) => ({ label: label.frame, row })),
      );
      const gaps = labels.map((label) => {
        const below = rows.filter((row) => row.top >= label.top && row.left < label.right && row.right > label.left);
        const nearest = below.reduce((min, row) => Math.min(min, row.top - label.bottom), Infinity);
        return { label: label.frame, gap: Number.isFinite(nearest) ? nearest : null };
      });
      // Why a label is not rendered: its intended band and the rows it would hit.
      const hiddenLabels = allTabs
        .filter((label) => label.opacity === 0)
        .map((label) => ({
          frame: label.frame,
          blocked: label.blocked,
          rect: { left: label.left, top: label.top, right: label.right, bottom: label.bottom },
          intersectingRows: rows.filter((row) => label.left < row.right && label.right > row.left && label.top < row.bottom && label.bottom > row.top).length,
          nearestRowTop: rows
            .filter((row) => row.left < label.right && row.right > label.left)
            .reduce((min, row) => Math.min(min, Math.abs(row.top - label.bottom)), Infinity),
        }));
      return {
        layoutDebug: window.__heronLayoutDebug ?? null,
        theory,
        code,
        agent,
        navigation,
        agentWidth: agent?.width ?? null,
        navigationVisible: Boolean(navigation?.visible),
        railWidth,
        unusedSpace: Math.max(0, boundaryRight - usedRight),
        railWidth,
        lineChars: chars === null ? null : Math.round(chars * 10) / 10,
        labelCount: labels.length,
        hiddenLabels,
        labelOverlaps: overlaps.length,
        probe,
        overlapDetails: overlaps.slice(0, 6),
        labelGaps: gaps,
      };
    });
  }

  const record = (tag, data) => {
    results.viewports.push({ tag, ...data });
    save();
    const split = data.theory?.visible && data.code?.visible;
    if (split) {
      assert.ok(data.theory.width >= 392 - 0.5, `${tag}: theory ${data.theory.width} below its 392 minimum`);
      assert.ok(data.code.width >= 480 - 0.5, `${tag}: code ${data.code.width} below its 480 minimum`);
      assert.ok(Math.abs(data.railWidth - 24) <= 0.5, `${tag}: rail ${data.railWidth} is not 24px`);
    }
    assert.ok(data.theory?.visible || data.code?.visible, `${tag}: no reading pane rendered`);
    assert.ok(data.unusedSpace <= 8, `${tag}: ${data.unusedSpace}px unused in the center`);
    assert.equal(data.labelOverlaps, 0, `${tag}: label overlaps text`);
    for (const gap of data.labelGaps) {
      if (gap.gap !== null) assert.ok(gap.gap >= 4 - 0.5, `${tag}: label gap ${gap.gap}`);
    }
    if (data.theory?.visible) {
      assert.ok(data.lineChars !== null && data.lineChars > 0, `${tag}: reading column not measured`);
      assert.ok(data.lineChars <= 75, `${tag}: ${data.lineChars} characters per line`);
    }
  };

  const size1440 = await measure(1440, 900, true);
  record("1440x900-agent-on", size1440);
  await shot(path.join(shots, "workspace-p1-1440-agent-on.png"));
  const baseline1440 = await measure(1440, 900, false);
  record("1440x900-agent-off", baseline1440);
  await shot(path.join(shots, "workspace-p1-1440-agent-off.png"));
  record("1001x760-agent-off", await measure(1001, 760, false));
  record("1280x760-agent-off", await measure(1280, 760, false));
  await shot(path.join(shots, "workspace-p1-1280.png"));
  record("1279x760-agent-off", await measure(1279, 760, false));
  await shot(path.join(shots, "workspace-p1-1279.png"));
  record("960x640-agent-off", await measure(960, 640, false));
  await shot(path.join(shots, "workspace-p1-960.png"));

  const back = await measure(1440, 900, false);
  record("1440x900-agent-off-return", back);
  results.roundtrip = {
    before: { theory: baseline1440.theory?.width ?? null, code: baseline1440.code?.width ?? null },
    after: { theory: back.theory?.width ?? null, code: back.code?.width ?? null },
  };
  save();
  for (const side of ["theory", "code"]) {
    assert.ok(
      Math.abs((results.roundtrip.before[side] ?? 0) - (results.roundtrip.after[side] ?? 0)) <= 1,
      `roundtrip ${side} width changed: ${JSON.stringify(results.roundtrip)}`,
    );
  }


  // Agent on through the 1px transition: 1280 then 1279 must stay split.
  record("1280x760-agent-on", await measure(1280, 760, true));
  record("1279x760-agent-on", await measure(1279, 760, true));

  // Finding 2 sequences: a sash preference must survive shrinking, a reload
  // while auto-hidden, and widening; a reload at 1280 with the Agent open
  // must restore a split whose panes both keep their minimums.
  const agentPanel = page.locator(".agent-panel");
  const readAgentPref = () =>
    page.evaluate(() => {
      const project = document.querySelector(".project-switcher-path")?.textContent ?? "";
      const exactKey = `heron.workspace.layout.v5:project:${encodeURIComponent(project)}:responsive`;
      const fromKey = (key) => {
        try {
          const parsed = JSON.parse(localStorage.getItem(key) ?? "{}");
          return typeof parsed?.sideWidths?.agent === "number" ? parsed.sideWidths.agent : null;
        } catch {
          return null;
        }
      };
      return fromKey(exactKey) ?? fromKey(Object.keys(localStorage).find((k) => k.endsWith(":responsive")) ?? "");
    });
  const allAgentPrefs = () =>
    page.evaluate(() =>
      Object.keys(localStorage)
        .filter((k) => k.endsWith(":responsive"))
        .map((k) => {
          try {
            return `${k.split(":project:")[1] ?? k} -> ${JSON.parse(localStorage.getItem(k) ?? "{}")?.sideWidths?.agent}`;
          } catch {
            return `${k} -> unparseable`;
          }
        }),
    );
  const dragAgentBy = async (delta) => {
    const box = await agentPanel.boundingBox();
    assert.ok(box, "agent panel has no box to drag");
    await page.mouse.move(box.x, 300);
    await sleep(200);
    await page.mouse.down();
    await sleep(150);
    const steps = 10;
    for (let i = 1; i <= steps; i++) {
      await page.mouse.move(box.x - (delta * i) / steps, 300);
      await sleep(120);
    }
    await sleep(200);
    await page.mouse.up();
    await sleep(900);
  };

  await setViewport(1600, 900);
  await sleep(700);
  // Deterministic start: reset layout (Agent closed, 320px when opened),
  // the same entry point tests/e2e/workspace-layout.mjs uses for its drag.
  await page.locator("#project-switcher-button").click();
  await page.getByRole("menuitem", { name: "重置布局" }).click();
  await sleep(800);
  assert.equal(await agentPanel.count(), 0, "reset starts with the Agent closed");
  await agentToggle.first().click();
  await agentPanel.waitFor({ timeout: 10000 });
  await sleep(700);
  const beforeDrag = (await agentPanel.boundingBox())?.width;
  assert.ok(beforeDrag && beforeDrag >= 318 && beforeDrag <= 340, `agent width after reset+open: ${beforeDrag}`);
  // Drag by pointer steps like the probe did: one fast move is eaten by
  // Dockview's own observers. The live width right after mouse-up is not
  // asserted (Dockview keeps redistributing group sizes for a while at
  // 1600 with the navigation column toggling); the stored preference is
  // the contract - it must end up at the dragged ~380 and stay there.
  const dragAttempts = [];
  let prefAfterDrag = await readAgentPref();
  for (let attempt = 0; attempt < 3; attempt++) {
    const current = (await agentPanel.boundingBox())?.width ?? beforeDrag;
    await dragAgentBy(Math.max(45, 380 - current));
    for (let poll = 0; poll < 16; poll++) {
      prefAfterDrag = await readAgentPref();
      if (prefAfterDrag !== null && prefAfterDrag >= 365 && prefAfterDrag <= 395) break;
      await sleep(500);
    }
    dragAttempts.push({ live: (await agentPanel.boundingBox())?.width, pref: prefAfterDrag });
    if (prefAfterDrag !== null && prefAfterDrag >= 365 && prefAfterDrag <= 395) break;
  }
  const dragged = prefAfterDrag;
  results.sashDebug = { beforeDrag, dragAttempts, prefAfterDrag, allPrefs: await allAgentPrefs() };
  save();
  assert.ok(dragged !== null && dragged >= 365 && dragged <= 395, `sash drag to ~380: stored preference never settled near 380: ${JSON.stringify(dragAttempts)} (from ${beforeDrag})`);

  await setViewport(960, 900);
  await agentPanel.waitFor({ state: "detached", timeout: 10000 });
  await sleep(700);
  await page.reload();
  await openWorkspace(page);
  await sleep(700);
  let prefAfterNarrowReload = await readAgentPref();
  for (let attempt = 0; attempt < 12 && !(prefAfterNarrowReload !== null && Math.abs(prefAfterNarrowReload - prefAfterDrag) <= 3); attempt++) {
    await sleep(500);
    prefAfterNarrowReload = await readAgentPref();
  }
  results.sashDebug.prefAfterNarrowReload = prefAfterNarrowReload;
  results.sashDebug.allPrefsAfterNarrowReload = await allAgentPrefs();
  save();
  assert.ok(
    prefAfterNarrowReload !== null && Math.abs(prefAfterNarrowReload - prefAfterDrag) <= 3,
    `narrow reload overwrote the agent preference: ${prefAfterDrag} -> ${prefAfterNarrowReload}; prefs=${JSON.stringify(results.sashDebug.allPrefsAfterNarrowReload)}`,
  );

  await setViewport(1600, 900);
  await agentPanel.waitFor({ timeout: 10000 });
  await sleep(1500);
  const restoredAfterWiden = (await agentPanel.boundingBox())?.width;
  let prefAfterWiden = await readAgentPref();
  for (let attempt = 0; attempt < 12 && !(prefAfterWiden !== null && Math.abs(prefAfterWiden - dragged) <= 3); attempt++) {
    await sleep(500);
    prefAfterWiden = await readAgentPref();
  }
  assert.ok(prefAfterWiden !== null && Math.abs(prefAfterWiden - dragged) <= 3, `widening overwrote the agent preference: ${dragged} -> ${prefAfterWiden} (live width ${restoredAfterWiden})`);
  await shot(path.join(shots, "workspace-p1-sash-widened-1600.png"));

  await setViewport(1280, 760);
  await sleep(800);
  record("1280x760-agent-on-before-reload", await measure(1280, 760, true));
  await page.reload();
  await openWorkspace(page);
  await sleep(700);
  const agentOpenAfterReload = await agentPanel.isVisible().catch(() => false);
  assert.equal(agentOpenAfterReload, true, "reload at 1280 must reopen the Agent");
  record("1280x760-agent-on-reload", await measure(1280, 760, true));
  results.sashReload = {
    beforeDrag,
    dragged,
    prefAfterDrag,
    prefAfterNarrowReload,
    restoredAfterWiden,
    prefAfterWiden,
    agentOpenAfterReload,
  };
  save();

  // Forced single column: the split genuinely cannot fit. Measure the
  // document only while the theory pane is the visible one.
  await setViewport(700, 600);
  await sleep(700);
  assert.equal(await page.locator(".unified-view-switch").isVisible().catch(() => false), true, "700px needs a theory/code switch");
  await page.getByRole("button", { name: "显示理论文档", exact: true }).click().catch(async () => {
    await page.locator(".unified-view-switch button").first().click();
  });
  await sleep(500);
  const narrow = await page.evaluate(() => {
    const doc = document.querySelector(".doc-markdown");
    const theory = document.querySelector("#unified-theory-pane");
    const styles = doc ? getComputedStyle(doc) : null;
    const canvas = document.createElement("canvas").getContext("2d");
    if (styles && canvas) canvas.font = `${styles.fontSize} ${styles.fontFamily}`;
    const charWidth = canvas ? canvas.measureText("0").width : 0;
    const theoryRect = theory?.getBoundingClientRect();
    return {
      switchVisible: Boolean(document.querySelector(".unified-view-switch")),
      theoryVisible: Boolean(theoryRect?.width),
      codeVisible: Boolean(document.querySelector("#unified-code-pane")?.getBoundingClientRect().width),
      chars: doc && charWidth && theoryRect?.width ? Math.round((doc.getBoundingClientRect().width / charWidth) * 10) / 10 : null,
    };
  });
  results.forcedSingle = narrow;
  save();
  assert.equal(narrow.switchVisible, true, "single column needs a theory/code switch");
  assert.equal(narrow.theoryVisible, true, "single column theory pane must be visible for the line-length measure");
  assert.ok(narrow.chars !== null && narrow.chars > 0 && narrow.chars <= 75, `single column ${narrow.chars} chars`);
  await page.getByRole("button", { name: "显示源代码", exact: true }).click().catch(async () => {
    await page.locator(".unified-view-switch button").nth(1).click();
  });
  await sleep(300);
  assert.equal(await page.locator("#unified-code-pane").isVisible(), true, "switch did not reveal code");
  results.forcedSingle.codeVisibleAfterSwitch = true;
  save();
  await shot(path.join(shots, "workspace-p1-forced-single.png"));
  // Legacy padding upgrade: an old stored top of 4/6 must not cover content.
  const key = Object.keys(await page.evaluate(() => localStorage)).find((k) => k.startsWith("heron.region-frames"));
  await page.evaluate(() => {
    const key = Object.keys(localStorage).find((k) => k.startsWith("heron.region-frames"));
    if (key) {
      const store = JSON.parse(localStorage.getItem(key) ?? "{}");
      for (const id of Object.keys(store)) store[id] = { ...store[id], top: 4 };
      localStorage.setItem(key, JSON.stringify(store));
    }
  });
  await page.reload();
  await sleep(700);
  await setViewport(1440, 900);
  await sleep(500);
  await openWorkspace(page);
  await selectPair(page);
  await sleep(500);
  const upgraded = await page.evaluate(() => {
    const frame = document.querySelector(".region-frame.is-theory");
    return frame ? getComputedStyle(frame).top : null;
  });
  results.upgrade = { key, frameTop: upgraded };
  save();
  assert.ok(upgraded !== null && Number.parseFloat(upgraded) >= 0, "upgraded frame missing");

  writeFileSync(path.join(shots, "workspace-p1-measure.json"), JSON.stringify(results, null, 2));
  console.log("workspace-p1-measure: all viewport measurements passed");
}

async function openWorkspace(page) {
  const recent = page.locator(".start-screen .recent-row").first();
  const workspace = page.locator(".workspace-dock");
  await recent.or(workspace).waitFor({ timeout: 30000 });
  if (await recent.isVisible().catch(() => false)) {
    await recent.click();
  }
  await workspace.waitFor({ timeout: 30000 });
}

async function openFileViaSearch(page, query, expected) {
  await page.getByRole("button", { name: "搜索项目文件" }).first().click();
  const input = page.getByLabel("搜索文件与原理区域");
  await input.fill(query);
  await page.waitForTimeout(400);
  const result = page.locator(".search-result").filter({ hasText: expected }).first();
  await result.click();
  await page.waitForTimeout(500);
}

async function selectPair(page) {
  await openFileViaSearch(page, "ddpm.py", "code/ddpm.py");
  await openFileViaSearch(page, "ddpm.md", "theory/ddpm.md");
  await page.waitForSelector(".theory-scroll .theory-region-mark", { timeout: 15000 }).catch(() => {});
}
