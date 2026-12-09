import assert from "node:assert/strict";
import { copyFileSync, readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import path from "node:path";

const project = process.env.HERON_ISSUE14_PROJECT;
const shots = process.env.HERON_E2E_SHOTS;
if (!project || !shots) {
  throw new Error("Set HERON_ISSUE14_PROJECT and HERON_E2E_SHOTS");
}
const yamlPath = path.join(project, "theory/links.yaml");
const basePath = process.env.HERON_ISSUE14_BASE ?? path.join(shots, "links-base.yaml");
const alpha = "QA 公式乙";
const beta = "QA 公式甲";
const alphaId = "reg_62d0cb1eeca7487c805f6955bc211543";
const betaId = "reg_8201143191ff492994d133ffd4be88c5";

export default async function run({ page, setViewport }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const consoleErrors = [];
  page.on("console", (message) => {
    if (message.type() === "error") consoleErrors.push(message.text());
  });
  page.on("pageerror", (error) => consoleErrors.push(String(error)));

  const results = { sizes: [], consoleErrors };
  const save = () =>
    writeFileSync(path.join(shots, "e2e.json"), JSON.stringify(results, null, 2));
  save();

  const yamlHash = () =>
    createHash("sha256").update(readFileSync(yamlPath)).digest("hex");

  const read = () =>
    page.evaluate(() => {
      const box = (element) => {
        const rect = element.getBoundingClientRect();
        return {
          left: rect.left,
          top: rect.top,
          width: rect.width,
          height: rect.height,
          bottom: rect.bottom,
        };
      };
      const mark = document.querySelector(".theory-scroll .theory-formula-mark");
      const formula = mark
        ? {
            ids: JSON.parse(mark.dataset.regionIds ?? "[]"),
            tones: JSON.parse(mark.dataset.regionTones ?? "{}"),
            visible: mark.dataset.regionId ?? null,
            toneClasses: [...mark.classList].filter((name) => /^tone-\d+$/.test(name)),
            selected: mark.classList.contains("is-selected"),
            classes: [...mark.classList],
            box: box(mark),
          }
        : null;
      const paths = [...document.querySelectorAll(".unified-connectors path")].map((element) => ({
        d: element.getAttribute("d"),
        stroke: element.getAttribute("stroke"),
        active: element.classList.contains("is-active"),
      }));
      const code = [...document.querySelectorAll(".monaco-editor .heron-code-region")].map(
        (element) => ({
          className: element.className,
          text: (element.textContent ?? "").slice(0, 60),
        }),
      );
      return {
        viewport: { width: innerWidth, height: innerHeight, dpr: devicePixelRatio },
        footer: document.querySelector(".doc-footer")?.innerText ?? "",
        formula,
        formulaMarkCount: document.querySelectorAll(
          ".theory-scroll .theory-region-mark.theory-formula-mark",
        ).length,
        nestedFormulaMarks: document.querySelectorAll(
          ".theory-scroll .katex .theory-region-mark",
        ).length,
        paths,
        codeTones: [
          ...new Set(
            code.flatMap((entry) =>
              entry.className.split(/\s+/).filter((name) => /^tone-\d+$/.test(name)),
            ),
          ),
        ].sort(),
        code,
        panelOpen: Boolean(document.querySelector("#doc-regions-panel")),
      };
    });

  const waitFor = (owners, pathCount, timeout = 10000) =>
    page.waitForFunction(
      ([expectedOwners, expectedPaths]) => {
        const mark = document.querySelector(".theory-scroll .theory-formula-mark");
        if (!mark) return false;
        let ids = [];
        try {
          ids = JSON.parse(mark.dataset.regionIds ?? "[]");
        } catch {
          return false;
        }
        return (
          ids.length === expectedOwners &&
          document.querySelectorAll(".unified-connectors path").length === expectedPaths
        );
      },
      [owners, pathCount],
      { timeout },
    );

  const waitForCodeTone = (tone, absent) =>
    page.waitForFunction(
      ([expected, removed]) => {
        const tones = [
          ...new Set(
            [...document.querySelectorAll(".monaco-editor .heron-code-region")].flatMap(
              (element) =>
                [...element.classList].filter((name) => /^tone-\d+$/.test(name)),
            ),
          ),
        ];
        return tones.includes(expected) && !tones.includes(removed);
      },
      [tone, absent],
    );

  const openPanel = async () => {
    if (!(await page.locator("#doc-regions-panel").count())) {
      await page.locator('.doc-footer [aria-controls="doc-regions-panel"]').first().click();
      await page.locator("#doc-regions-panel").waitFor();
      await page.waitForTimeout(200);
    }
  };

  const closePanel = async () => {
    const close = page.locator('#doc-regions-panel button[aria-label="关闭原理区域列表"]');
    if (await close.count()) await close.first().click();
    await page.waitForTimeout(200);
  };

  const selectRegion = async (label) => {
    await openPanel();
    const row = page.locator("#doc-regions-panel .doc-region", { hasText: label }).first();
    await row.focus();
    await page.keyboard.press("Enter");
    await page.waitForTimeout(700);
  };

  const screenshot = async (name) => {
    await page.screenshot({ path: path.join(shots, `${name}.png`) });
  };

  // The formula's right tip sits above the connector rail, where the theory
  // pane still receives pointer events.
  const hoverFormulaGutter = async () => {
    const box = await page.locator(".theory-scroll .theory-formula-mark").boundingBox();
    const pane = await page.locator("#unified-theory-pane").boundingBox();
    assert.ok(box && pane, "the formula and theory pane must be visible");
    await page.mouse.move(box.x + box.width - 1, box.y + box.height / 2);
    assert.ok(box.x + box.width < pane.x + pane.width, "the gutter point must stay in the theory pane");
  };

  const selectAndWait = async (label, id, tone) => {
    await selectRegion(label);
    await page.waitForFunction(
      ([expectedId, expectedTone]) => {
        const mark = document.querySelector(".theory-scroll .theory-formula-mark");
        return (
          mark?.dataset.regionId === expectedId &&
          mark.classList.contains("is-selected") &&
          mark.classList.contains(expectedTone)
        );
      },
      [id, tone],
    );
  };

  const deleteRegion = async (label) => {
    await selectRegion(label);
    await openPanel();
    await page.locator("#doc-regions-panel").getByRole("button", { name: "删除", exact: true }).click();
    await page
      .locator("#doc-regions-panel")
      .getByRole("button", { name: "确认删除", exact: true })
      .click();
    await waitFor(1, 1);
  };

  const code = page.locator("#unified-code-pane");
  const activeCodeFile = () =>
    page.evaluate(
      () =>
        document.querySelector("#unified-code-pane .file-tab.is-active .file-tab-main")?.title ?? "",
    );
  const waitCodeLine = (line) =>
    page.waitForFunction(
      (value) =>
        [...document.querySelectorAll("#unified-code-pane .source-chip")].some(
          (chip) => chip.textContent?.trim() === `L${value}`,
        ),
      line,
    );
  const openCodeDoc = async (name) => {
    const tab = code.locator(`button.file-tab-main[title^="code/${name}"]`);
    if (await tab.count()) {
      await tab.first().click();
      return;
    }
    const row = page.locator(`.explorer-row[data-path="code/${name}"]`);
    if (!(await row.count())) {
      await page.locator('.explorer-row[data-path="code"]').first().click();
      await page.waitForTimeout(250);
    }
    await page.locator(`.explorer-row[data-path="code/${name}"]`).first().click();
    await tab.first().waitFor();
  };

  const checkPendingFollow = async (size) => {
    const reader = page.locator(".theory-scroll");
    const mark = reader.locator(".theory-formula-mark");
    const waitMark = (id) =>
      page.waitForFunction(
        (expected) =>
          document.querySelector(".theory-scroll .theory-formula-mark")?.dataset.regionId ===
          expected,
        id,
      );
    const selectFromMenu = async (label) => {
      await page.locator('button[aria-controls="doc-region-menu"]').click();
      await page.locator("#doc-region-menu .doc-region-menu-item", { hasText: label }).click();
    };
    const jumpScroll = async (value) => {
      await reader.evaluate((element, next) => {
        const behavior = element.style.scrollBehavior;
        element.style.scrollBehavior = "auto";
        element.scrollTo({ top: next, behavior: "instant" });
        element.style.scrollBehavior = behavior;
      }, value);
    };
    // Start from the top so one programmatic scroll is the only scroll event.
    await jumpScroll(0);
    await page.waitForTimeout(600);
    // An unlinked file makes a stale selectCode observable as a file change.
    await openCodeDoc("notes.py");
    await page.waitForFunction(
      () =>
        document
          .querySelector("#unified-code-pane .file-tab.is-active .file-tab-main")
          ?.title.startsWith("code/notes.py"),
    );
    const resume = page.getByRole("button", { name: "已暂停 · 恢复跟随", exact: true });
    if (await resume.count()) await resume.click();
    // Gate the first matching response, but let the isolated desktop read the real file.
    await page.evaluate(() => {
      const fetch = window.fetch;
      const pending = { ready: false, release: null, restore: () => { window.fetch = fetch; } };
      const gate = new Promise((resolve) => { pending.release = resolve; });
      let gated = false;
      window.issue14Read = pending;
      window.fetch = async (url, options) => {
        if (!gated && String(url).endsWith("/read_project_file") &&
          JSON.parse(options.body).relativePath === "code/model.py") {
          gated = true;
          const response = await fetch(url, options);
          pending.ready = true;
          await gate;
          return response;
        }
        return fetch(url, options);
      };
    });
    try {
      // Suppress selection scrolling so the owner switch causes no scroll event.
      await page.evaluate(() => {
        window.issue14ScrollIntoView = Element.prototype.scrollIntoView;
        Element.prototype.scrollIntoView = function () {};
      });
      // The document switch can leave the saved selection on beta; visit alpha
      // first so switching to beta is a real selection change.
      await selectFromMenu(alpha);
      await waitMark(alphaId);
      await selectFromMenu(beta);
      await waitMark(betaId);
      // One scroll event at the centered formula starts the pending read.
      const centered = await page.evaluate(() => {
        const element = document.querySelector(".theory-scroll");
        const formula = document.querySelector(".theory-scroll .theory-formula-mark");
        const readerRect = element.getBoundingClientRect();
        const formulaRect = formula.getBoundingClientRect();
        return element.scrollTop + (formulaRect.top - readerRect.top) -
          readerRect.height / 2 + formulaRect.height / 2;
      });
      await jumpScroll(centered);
      await page.waitForFunction(() => window.issue14Read.ready);
      assert.equal(await mark.getAttribute("data-region-id"), betaId);
      assert.ok(
        (await activeCodeFile()).startsWith("code/notes.py"),
        `${size}: the pending read opened a code file before the owner switch`,
      );

      await selectFromMenu(alpha);
      await waitMark(alphaId);
      await page.evaluate(async () => {
        window.issue14Read.release();
        await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      });
      await page.waitForTimeout(200);
      assert.ok(
        (await activeCodeFile()).startsWith("code/notes.py"),
        `${size}: the old owner did not open its code file`,
      );
    } finally {
      await page.evaluate(() => {
        window.issue14Read.release();
        window.issue14Read.restore();
        delete window.issue14Read;
        if (window.issue14ScrollIntoView) {
          Element.prototype.scrollIntoView = window.issue14ScrollIntoView;
          delete window.issue14ScrollIntoView;
        }
      });
    }
    // The next scroll follows the owner that is visible now.
    await mark.hover();
    await page.mouse.wheel(0, 16);
    await page.waitForFunction(
      () =>
        document
          .querySelector("#unified-code-pane .file-tab.is-active .file-tab-main")
          ?.title.startsWith("code/model.py"),
    );
    await waitCodeLine(2);
    await screenshot(`follow-current-owner-${size}`);
    return { ...(await read()), codeFile: await activeCodeFile(), activeLine: 2 };
  };

  const openTheoryDoc = async (name) => {
    const tab = page.locator(`button.file-tab-main[title="theory/${name}"]`);
    if (await tab.count()) {
      await tab.first().click();
      await page.waitForTimeout(900);
      return;
    }
    const row = page.locator(`.explorer-row[data-path="theory/${name}"]`);
    if (!(await row.count())) {
      const directory = page.locator('.explorer-row[data-path="theory"]');
      if (await directory.count()) {
        await directory.first().click();
        await page.waitForTimeout(250);
      }
    }
    await row.first().click();
    await page.waitForTimeout(900);
  };

  const prepare = async () => {
    copyFileSync(basePath, yamlPath);
    await page.reload();
    const recent = page.locator(".recent-row").first();
    const workspace = page.locator(".unified-workspace");
    await recent.or(workspace).first().waitFor();
    if (await recent.isVisible()) await recent.click();
    await workspace.waitFor();
    await page.waitForTimeout(900);
    const hint = page.getByRole("button", { name: "关闭分栏使用提示" });
    if (await hint.count()) await hint.first().click().catch(() => {});
    await openTheoryDoc("ddpm.md");
    if (!(await activeCodeFile()).startsWith("code/model.py")) await openCodeDoc("model.py");
    await page.locator(".theory-scroll").evaluate((element) => {
      element.style.scrollBehavior = "auto";
      element.scrollTo({ top: 0, behavior: "instant" });
      element.style.scrollBehavior = "";
    });
    await page.waitForTimeout(300);
    // A restored session can finish laying out after the first connector pass.
    await page.evaluate(() => window.dispatchEvent(new Event("resize")));
    await waitFor(2, 2);
  };

  for (const [width, height] of [
    [1440, 900],
    [960, 640],
  ]) {
    const size = `${width}x${height}`;
    await setViewport(width, height);
    await prepare();
    assert.ok(Math.abs((await page.evaluate(() => devicePixelRatio)) - 1) < 1e-6, `${size}: DPR 1`);
    const check = { size, yamlHash: yamlHash(), steps: {} };

    const initial = await read();
    check.steps.initial = { ...initial, yamlHash: yamlHash() };
    assert.deepEqual(initial.formula?.ids, [alphaId, betaId]);
    assert.equal(initial.formula?.visible, alphaId);
    assert.deepEqual(initial.formula?.toneClasses, ["tone-7"]);
    assert.equal(initial.formula?.selected, false);
    assert.equal(initial.formulaMarkCount, 1);
    assert.equal(initial.nestedFormulaMarks, 0);
    assert.equal(initial.paths.length, 2);
    assert.equal(
      initial.paths[0].d?.match(/^M [^ ]+ [^ ]+/)?.[0],
      initial.paths[1].d?.match(/^M [^ ]+ [^ ]+/)?.[0],
    );
    assert.ok(initial.codeTones.includes("tone-7") && initial.codeTones.includes("tone-2"));
    await screenshot(`initial-${size}`);

    await selectAndWait(alpha, alphaId, "tone-7");
    const alphaSelected = await read();
    check.steps.alpha = { ...alphaSelected, yamlHash: yamlHash() };
    assert.deepEqual(alphaSelected.formula?.ids, [alphaId, betaId]);
    assert.equal(alphaSelected.formula?.selected, true);
    assert.equal(alphaSelected.paths.length, 2);
    await screenshot(`selected-alpha-${size}`);

    await selectAndWait(beta, betaId, "tone-2");
    const betaSelected = await read();
    check.steps.beta = { ...betaSelected, yamlHash: yamlHash() };
    assert.deepEqual(betaSelected.formula?.ids, [alphaId, betaId]);
    assert.equal(betaSelected.formula?.selected, true);
    assert.equal(betaSelected.paths.length, 2);
    assert.ok(betaSelected.codeTones.includes("tone-7") && betaSelected.codeTones.includes("tone-2"));
    await screenshot(`selected-beta-${size}`);

    await deleteRegion(alpha);
    const deleted = await read();
    check.steps.deleted = { ...deleted, yamlHash: yamlHash() };
    assert.deepEqual(deleted.formula?.ids, [betaId]);
    assert.equal(deleted.formula?.visible, betaId);
    assert.deepEqual(deleted.formula?.toneClasses, ["tone-2"]);
    assert.equal(deleted.formula?.selected, false);
    assert.equal(deleted.paths.length, 1);
    assert.equal(deleted.formulaMarkCount, 1);
    await closePanel();
    await page.locator(".theory-scroll .theory-formula-mark").hover();
    assert.equal((await read()).paths.filter((entry) => entry.active).length, 1);
    await hoverFormulaGutter();
    const gutter = await page.evaluate(() => {
      const mark = document.querySelector(".theory-scroll .theory-formula-mark");
      const rect = mark.getBoundingClientRect();
      const hit = document.elementFromPoint(rect.right - 1, rect.top + rect.height / 2);
      return { atRightEdge: Boolean(hit && mark.contains(hit)) };
    });
    assert.equal(gutter.atRightEdge, true, `${size}: the pointer rests on the formula`);
    await screenshot(`deleted-alpha-${size}`);

    await page.keyboard.press("Control+z");
    await page.waitForFunction(
      ([expectedId, expectedTone]) => {
        const mark = document.querySelector(".theory-scroll .theory-formula-mark");
        return mark?.dataset.regionId === expectedId && mark.classList.contains(expectedTone);
      },
      [alphaId, "tone-7"],
    );
    await waitFor(2, 2);
    const undoneDelete = await read();
    check.steps.undoDelete = { ...undoneDelete, yamlHash: yamlHash() };
    assert.deepEqual(undoneDelete.formula?.ids, [alphaId, betaId]);
    assert.equal(undoneDelete.paths.length, 2);
    assert.ok(undoneDelete.paths.every((entry) => entry.active), `${size}: undo restores hover without moving the pointer`);
    await screenshot(`undo-delete-${size}`);

    await page.keyboard.press("Control+Shift+z");
    await waitFor(1, 1);
    const redoneDelete = await read();
    check.steps.redoDelete = { ...redoneDelete, yamlHash: yamlHash() };
    assert.deepEqual(redoneDelete.formula?.ids, [betaId]);
    assert.equal(redoneDelete.paths.length, 1);
    await page.keyboard.press("Control+z");
    await waitFor(2, 2);
    await closePanel();

    await selectRegion(beta);
    await openPanel();
    await page.locator(`#doc-regions-panel button[aria-label="更改区域颜色：${beta}"]`).click();
    await page.locator('#doc-regions-panel .doc-color-swatch[aria-label="颜色 4"]').click();
    await page.waitForFunction(
      (id) => {
        const mark = document.querySelector(".theory-scroll .theory-formula-mark");
        return JSON.parse(mark?.dataset.regionTones ?? "{}")[id] === 3;
      },
      betaId,
    );
    await waitForCodeTone("tone-3", "tone-2");
    const recolored = await read();
    check.steps.recolored = { ...recolored, yamlHash: yamlHash() };
    assert.deepEqual(recolored.formula?.tones, { [alphaId]: 7, [betaId]: 3 });
    assert.equal(recolored.formula?.visible, betaId);
    assert.deepEqual(recolored.formula?.toneClasses, ["tone-3"]);
    assert.equal(recolored.paths.length, 2);
    await closePanel();
    await screenshot(`recolored-beta-${size}`);

    await page.keyboard.press("Control+z");
    await page.waitForFunction(
      (id) => {
        const mark = document.querySelector(".theory-scroll .theory-formula-mark");
        return JSON.parse(mark?.dataset.regionTones ?? "{}")[id] === 2;
      },
      betaId,
    );
    await waitForCodeTone("tone-2", "tone-3");
    const colorUndone = await read();
    check.steps.colorUndone = { ...colorUndone, yamlHash: yamlHash() };
    assert.deepEqual(colorUndone.formula?.tones, { [alphaId]: 7, [betaId]: 2 });
    assert.ok(colorUndone.codeTones.includes("tone-2"));
    assert.equal(colorUndone.codeTones.includes("tone-3"), false);

    await page.keyboard.press("Control+Shift+z");
    await page.waitForFunction(
      (id) => {
        const mark = document.querySelector(".theory-scroll .theory-formula-mark");
        return JSON.parse(mark?.dataset.regionTones ?? "{}")[id] === 3;
      },
      betaId,
    );
    await waitForCodeTone("tone-3", "tone-2");
    const colorRedone = await read();
    check.steps.colorRedone = { ...colorRedone, yamlHash: yamlHash() };
    assert.deepEqual(colorRedone.formula?.tones, { [alphaId]: 7, [betaId]: 3 });
    assert.ok(colorRedone.codeTones.includes("tone-3"));
    assert.equal(colorRedone.codeTones.includes("tone-2"), false);
    await page.keyboard.press("Control+z");
    await page.waitForFunction(
      (id) => {
        const mark = document.querySelector(".theory-scroll .theory-formula-mark");
        return JSON.parse(mark?.dataset.regionTones ?? "{}")[id] === 2;
      },
      betaId,
    );

    await closePanel();
    await openTheoryDoc("other.md");
    await openTheoryDoc("ddpm.md");
    await waitFor(2, 2);
    const reopened = await read();
    check.steps.reopened = { ...reopened, yamlHash: yamlHash() };
    assert.deepEqual(reopened.formula?.ids, [alphaId, betaId]);
    assert.deepEqual(reopened.formula?.tones, { [alphaId]: 7, [betaId]: 2 });
    assert.equal(reopened.nestedFormulaMarks, 0);
    assert.equal(reopened.paths.length, 2);
    await screenshot(`reopened-${size}`);
    check.steps.follow = await checkPendingFollow(size);

    check.consoleErrors = consoleErrors.slice();
    assert.deepEqual(check.consoleErrors, []);
    results.sizes.push(check);
    save();
  }

  assert.deepEqual(consoleErrors, []);
  save();
}
