import assert from "node:assert/strict";

const CLOSE_DELAY_MS = Number(process.env.HERON_E2E_CLOSE_DELAY_MS ?? 3000);

/**
 * Real-window check for the project-transition fix: a close that takes time
 * holds the workspace busy, refuses a second project action, leaves no tree
 * behind, and the next open binds to its own project and tree. The close and
 * reopen cycle runs at 1440x900 and again at 960x640, so the busy gating is
 * asserted at both widths.
 *
 * The close IPC is delayed in the page so the transition window is observable
 * without a slow backend; every click still goes through the app's controls.
 */
export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;

  await setViewport(1440, 900);
  await page.waitForFunction(
    () =>
      document.querySelector(".start-screen .recent-row") ||
      document.querySelector(".unified-workspace"),
    null,
    { timeout: 60000 },
  );

  const recent = page.locator(".start-screen .recent-row").first();
  if (await page.locator(".unified-workspace").count()) {
    throw new Error("the isolated instance must start on the start screen");
  }
  await recent.waitFor({ timeout: 30000 });
  const root = (await recent.locator(".recent-path").innerText()).trim();
  assert.ok(root, "the seeded recent project must expose its root");
  await recent.click();
  await page.locator(".unified-workspace").waitFor({ timeout: 30000 });
  await page.waitForFunction(
    () => document.querySelectorAll(".explorer-row").length > 0,
    null,
    { timeout: 30000 },
  );
  assert.equal(
    (await page.locator(".project-switcher-path").innerText()).trim(),
    root,
    "the opened workspace must show the seeded project",
  );

  // Delay only the close_project IPC response; the command itself is real.
  // __TAURI_INTERNALS__.invoke is non-writable, so the delay goes on the
  // custom-protocol fetch that carries the command.
  await page.evaluate((delay) => {
    const originalFetch = window.fetch.bind(window);
    window.__HERON_CLOSE_INVOCATIONS__ = 0;
    window.fetch = (input, init) => {
      const url = typeof input === "string" ? input : input.url;
      if (url.includes("close_project")) {
        window.__HERON_CLOSE_INVOCATIONS__ += 1;
        return new Promise((resolve, reject) => {
          window.setTimeout(
            () => originalFetch(input, init).then(resolve, reject),
            delay,
          );
        });
      }
      return originalFetch(input, init);
    };
  }, CLOSE_DELAY_MS);

  const switcher = page.locator("#project-switcher-button");

  async function closeAndAssertGating(width) {
    const before = await page.evaluate(() => window.__HERON_CLOSE_INVOCATIONS__);
    await switcher.click();
    await page.getByRole("menuitem", { name: "关闭项目" }).click();
    await page.waitForFunction(
      (count) => window.__HERON_CLOSE_INVOCATIONS__ === count + 1,
      before,
      { timeout: 5000 },
    );

    // While the close is in flight the workspace stays on screen, but every
    // project action is gated so a second transition cannot start.
    assert.equal(
      await page.locator(".unified-workspace").count(),
      1,
      `the workspace remains until the backend close resolves at ${width}px`,
    );
    await switcher.click();
    const refreshItem = page.getByRole("menuitem", { name: "刷新项目" });
    const closeItem = page.getByRole("menuitem", { name: "关闭项目" });
    await refreshItem.waitFor({ timeout: 5000 });
    assert.equal(
      await refreshItem.isDisabled(),
      true,
      `刷新项目 must be gated during the close at ${width}px`,
    );
    assert.equal(
      await closeItem.isDisabled(),
      true,
      `关闭项目 must be gated during the close at ${width}px`,
    );
    if (shots) await shot(`${shots}/project-close-busy-${width}.png`);
    await page.keyboard.press("Escape");

    // The close finishes into the start screen with no workspace or tree.
    await page.locator(".start-screen").waitFor({ timeout: 30000 });
    await page.waitForFunction(
      () => document.querySelectorAll(".unified-workspace").length === 0,
      null,
      { timeout: 15000 },
    );
    assert.equal(
      await page.locator(".explorer-row").count(),
      0,
      `no tree may survive the close at ${width}px`,
    );
    if (shots) await shot(`${shots}/project-close-start-${width}.png`);
  }

  async function reopenAndAssertProject(width, expectRows) {
    await page.locator(".start-screen .recent-row").first().click();
    await page.locator(".unified-workspace").waitFor({ timeout: 30000 });
    assert.equal(
      (await page.locator(".project-switcher-path").innerText()).trim(),
      root,
      `the reopened workspace must show the same project at ${width}px`,
    );
    if (expectRows) {
      await page.waitForFunction(
        () => document.querySelectorAll(".explorer-row").length > 0,
        null,
        { timeout: 30000 },
      );
      assert.ok(
        (await page.locator(".explorer-row").count()) > 0,
        `the reopened workspace must render its tree at ${width}px`,
      );
    }
  }

  await closeAndAssertGating(1440);
  await reopenAndAssertProject(1440, true);
  if (shots) await shot(`${shots}/project-reopen-1440.png`);

  // Both the busy gating and the end state must hold at the narrow width. The
  // reading-budget rule auto-hides the navigation column below 1200 px, so
  // after reopening, open it through the AppBar toggle and confirm the tree
  // inside belongs to the reopened project.
  await setViewport(960, 640);
  await page.locator(".unified-workspace").waitFor({ timeout: 15000 });
  assert.equal(
    (await page.locator(".project-switcher-path").innerText()).trim(),
    root,
    "the narrow workspace must still show the reopened project",
  );
  await closeAndAssertGating(960);
  await reopenAndAssertProject(960, false);
  if ((await page.locator(".explorer-row").count()) === 0) {
    await page.getByRole("button", { name: "显示或隐藏项目导航" }).click();
  }
  await page.waitForFunction(
    () => document.querySelectorAll(".explorer-row").length > 0,
    null,
    { timeout: 15000 },
  );
  if (shots) await shot(`${shots}/project-reopen-960.png`);
}
