import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";

export default async function run({ page, setViewport, shot, getEvents }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  const dataDir = process.env.HERON_DATA_DIR;
  assert.ok(shots && dataDir);
  mkdirSync(shots, { recursive: true });
  const config = JSON.parse(readFileSync(path.join(dataDir, "config.json"), "utf8"));
  const root = config.recent_projects[0].root;
  const linksPath = path.join(root, "theory", "links.yaml");
  const originalLinks = existsSync(linksPath) ? readFileSync(linksPath, "utf8") : null;
  writeFileSync(
    linksPath,
    [
      "schema: 3",
      "",
      "regions:",
      "  - id: reg_e2e_missing_quote",
      "    parent_id: null",
      "    theory:",
      "      path: theory/ddpm.md",
      "      heading: []",
      "      start:",
      '        text: "this quote does not exist in the document"',
      '        prefix: ""',
      '        suffix: ""',
      "        ordinal: 1",
      '        hash: "sha256:0"',
      "      end:",
      '        text: "this quote does not exist in the document"',
      '        prefix: ""',
      '        suffix: ""',
      "        ordinal: 1",
      '        hash: "sha256:0"',
      "    color: 0",
      "    kind: definition",
      '    label: "E2E missing quote"',
      '    summary: "region used to prove the miss notice"',
      "    source: user",
      "    review: confirmed",
      "    muted: false",
      '    created_at: "2026-12-11T00:00:00+08:00"',
      '    updated_at: "2026-12-11T00:00:00+08:00"',
      "",
      "links: []",
      "",
    ].join("\n"),
  );
  const evidence = {};

  async function openWorkspace(width, height) {
    await setViewport(width, height);
    await page.waitForFunction(
      () => document.querySelector(".start-screen .recent-row") || document.querySelector(".workspace-dock"),
      null, { timeout: 30000 },
    );
    if (await page.locator(".start-screen").isVisible()) {
      await page.locator(".start-screen .recent-row").filter({ hasText: root }).click();
    }
    await page.locator(".workspace-dock").waitFor({ timeout: 30000 });
  }

  for (const [width, height] of [[1440, 900], [960, 640]]) {
    const tag = width === 1440 ? "1440" : "960";
    await openWorkspace(width, height);

    // #41: inject one content-search failure, see the per-class error + retry.
    writeFileSync(path.join(dataDir, "e2e-fail-search-project-once"), "1");
    await page.keyboard.press("Control+K").catch(() => {});
    const dialog = page.locator(".search-dialog");
    if (!(await dialog.isVisible().catch(() => false))) {
      await dialog.waitFor({ timeout: 10000 }).catch(() => {});
    }
    const input = page.getByLabel("搜索文件与原理区域");
    await input.fill("ddpm");
    await page.waitForTimeout(600);
    const contentRetry = page.locator("button").filter({ hasText: "重试内容搜索" });
    const sawContentError = (await contentRetry.count()) > 0;
    evidence[`searchFault${tag}`] = sawContentError;
    await shot(`${shots}/search-nav-search-fault-${tag}.png`);
    if (sawContentError) {
      await contentRetry.first().click();
      await page.waitForFunction(
        () => ![...document.querySelectorAll("button")].some((b) => b.textContent?.includes("重试内容搜索")),
        null, { timeout: 30000 },
      );
      evidence[`searchRetry${tag}`] = true;
    }
    // #42: composition Enter must not open a result or close the dialog.
    await page.evaluate(() => {
      const el = document.querySelector(".search-dialog");
      const ev = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true });
      Object.defineProperty(ev, "isComposing", { value: true });
      Object.defineProperty(ev, "keyCode", { value: 229 });
      el.dispatchEvent(ev);
    });
    await page.waitForTimeout(400);
    evidence[`imeNoOpen${tag}`] = await dialog.isVisible();
    await dialog.evaluate((el) => el.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true })));
    await page.waitForTimeout(300);

    // #43: filter excludes the selected module -> detail follows visible set.
    await page.getByRole("button", { name: "算法", exact: true }).click();
    await page.waitForTimeout(1500);
    const algoView = page.locator(".algorithms-view");
    const allFilter = algoView.locator(".status-filters button").first();
    if (await allFilter.count()) {
      await allFilter.click();
      await page.waitForTimeout(400);
    }
    const detailText = () => algoView.locator(".module-detail").innerText().catch(() => "");
    const before = await detailText();
    const selectedName = (await algoView.locator(".module-item.is-selected .module-item-name").innerText().catch(() => "")).trim();
    if (!selectedName) {
      throw new Error(`#43 measurement vacuous at ${tag}: no selected module name in the rendered DOM`);
    }
    assert.ok(before.includes(selectedName), `#43 ${tag}: detail does not show the selected module before filtering`);
    const filterButtons = algoView.locator(".status-filters button");
    if ((await filterButtons.count()) > 2) {
      await filterButtons.nth(2).click();
      await page.waitForTimeout(600);
    }
    const after = await detailText();
    const jumpButtons = await algoView.locator(".module-detail button.path-link").count();
    assert.equal(after.includes(selectedName), false, `#43 ${tag}: filtered-out module still in detail`);
    assert.equal(jumpButtons, 0, `#43 ${tag}: jump buttons for the filtered-out module are present`);
    evidence[`algoFilter${tag}`] = { selectedName, beforeHasName: before.includes(selectedName), afterHasSelected: after.includes(selectedName), jumpButtons };
    await shot(`${shots}/search-nav-algo-${tag}.png`);
    if (tag === "1440") {
      // B1: first region click while the footer disclosure is open must locate
      // or report a miss, never silently do nothing.
      await page.getByRole("button", { name: "工作区", exact: true }).click();
      await page.waitForTimeout(600);
      const explorer = page.locator(".explorer-row");
      if ((await explorer.filter({ hasText: /^theory$/ }).count()) === 0) {
        await explorer.filter({ hasText: "theory" }).first().click();
        await page.waitForTimeout(300);
      }
      await explorer.filter({ hasText: "ddpm.md" }).first().click();
      await page.waitForTimeout(1200);
      await page.locator(".doc-path-row button").filter({ hasText: "更多" }).first().click();
      await page.getByRole("menuitem", { name: /原理区域/ }).first().click();
      await page.locator("#doc-regions-panel .doc-region").first().click();
      const notice = page.locator(".doc-link-notice");
      await notice.waitFor({ timeout: 10000 });
      const noticeText = await notice.innerText();
      evidence.b1Notice = noticeText.includes("暂时无法定位");
      assert.equal(evidence.b1Notice, true, `B1 notice missing: ${noticeText}`);
      await shot(`${shots}/search-nav-b1-region-miss-${tag}.png`);
    }
  }

  if (originalLinks === null) {
    rmSync(linksPath, { force: true });
  } else {
    writeFileSync(linksPath, originalLinks);
  }

  const consoleErrors = (await getEvents()).map((event) => event.params?.text ?? event);
  writeFileSync(path.join(shots, "search-navigation.json"), JSON.stringify({
    run_sha: process.env.HERON_E2E_COMMIT ?? null,
    ...evidence,
    console_errors: consoleErrors,
  }, null, 2));
  console.log("search-navigation: assertions passed");
}
