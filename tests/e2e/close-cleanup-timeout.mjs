import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";

function runPowerShell(args) {
  const result = spawnSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", ...args], {
    encoding: "utf8",
    timeout: 30000,
    stdio: ["ignore", "pipe", "pipe"],
  });
  if (result.error) throw result.error;
  if (result.status !== 0) {
    throw new Error(`window-close-app.ps1 failed: ${result.stderr || result.stdout}`);
  }
  return JSON.parse(result.stdout.trim().split(/\r?\n/).filter(Boolean).pop());
}

function postClose(appPid, expectFocusName = "") {
  const args = ["tests/e2e/window-close-app.ps1", "-AppPid", String(appPid)];
  if (expectFocusName) args.push("-ExpectFocusName", expectFocusName);
  return runPowerShell(args);
}

function countNativeDialogs(appPid) {
  return runPowerShell(["tests/e2e/window-close-app.ps1", "-AppPid", String(appPid), "-CountOnly"])
    .nativeDialogs;
}

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  assert.equal(process.env.HERON_E2E_CLOSE_FAULT, "retain-unsettled");
  const appPid = Number(process.env.HERON_E2E_APP_PID ?? "");
  assert.ok(Number.isInteger(appPid) && appPid > 0, "HERON_E2E_APP_PID is required");
  const shots = process.env.HERON_E2E_SHOTS;
  const dataDir = process.env.HERON_DATA_DIR;
  const config = JSON.parse(readFileSync(path.join(dataDir, "config.json"), "utf8"));
  const root = config.recent_projects[0].root;
  const lock = path.join(root, ".heron.lock");
  const markerDir = path.join(dataDir, "run-markers");
  const commit = spawnSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).stdout.trim();
  const results = { commit, appPid, sizes: {} };
  const consoleErrors = [];
  page.on("console", (message) => {
    if (message.type() === "error") consoleErrors.push(message.text());
  });
  page.on("pageerror", (error) => consoleErrors.push(String(error)));

  const dialog = page.locator(".close-dialog");
  const danger = page.locator(".close-danger");
  const dismiss = page.locator(".close-safe");
  const errorTitle = page.locator(".close-error-title");
  const errorText = page.locator(".close-error-text");
  const activeText = () =>
    page.evaluate(() => document.activeElement?.textContent?.trim() ?? "");
  const waitDialogGone = () => dialog.waitFor({ state: "detached", timeout: 15000 });

  async function startRun() {
    await page.locator(".primary-nav-item").filter({ hasText: "实验" }).click();
    const runButton = page.getByRole("button", { name: "运行实验", exact: true });
    await runButton.waitFor({ timeout: 30000 });
    await page.waitForFunction(
      () => {
        const button = [...document.querySelectorAll(".exp-run-row button")].find(
          (element) => element.textContent.trim() === "运行实验",
        );
        return button !== undefined && !button.disabled;
      },
      undefined,
      { timeout: 30000 },
    );
    await runButton.click();
    await page.locator(".exp-section-head .exp-chip").filter({ hasText: "运行中" }).waitFor({ timeout: 30000 });
    assert.ok(existsSync(lock), "the run must hold the project lock");
    assert.ok(readdirSync(markerDir).some((name) => name.endsWith(".pending")), "pending marker missing");
  }

  async function exercise(width, height) {
    const label = `${width}x${height}`;
    await page.locator(".primary-nav-item").filter({ hasText: "实验" }).focus();
    const opened = postClose(appPid, "继续运行");
    await dialog.waitFor();
    assert.equal(await activeText(), "继续运行", `${label}: initial focus`);
    assert.equal(opened.focusSeen, true, `${label}: UIA focus ${JSON.stringify(opened)}`);
    assert.match(opened.focusedControlType ?? "", /Button/);
    assert.equal(opened.focusedName, "继续运行");
    assert.equal(opened.nativeDialogs, 0);
    await shot(path.join(shots, `timeout-modal-${label}.png`));

    await page.evaluate(() => {
      window.__closeFrames = 0;
      const tick = () => {
        window.__closeFrames += 1;
        requestAnimationFrame(tick);
      };
      requestAnimationFrame(tick);
    });
    const started = Date.now();
    await danger.click();
    await page.locator(".close-progress").waitFor({ timeout: 10000 });
    await page.waitForTimeout(1000);
    const midFrames = await page.evaluate(() => window.__closeFrames ?? 0);
    assert.ok(midFrames > 0, `${label}: progress did not repaint during cleanup`);
    await shot(path.join(shots, `timeout-progress-${label}.png`));
    await errorTitle.waitFor({ timeout: 35000 });
    const elapsed = Date.now() - started;
    const frames = await page.evaluate(() => window.__closeFrames ?? 0);
    assert.ok(elapsed >= 14000, `${label}: timeout finished too early: ${elapsed}ms`);
    // Measured headless WebView2 paints ~₃₀ fps; require a conservative 20 fps
    // over the actual elapsed window instead of a fixed count.
    assert.ok(
      frames >= Math.floor((elapsed / 1000) * 20),
      `${label}: too few animation frames: ${frames} over ${elapsed}ms`,
    );
    assert.equal(await page.locator("#close-dialog-title").innerText(), "无法退出 Heron");
    assert.equal(await errorTitle.innerText(), "清理未完成，项目仍被锁定");
    assert.equal(await page.getByRole("button", { name: "重试清理" }).count(), 1);
    assert.equal(await page.getByRole("button", { name: "返回应用" }).count(), 1);
    assert.equal(await page.locator(".close-body").getAttribute("role"), "alert");
    const text = await errorText.innerText();
    assert.match(text, /清理尚未确认/);
    assert.match(text, /保留项目锁/);
    assert.equal(await page.locator(".close-progress").count(), 0);
    assert.equal(await dialog.getAttribute("aria-busy"), null);
    assert.equal(countNativeDialogs(appPid), 0, `${label}: native dialog appeared`);
    assert.equal(await page.evaluate(() => 1), 1, `${label}: CDP still responds`);
    assert.ok(existsSync(lock), `${label}: lock must remain after timeout`);
    assert.ok(readdirSync(markerDir).some((name) => name.endsWith(".pending")), `${label}: pending marker must remain`);
    const db = new DatabaseSync(path.join(dataDir, "heron.db"), { readOnly: true });
    let statuses;
    try {
      statuses = db
        .prepare("SELECT status FROM runs WHERE experiment_id = ?")
        .all("close-active-run")
        .map(({ status }) => status);
      assert.equal(db.prepare("PRAGMA integrity_check").get().integrity_check, "ok");
    } finally {
      db.close();
    }
    assert.deepEqual(statuses, ["canceled"]);
    await shot(path.join(shots, `timeout-error-${label}.png`));

    await dismiss.click();
    await waitDialogGone();
    assert.equal(await page.evaluate(() => document.querySelector(".app")?.hasAttribute("inert")), false);
    assert.equal(await activeText(), "实验", `${label}: focus restored`);
    const runButton = page.getByRole("button", { name: "运行实验", exact: true });
    assert.equal(await runButton.isVisible(), true);
    assert.equal(await runButton.isEnabled(), true);

    const reopened = postClose(appPid, "继续运行");
    await dialog.waitFor();
    assert.equal(reopened.focusSeen, true);
    assert.equal(reopened.nativeDialogs, 0);
    await shot(path.join(shots, `timeout-reopened-${label}.png`));
    results.sizes[label] = {
      uia: opened,
      reopened,
      error: text,
      runStatus: statuses,
      lockHeld: true,
      pendingMarkerHeld: true,
      nativeDialogs: 0,
      timeoutMs: elapsed,
      animationFrames: frames,
      midFrames,
    };
  }

  const size = process.env.HERON_E2E_CLOSE_SIZE;
  assert.match(size ?? "", /^\d+x\d+$/, "HERON_E2E_CLOSE_SIZE must be WIDTHxHEIGHT");
  const [width, height] = size.split("x").map(Number);
  await setViewport(width, height);
  const recent = page.locator(".start-screen .recent-row").filter({ hasText: root });
  await recent.waitFor({ timeout: 30000 });
  await recent.click();
  await page.locator(".unified-workspace").waitFor({ timeout: 30000 });
  await startRun();
  await exercise(width, height);
  const allowed = (process.env.HERON_E2E_ALLOW_CONSOLE_ERRORS ?? "").split("|").filter(Boolean);
  results.consoleErrors = {
    allowed: consoleErrors.filter((text) => allowed.some((pattern) => text.includes(pattern))),
    unexpected: consoleErrors.filter((text) => !allowed.some((pattern) => text.includes(pattern))),
  };
  assert.deepEqual(results.consoleErrors.unexpected, [], "unexpected console errors");
  writeFileSync(path.join(shots, `close-cleanup-timeout-${size}.json`), JSON.stringify(results, null, 2));
  console.log(`close-cleanup-timeout: ${size} real 15s timeout, lock/marker retention, error focus and reopen passed`);
}
