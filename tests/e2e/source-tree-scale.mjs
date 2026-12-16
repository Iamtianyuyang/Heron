import assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import path from "node:path";

/**
 * Runs against a disposable copy of a pinned large repository. This is an
 * opt-in scale check because it copies the checkout into an isolated fixture.
 */
export default async function sourceTreeScale(h) {
  const { page, setViewport, sleep, shot } = h;
  const shots = process.env.HERON_E2E_SHOTS;
  const report = { viewport: [1920, 1080] };
  page.setDefaultTimeout(15000);
  await setViewport(1920, 1080);

  async function capture(name) {
    return shot(path.join(shots, name));
  }
  async function scrollUntil(locator, predicate) {
    for (const top of [0, 500, 1000, 2000, 4000, 8000, 16000, 32000, 999999]) {
      await page.locator(".deep-tree").evaluate((element, value) => {
        element.scrollTop = value;
        element.dispatchEvent(new Event("scroll"));
      }, top);
      await sleep(25);
      if (await predicate(locator)) return locator;
    }
    throw new Error("virtualized row never entered the viewport");
  }
  async function enterScope(target) {
    const locator = page.locator(`.deep-segment[title="进入 ${target}"]`);
    await scrollUntil(locator, async (candidate) => (await candidate.count()) > 0);
    await locator.first().click();
    await page.locator(`.explorer-scope button[title="${target}"]`).waitFor();
    await sleep(90);
  }

  let capturedFailure = false;
  try {
    await page.locator(".recent-row").first().click();
    await page.locator(".deep-explorer").waitFor();
    await page.locator('.deep-segment[title="进入 code"]').waitFor();
    await sleep(180);
    assert.equal(await page.locator(".explorer-truncated").count(), 0,
      "the lazy explorer must not inherit the legacy tree's truncation badge");

    const root = await page.evaluate(() => ({
      firstSegment: document.querySelector(".deep-segment")?.textContent?.trim(),
      crumb: document.querySelector(".explorer-scope button[aria-current]")?.textContent?.trim(),
      filesRendered: document.querySelectorAll(".deep-row").length,
    }));
    report.root = root;
    assert.equal(root.firstSegment, "code");
    assert.equal(root.crumb, "项目根目录");
    await capture("vllm-root.png");

    // Enter the real repository, then navigate to a directory whose only
    // child is another directory (Mamba's generated selective-state configs).
    await page.locator('.deep-segment[title="进入 code"]').click();
    await page.locator('.explorer-scope button[title="code"]').waitFor();
    for (const target of [
      "code/vllm",
      "code/vllm/model_executor",
      "code/vllm/model_executor/layers",
      "code/vllm/model_executor/layers/mamba",
      "code/vllm/model_executor/layers/mamba/ops",
    ]) {
      await enterScope(target);
    }
    const configs = "code/vllm/model_executor/layers/mamba/ops/configs";
    const terminal = `${configs}/selective_state_update`;
    const chain = page.locator(`.deep-row[data-path="${terminal}"]`);
    await scrollUntil(chain, async (candidate) => (await candidate.count()) > 0);
    const chainNames = await chain.locator(".deep-segment").allTextContents();
    report.compactChain = chainNames.map((name) => name.trim());
    assert.deepEqual(report.compactChain, ["configs", "selective_state_update"]);
    await capture("vllm-compact-chain.png");

    await chain.locator(".deep-twist").click();
    await sleep(160);
    assert.equal(await chain.getAttribute("aria-expanded"), "true");
    const generatedRows = await page.locator(`.deep-row[data-path^="${terminal}/"]`).count();
    report.generatedRowsVisible = generatedRows;
    assert.ok(generatedRows > 0, "expanding the compact chain should reveal its generated files");
    await capture("vllm-chain-expanded.png");

    // Ctrl+P finds a file beyond the first 4000 tree entries. Type with the
    // actual keyboard path, wait for disk search, then use Enter to open it.
    await page.keyboard.press("Control+p");
    const dialog = page.locator(".search-dialog");
    await dialog.waitFor();
    assert.match(await dialog.locator("input").getAttribute("placeholder"), /文件名/);
    const started = Date.now();
    await page.keyboard.type("flash_attn.py");
    const first = page.locator(".search-result").first();
    await first.waitFor();
    report.quickOpenMs = Date.now() - started;
    report.quickOpenFirst = (await first.getAttribute("title"))?.split("\n")[0];
    assert.equal(report.quickOpenFirst, "code/vllm/v1/attention/backends/flash_attn.py");
    await capture("vllm-quick-open.png");
    await page.keyboard.press("Enter");
    await dialog.waitFor({ state: "detached" });
    await page.locator(".file-tab-main").filter({ hasText: "flash_attn.py" }).waitFor();
    // Monaco renders spaces as non-breaking spaces inside each line.
    const editorHas = (pattern) => page.waitForFunction((source) =>
      [...document.querySelectorAll(".source-editor-root .view-line")]
        .some((line) => new RegExp(source).test((line.textContent ?? "").replace(/\u00a0/g, " "))),
    pattern);
    await editorHas("vLLM project");

    // The third navigation view is derived from the open file, not from a
    // hard-coded list: class/method rows jump directly to source lines.
    await page.getByText("代码结构", { exact: true }).first().click();
    const outline = page.locator(".code-outline .outline-row");
    await outline.first().waitFor();
    const names = await outline.locator(".outline-name").allTextContents();
    report.outlineCount = names.length;
    assert.ok(names.includes("FlashAttentionBackend"));
    assert.ok(names.includes("FlashAttentionImpl"));
    assert.ok(names.includes("forward"));
    assert.ok(names.includes("_get_scheduler_metadata"));
    // The narrow navigation must still show ordinary vLLM declarations in
    // full. Longer generated identifiers can truncate visually and keep their
    // qualified name in the button tooltip / accessible label.
    report.outlineClipped = await outline.locator(".outline-name").evaluateAll((items) =>
      items.filter((item) => item.scrollWidth > item.clientWidth).map((item) => item.textContent?.trim()),
    );
    for (const name of ["FlashAttentionBackend", "FlashAttentionImpl", "forward", "get_name"]) {
      assert.ok(!report.outlineClipped.includes(name), `${name} should be readable without truncation`);
    }
    await outline.filter({ hasText: "FlashAttentionImpl" }).first().click();
    await editorHas("class FlashAttentionImpl");
    const activeOutline = page.locator('.code-outline .outline-row[aria-current="location"]');
    await activeOutline.filter({ hasText: "FlashAttentionImpl" }).waitFor();
    const activeOutlineVisible = await activeOutline.evaluate((row) => {
      const bounds = row.getBoundingClientRect();
      const list = row.closest(".outline-list")?.getBoundingClientRect();
      return !!list && bounds.top >= list.top - 1 && bounds.bottom <= list.bottom + 1;
    });
    report.activeOutline = (await activeOutline.getAttribute("title"))?.split("\n")[0];
    assert.ok(activeOutlineVisible, "the active declaration should stay visible in the outline");
    assert.match(report.activeOutline ?? "", /^FlashAttentionImpl · 类$/);
    await sleep(120);
    await capture("vllm-code-structure.png");

    // Ctrl+T is intentionally scoped to the current file. Its footer says so
    // and Enter jumps to the declaration's real line.
    await page.keyboard.press("Control+t");
    await dialog.waitFor();
    assert.match(await dialog.locator("input").getAttribute("placeholder"), /当前文件/);
    await page.keyboard.type("forward");
    await first.waitFor();
    report.symbolFirst = (await first.getAttribute("title"))?.split("\n")[0];
    assert.match(report.symbolFirst ?? "", /FlashAttentionImpl\.forward/);
    await page.keyboard.press("Enter");
    await dialog.waitFor({ state: "detached" });
    await editorHas("def\\s+forward\\b");

    // Read the native raw contract as evidence that the new explorer is not
    // merely showing files the old truncated tree already contained.
    report.native = await page.evaluate(async () => {
      const { commands } = await import(`${location.origin}/src/lib/bindings.ts`);
      const tree = await commands.getProjectTree();
      const quick = await commands.searchProjectPaths("flash_attn.py", null, 80);
      const target = "code/vllm/v1/attention/backends/flash_attn.py";
      return {
        legacyEntries: tree.entries.length,
        legacyTruncated: tree.truncated,
        legacyContainsTarget: tree.entries.some((entry) => entry.path === target),
        quickScanned: quick.scanned,
        quickTruncated: quick.truncated,
        quickFirst: quick.entries[0]?.path,
      };
    });
    assert.equal(report.native.legacyEntries, 4000);
    assert.equal(report.native.legacyTruncated, true);
    assert.equal(report.native.legacyContainsTarget, false);
    assert.equal(report.native.quickFirst, "code/vllm/v1/attention/backends/flash_attn.py");
    assert.ok(report.native.quickScanned > 4000);
  } catch (error) {
    // Keep the final visible state for a failed interaction; the report below
    // records the active tab and editor lines without masking the error.
    try {
      report.failure = await page.evaluate(() => ({
        activeTab: document.querySelector(".file-tab.is-active .file-tab-main")?.textContent?.trim(),
        lines: [...document.querySelectorAll(".source-editor-root .view-line")]
          .slice(0, 8).map((line) => line.textContent),
        editorText: document.querySelector(".source-editor-root")?.textContent?.slice(0, 200),
      }));
      await capture("vllm-failure.png");
      capturedFailure = true;
    } catch { /* preserve the original failure */ }
    throw error;
  } finally {
    writeFileSync(path.join(shots, "source-tree-vllm.json"), JSON.stringify(report, null, 2));
    console.log("SOURCE_TREE_VLLM", JSON.stringify(report), capturedFailure ? "(failure screenshot saved)" : "");
  }
}
