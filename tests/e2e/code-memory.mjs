import assert from "node:assert/strict";
import { appendFileSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

/**
 * Exercises code structure and 找实现 against a disposable copy of a real
 * project (HERON_E2E_CBM_PROJECT) or the small seeded C++/CUDA/Python fixture.
 * With codebase-memory-mcp installed, the external outline and location index
 * must be used; without it the local fallback is checked instead.
 */
export default async function codeMemory(h) {
  const { page, setViewport, sleep, shot } = h;
  const shots = process.env.HERON_E2E_SHOTS;
  const root = path.resolve(process.env.HERON_DATA_DIR, "../project");
  const flash = existsSync(path.join(root, "code", "flash_attn", "modules", "mha.py"));
  const pythonFile = flash ? "mha.py" : "demo.py";
  const pythonPath = flash ? "code/flash_attn/modules/mha.py" : "code/demo.py";
  const cppFile = flash ? "flash_fwd_kernel.h" : "kernel.cu";
  const cppSymbol = "compute_attn_1rowblock";
  const expectMemory =
    Boolean(process.env.HERON_E2E_CBM_PROJECT) ||
    process.env.HERON_E2E_EXPECT_CODE_MEMORY === "1";
  const report = { flash, expectMemory };
  const capture = async (name) => shot(path.join(shots, name));
  page.setDefaultTimeout(15000);
  await setViewport(1920, 1080);

  async function quickOpen(fileName) {
    await page.keyboard.press("Control+p");
    const dialog = page.locator(".search-dialog");
    await dialog.waitFor();
    await dialog.locator("input").fill(fileName);
    const first = dialog.locator(".search-result").first();
    await first.waitFor({ timeout: 20000 });
    const title = (await first.getAttribute("title"))?.split("\n")[0] ?? "";
    await page.keyboard.press("Enter");
    await dialog.waitFor({ state: "detached" });
    return title;
  }

  async function showStructure() {
    const button = page.getByText("代码结构", { exact: true }).first();
    if (await button.count()) await button.click();
    await page.locator(".code-outline").waitFor();
  }

  async function waitSource(name) {
    await page.locator(".source-path-text").filter({ hasText: name }).waitFor();
    await page.locator(".source-editor-root .view-line").first().waitFor();
  }

  async function waitProvider() {
    await page.waitForFunction(() => {
      const text = document.querySelector(".code-outline .outline-source")?.textContent ?? "";
      return text.includes("结构来自 codebase-memory-mcp") ||
        (text.includes("本地解析") && !text.includes("正在"));
    }, undefined, { timeout: 60000 });
    return (await page.locator(".code-outline .outline-source").innerText()).trim();
  }

  let capturedFailure = false;
  try {
    await page.locator(".recent-row").first().click();
    await page.locator(".reading-desk").waitFor();
    await page.locator(".monaco-editor .view-lines, .doc-markdown").first().waitFor();

    const opened = await quickOpen(pythonFile);
    report.pythonOpen = opened;
    await waitSource(pythonFile);
    await showStructure();
    const pythonProvider = await waitProvider();
    report.pythonProvider = pythonProvider;
    const external = pythonProvider.includes("结构来自 codebase-memory-mcp");
    if (!external && expectMemory) {
      throw new Error(`codebase-memory-mcp outline was expected but the UI showed: ${pythonProvider}`);
    }
    const pythonNames = await page.locator(".code-outline .outline-name").allTextContents();
    report.pythonOutline = pythonNames;
    assert.ok(pythonNames.includes("FlashSelfAttention"), "Python outline should include FlashSelfAttention");
    assert.ok(pythonNames.includes("forward"), "Python outline should include forward");
    await capture("code-memory-python.png");

    if (external) {
      await page.keyboard.press("Control+t");
      const dialog = page.locator(".search-dialog");
      await dialog.waitFor();
      await page.keyboard.type("FlashSelfAttention.forward");
      const result = dialog.locator(".search-result").first();
      await result.waitFor();
      report.symbolSearch = (await result.getAttribute("title"))?.split("\n")[0] ?? "";
      assert.match(report.symbolSearch, /FlashSelfAttention\.forward/);
      await page.keyboard.press("Enter");
      await dialog.waitFor({ state: "detached" });
      const active = page.locator('.code-outline .outline-row[aria-current="location"]');
      await active.filter({ hasText: "forward" }).waitFor();
      assert.match((await active.getAttribute("title")) ?? "", /^FlashSelfAttention\.forward · /);
      await capture("code-memory-python-symbol.png");
    }

    const cppOpened = await quickOpen(cppFile);
    report.cppOpen = cppOpened;
    await waitSource(cppFile);
    await sleep(200);
    const cppProvider = external ? await waitProvider() : pythonProvider;
    report.cppProvider = cppProvider;
    if (external) {
      assert.ok(cppProvider.includes("结构来自 codebase-memory-mcp"));
      const row = page.locator(".code-outline .outline-row").filter({ hasText: cppSymbol });
      await row.first().waitFor({ timeout: 60000 });
      const cppNames = await page.locator(".code-outline .outline-name").allTextContents();
      report.cppOutline = cppNames;
      assert.ok(cppNames.includes(cppSymbol));
      await capture("code-memory-cuda.png");

      await page.keyboard.press("Control+t");
      const dialog = page.locator(".search-dialog");
      await dialog.waitFor();
      await page.keyboard.type(cppSymbol);
      const result = dialog.locator(".search-result").first();
      await result.waitFor();
      report.cppSymbolSearch = (await result.getAttribute("title"))?.split("\n")[0] ?? "";
      assert.match(report.cppSymbolSearch, new RegExp(cppSymbol));
      await page.keyboard.press("Enter");
      await dialog.waitFor({ state: "detached" });
      const active = page.locator('.code-outline .outline-row[aria-current="location"]');
      await active.filter({ hasText: cppSymbol }).waitFor();
      await capture("code-memory-cuda-symbol.png");

      await quickOpen("attention.md");
      await page.locator(".doc-markdown").filter({ hasText: "FlashSelfAttention computes" }).waitFor();
      const footerTrigger = page.getByRole("button", { name: /^原理区域 \d+ 个/ });
      await footerTrigger.click();
      const panel = page.locator("#doc-regions-panel");
      await panel.waitFor();
      await panel.locator(".doc-region").filter({ hasText: "FlashSelfAttention 原理" }).click();
      // Selecting a region closes the footer panel; reopen it for the action.
      await footerTrigger.click();
      await panel.waitFor();
      await page.getByRole("button", { name: "找实现", exact: true }).click();
      const candidate = page.locator(".doc-candidates .doc-candidate").first();
      await candidate.waitFor({ timeout: 30000 });
      const rows = await page.locator(".doc-candidates .doc-candidate").allInnerTexts();
      report.candidates = rows;
      assert.ok(
        rows.some((text) => text.includes("codebase-memory-mcp")),
        `expected a codebase-memory-mcp candidate, got: ${rows.join(" | ")}`,
      );
      assert.ok(
        rows.some((text) => text.includes(pythonFile) || text.includes(cppFile) || text.includes("kernel.cu")),
        `expected a code file candidate, got: ${rows.join(" | ")}`,
      );
      await capture("code-memory-locate.png");
      await page.locator(".doc-candidates .doc-candidate-jump").first().click();
      await page.locator(".doc-candidates").waitFor({ state: "detached" });
      await capture("code-memory-locate-open.png");

      // A saved source change is detected by the external index and appears
      // in the outline after the file is reopened.
      const target = path.join(root, pythonPath);
      const original = readFileSync(target, "utf8");
      appendFileSync(target, "\n\ndef e2e_memory_refresh_probe():\n    return 1\n");
      await quickOpen(cppFile);
      await sleep(200);
      await quickOpen(pythonFile);
      await waitSource(pythonFile);
      await showStructure();
      const refreshedProvider = await waitProvider();
      assert.ok(refreshedProvider.includes("结构来自 codebase-memory-mcp"));
      await page.locator(".code-outline .outline-row")
        .filter({ hasText: "e2e_memory_refresh_probe" })
        .first()
        .waitFor({ timeout: 90000 });
      report.refreshProbe = "e2e_memory_refresh_probe";
      writeFileSync(target, original);
      await capture("code-memory-refresh.png");
    } else {
      // Without the external tool the local parser and explanatory C/C++ state
      // remain available.
      await sleep(300);
      const text = await page.locator(".code-outline").innerText();
      report.cppFallback = text;
      assert.ok(
        text.includes("这个文件类型暂不生成结构树") || text.includes("本地解析"),
        "C/C++ file should keep an explanatory local fallback",
      );
      await capture("code-memory-fallback.png");
    }
  } catch (error) {
    try {
      report.failure = await page.evaluate(() => ({
        outline: document.querySelector(".code-outline")?.innerText?.slice(0, 800),
        tab: document.querySelector(".file-tab.is-active .file-tab-main")?.textContent?.trim(),
        dialog: document.querySelector(".search-dialog")?.innerText?.slice(0, 300),
      }));
      await capture("code-memory-failure.png");
      capturedFailure = true;
    } catch { /* Keep the original failure. */ }
    throw error;
  } finally {
    writeFileSync(
      path.join(shots, "code-memory.json"),
      JSON.stringify(report, null, 2),
    );
    console.log("CODE_MEMORY", JSON.stringify(report), capturedFailure ? "(failure screenshot saved)" : "");
  }
}
