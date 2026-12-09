import assert from "node:assert/strict";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

export default async function run({ page, setViewport, getEvents }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  const root = process.env.HERON_ISSUE48_PROJECT;
  const fixture = process.env.HERON_ISSUE48_BASE;
  assert.ok(shots && root && fixture, "Set HERON_E2E_SHOTS, HERON_ISSUE48_PROJECT and HERON_ISSUE48_BASE");
  assert.ok(path.resolve(root).startsWith(`${path.resolve("tmp/dev")}${path.sep}`));
  mkdirSync(shots, { recursive: true });
  const registry = path.join(root, "theory/links.yaml");
  const base = readFileSync(fixture, "utf8").replace(/\r\n/g, "\n");
  assert.match(base, /\nlinks: \[\]/);
  // Give the candidate list enough matching rows to exercise actual scroll overflow.
  const seeded = base.replace(/^  summary:.*$/gm, "  summary: n_samples train_steps timesteps Parameters");
  const externalRegion = seeded.split("\nlinks:")[0].split(/\n(?=- id: )/).at(-1)
    .trimEnd().replace(/^- id: .*$/m, "- id: reg_issue48_external")
    .replace(/^  label: .*$/m, "  label: Issue 48 external region");
  const baseline = process.env.HERON_ISSUE48_BASELINE === "1";
  const results = {};
  const candidate = page.locator(".source-theory-candidates");
  const editor = page.locator(".source-link-editor");
  const readRegistry = () => readFileSync(registry, "utf8");
  const takeShot = (name) => page.screenshot({ path: path.join(shots, `${name}.png`) });

  async function openMenu(label, panel) {
    await page.keyboard.press("Shift+F10");
    await page.getByRole("menuitem", { name: label, exact: true }).click();
    await panel.waitFor();
  }

  async function selectCode() {
    await page.locator("#unified-code-pane .monaco-editor").click({ position: { x: 150, y: 80 } });
    await page.keyboard.press("Control+Home");
    for (let line = 0; line < 20; line++) await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Home");
    for (let line = 0; line < 3; line++) await page.keyboard.press("Shift+ArrowDown");
    await page.getByText("已选 4 行", { exact: true }).waitFor();
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  }

  async function measure(panel, name) {
    const notice = panel.getByRole("status");
    await notice.waitFor();
    const focus = () => panel.evaluate(element => {
      const active = document.activeElement;
      return {
        inside: element.contains(active), tag: active?.tagName, role: active?.getAttribute("role"),
        className: active?.className, label: active?.getAttribute("aria-label") ?? active?.labels?.[0]?.firstChild?.textContent?.trim(),
        text: active?.textContent?.trim().slice(0, 120),
      };
    });
    const activeElement = await focus();
    const styles = await notice.evaluate(el => {
      const { color, lineHeight } = getComputedStyle(el);
      return { color, lineHeight };
    });
    const text = await notice.innerText();
    await takeShot(`${name}-conflict`);
    await page.keyboard.press("Tab");
    const afterTab = await focus();
    const bottom = await panel.evaluate(element => {
      const scroll = element.querySelector(".source-context-body") ?? element;
      scroll.scrollTop = scroll.scrollHeight;
      const header = element.querySelector("header");
      const title = header.querySelector("strong");
      const close = header.querySelector("button");
      const notice = element.querySelector(".source-context-notice");
      const rect = (el) => el.getBoundingClientRect();
      const box = (el) => rect(el).toJSON();
      const hit = (el) => {
        const { x, y, width, height } = rect(el);
        const at = document.elementFromPoint(x + width / 2, y + height / 2);
        return { matches: el.contains(at), tag: at?.tagName, className: at?.className };
      };
      const clip = rect(element);
      const fullyVisible = (el) => {
        const bounds = rect(el);
        return bounds.top >= Math.max(0, clip.top) && bounds.bottom <= Math.min(innerHeight, clip.bottom) &&
          bounds.left >= Math.max(0, clip.left) && bounds.right <= Math.min(innerWidth, clip.right) &&
          [bounds.top + 1, bounds.bottom - 1].every(y => el.contains(document.elementFromPoint(bounds.x + bounds.width / 2, y)));
      };
      const overlaps = (a, b) => a.top < b.bottom && b.top < a.bottom && a.left < b.right && b.left < a.right;
      return {
        panel: box(element), header: box(header), title: box(title), close: box(close), notice: box(notice),
        titleHit: hit(title), closeHit: hit(close), noticeHit: hit(notice),
        titleVisible: fullyVisible(title), closeVisible: fullyVisible(close),
        overlapsNotice: overlaps(rect(header), rect(notice)),
        scrollTop: scroll.scrollTop, maxScrollTop: scroll.scrollHeight - scroll.clientHeight,
      };
    });
    await takeShot(`${name}-bottom`);
    return { styles, text, activeElement, afterTab, bottom };
  }

  async function verifyClose(panel, measurement) {
    const { close, closeHit } = measurement.bottom;
    if (!closeHit.matches) return false;
    await page.mouse.click(close.x + close.width / 2, close.y + close.height / 2);
    await panel.waitFor({ state: "detached" });
    return true;
  }

  try {
    for (const [width, height] of [[1440, 900], [960, 640]]) {
      const size = `${width}x${height}`;
      await setViewport(1440, 900);
      writeFileSync(registry, seeded);
      await page.reload();
      const recent = page.locator(".recent-row").first();
      const workspace = page.locator(".unified-workspace");
      await recent.or(workspace).first().waitFor();
      if (await recent.isVisible()) await recent.click();
      await workspace.waitFor();
      await page.locator("#project-switcher-button").click();
      await page.getByRole("menuitem", { name: "重置布局" }).click();
      const code = page.locator('.explorer-row[data-path="code/ddpm.py"]');
      if (!(await code.count())) await page.locator('.explorer-row[data-path="code"]').click();
      await code.click();
      const help = page.getByRole("button", { name: "关闭分栏使用提示" });
      if (await help.isVisible()) await help.click();
      await setViewport(width, height);
      const viewport = await page.evaluate(() => [innerWidth, innerHeight, devicePixelRatio]);
      assert.deepEqual(viewport, [width, height, 1]);

      await selectCode();
      await openMenu("关联理论 / 检索候选", candidate);
      await candidate.locator("select").selectOption("reg_clone_2");
      const outside = seeded.replace("\nlinks:", `\n${externalRegion}\nlinks:`);
      writeFileSync(registry, outside);
      const add = candidate.getByRole("button", { name: "关联所选区域" });
      await add.click();
      const candidateState = await measure(candidate, `${size}-candidate`);
      assert.match(candidateState.text, /外部改动已保留/);
      assert.equal(readRegistry(), outside);
      candidateState.closeClicked = await verifyClose(candidate, candidateState);
      if (candidateState.closeClicked) {
        await selectCode();
        await openMenu("关联理论 / 检索候选", candidate);
        await candidate.locator("select").selectOption("reg_clone_2");
      }
      await add.click();
      await candidate.waitFor({ state: "detached" });
      assert.match(readRegistry(), /reg_issue48_external/);

      await selectCode();
      await openMenu("编辑关联", editor);
      const update = editor.getByRole("button", { name: "保存关联" });
      if (width === 1440) {
        const textarea = await editor.locator("textarea").boundingBox();
        await page.mouse.move(textarea.x + textarea.width - 4, textarea.y + textarea.height - 4);
        await page.mouse.down();
        await page.mouse.move(textarea.x + textarea.width - 4, height - 3, { steps: 12 });
        await page.mouse.up();
      }
      await editor.locator("textarea").fill("local edit");
      const externalEdit = readRegistry().replace(/^  note:.*$/m, "  note: issue48-external-edit");
      writeFileSync(registry, externalEdit);
      await update.click();
      const editorState = await measure(editor, `${size}-editor`);
      assert.match(editorState.text, /角色和说明/);
      assert.equal(readRegistry(), externalEdit);
      editorState.closeClicked = await verifyClose(editor, editorState);
      if (!editorState.closeClicked) {
        await editor.evaluate(el => { el.scrollTop = 0; });
        await editor.getByRole("button", { name: "关闭编辑" }).click();
      }

      await selectCode();
      await openMenu("编辑关联", editor);
      const remove = editor.getByRole("button", { name: "解除关联", exact: true });
      const confirm = editor.getByRole("button", { name: "确认解除关联", exact: true });
      await remove.click();
      const externalDelete = readRegistry().replace(/^  note:.*$/m, "  note: issue48-external-delete");
      const targetId = externalDelete.split("\nlinks:")[1].match(/^- id: (\S+)$/m)[1];
      writeFileSync(registry, externalDelete);
      await confirm.click();
      const deleteState = await measure(editor, `${size}-delete`);
      assert.match(deleteState.text, /外部改动已保留/);
      const preserved = readRegistry();
      assert.equal(preserved, externalDelete);
      assert.ok(preserved.includes(`- id: ${targetId}`));
      assert.equal(await editor.locator("textarea").inputValue(), "issue48-external-delete");
      await remove.click();
      assert.equal(readRegistry(), externalDelete, "arming retry does not write");
      await confirm.click();
      await editor.waitFor({ state: "detached" });
      const deleted = readRegistry();
      assert.ok(!deleted.includes(`- id: ${targetId}`));
      assert.match(deleted, /reg_issue48_external/);
      assert.match(deleted, /links: \[\]/);
      await takeShot(`${size}-delete-retried`);
      let deleteHistory;
      if (!baseline) {
        await page.locator(".source-context-notice:not(.is-inline)").click();
        await page.keyboard.press("Control+z");
        await page.getByText("已撤销上一步改动。", { exact: true }).first().waitFor();
        const undone = readRegistry();
        assert.ok(undone.includes(`- id: ${targetId}`));
        assert.match(undone, /note: issue48-external-delete/);
        assert.match(undone, /reg_issue48_external/);
        await takeShot(`${size}-delete-undone`);
        await page.keyboard.press("Control+y");
        await page.getByText("已重做上一步改动。", { exact: true }).first().waitFor();
        assert.equal(readRegistry(), deleted);
        await takeShot(`${size}-delete-redone`);
        deleteHistory = { undoRestoredExternalNote: true, redoRestoredDeletedRegistry: true };
      }

      results[size] = { viewport, candidate: candidateState, editor: editorState, deletion: {
        ...deleteState, targetId, externalEditPreserved: preserved === externalDelete,
        targetPresentAfterConflict: preserved.includes(`- id: ${targetId}`),
        targetDeletedAfterRetry: !deleted.includes(`- id: ${targetId}`), deleteHistory,
      } };
      writeFileSync(path.join(shots, "notice-consistency.json"), JSON.stringify({ results, consoleErrors: getEvents() }, null, 2));

      if (!baseline) {
        assert.deepEqual(editorState.styles, candidateState.styles);
        for (const state of [candidateState, editorState]) {
          assert.ok(state.bottom.titleVisible && state.bottom.closeVisible && state.closeClicked, JSON.stringify(state.bottom));
          assert.ok(state.bottom.noticeHit.matches && !state.bottom.overlapsNotice, JSON.stringify(state.bottom));
          assert.ok(state.bottom.scrollTop > 0, "panel content must actually scroll");
          assert.equal(state.bottom.scrollTop, state.bottom.maxScrollTop);
        }
        assert.equal(deleteState.text, "外部改动已保留，已重新载入；请再次点击解除关联。");
        for (const [state, label] of [[candidateState, "选择已有理论区域"], [editorState, "角色"], [deleteState, "角色"]]) {
          assert.equal(state.activeElement.role, "status");
          assert.ok(state.activeElement.inside && state.afterTab.inside);
          assert.equal(state.afterTab.tag, "SELECT");
          assert.equal(state.afterTab.label, label);
        }
      }
    }
  } finally {
    writeFileSync(registry, base);
  }
}
