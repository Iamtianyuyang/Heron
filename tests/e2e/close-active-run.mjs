import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";

function postClose(appPid, expectFocusName = "") {
  const args = [
    "-NoProfile",
    "-ExecutionPolicy",
    "Bypass",
    "-File",
    "tests/e2e/window-close-app.ps1",
    "-AppPid",
    String(appPid),
  ];
  if (expectFocusName) args.push("-ExpectFocusName", expectFocusName);
  const result = spawnSync("powershell", args, {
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

function processAlive(pid) {
  const result = spawnSync("tasklist", ["/FI", `PID eq ${pid}`, "/FO", "CSV", "/NH"], {
    encoding: "utf8",
  });
  return result.stdout
    .split(/\r?\n/)
    .filter(Boolean)
    .map((line) => line.split(",")[1]?.replace(/^"|"$/g, "") ?? "")
    .includes(String(pid));
}

// A single tasklist snapshot is racy under load: poll until the expected
// liveness is observed or the deadline passes.
async function waitForProcess(pid, expected, timeoutMs = 10000) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    if (processAlive(pid) === expected) return;
    assert.ok(Date.now() < deadline, `process ${pid} did not become ${expected ? "alive" : "gone"} within ${timeoutMs}ms`);
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
}

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  assert.equal(process.env.HERON_E2E_CLOSE_FAULT, "delay-settle-2000");
  const size = process.env.HERON_E2E_CLOSE_SIZE;
  assert.match(size ?? "", /^\d+x\d+$/, "HERON_E2E_CLOSE_SIZE must be WIDTHxHEIGHT");
  const [width, height] = size.split("x").map(Number);
  const appPid = Number(process.env.HERON_E2E_APP_PID ?? "");
  assert.ok(Number.isInteger(appPid) && appPid > 0, "HERON_E2E_APP_PID is required");
  const shots = process.env.HERON_E2E_SHOTS;
  const dataDir = process.env.HERON_DATA_DIR;
  const config = JSON.parse(readFileSync(path.join(dataDir, "config.json"), "utf8"));
  const root = config.recent_projects[0].root;
  const lock = path.join(root, ".heron.lock");
  const markerDir = path.join(dataDir, "run-markers");
  const commit = spawnSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).stdout.trim();
  const results = { commit, size, appPid, consoleErrors: { allowed: [], unexpected: [] } };
  const consoleErrors = [];
  page.on("console", (message) => {
    if (message.type() === "error") consoleErrors.push(message.text());
  });
  page.on("pageerror", (error) => consoleErrors.push(String(error)));
  const ax = await page.context().newCDPSession(page);
  await ax.send("Accessibility.enable");

  const dialog = page.locator(".close-dialog");
  const progress = page.locator(".close-progress");
  const safe = page.locator(".close-safe");
  const danger = page.locator(".close-danger");
  const activeText = () =>
    page.evaluate(() => document.activeElement?.textContent?.trim() ?? "");
  const waitDialogGone = () => dialog.waitFor({ state: "detached", timeout: 15000 });

  const accessibility = async () => {
    const tree = await ax.send("Accessibility.getFullAXTree");
    const nodes = tree.nodes
      .map((node) => ({
        role: node.role?.value ?? null,
        name: node.name?.value ?? null,
      }))
      .filter((node) => node.name);
    const names = nodes.map((node) => node.name);
    assert.ok(
      nodes.some((node) => node.role === "button" && node.name === "继续运行"),
      `AX tree missing safe button: ${JSON.stringify(names)}`,
    );
    assert.ok(
      nodes.some((node) => node.role === "button" && node.name === "取消并退出"),
      `AX tree missing danger button: ${JSON.stringify(names)}`,
    );
    assert.equal(names.includes("运行实验"), false, "background run action leaked into AX tree");
    return { buttons: ["继续运行", "取消并退出"], runActionPresent: false };
  };

  const openProject = async () => {
    const recent = page.locator(".start-screen .recent-row").filter({ hasText: root });
    await recent.waitFor({ timeout: 30000 });
    await recent.click();
    await page.locator(".unified-workspace").waitFor({ timeout: 30000 });
  };

  const startRun = async () => {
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
    await page.getByRole("button", { name: "取消运行", exact: true }).focus();
    assert.equal(await activeText(), "取消运行", "focus starts on the run cancel action");
    assert.ok(existsSync(lock), "the active project must hold its lock");
    assert.ok(readdirSync(markerDir).some((name) => name.endsWith(".pending")), "pending marker missing");
  };

  const assertRunning = async () => {
    await page.locator(".exp-section-head .exp-chip").filter({ hasText: "运行中" }).waitFor({ timeout: 15000 });
    assert.ok(existsSync(lock), "project lock must remain");
  };

  await setViewport(width, height);
  await openProject();
  await startRun();
  await shot(path.join(shots, `close-active-before-${size}.png`));

  const first = postClose(appPid, "继续运行");
  await dialog.waitFor();
  assert.equal(await activeText(), "继续运行", "initial focus");
  assert.equal(first.focusSeen, true, `UIA focus ${JSON.stringify(first)}`);
  assert.match(first.focusedControlType ?? "", /Button/);
  assert.equal(first.focusedName, "继续运行");
  assert.equal(first.nativeDialogs, 0);
  assert.equal(
    await page.evaluate(() => document.querySelector(".app")?.hasAttribute("inert") ?? false),
    true,
  );
  assert.equal(await page.locator(".close-dialog").getByText("运行实验", { exact: true }).count(), 0);
  const axTree = await accessibility();
  await page.keyboard.press("Tab");
  assert.equal(await activeText(), "取消并退出", "Tab wraps to danger");
  await page.keyboard.press("Shift+Tab");
  assert.equal(await activeText(), "继续运行", "Shift+Tab wraps to safe");
  await shot(path.join(shots, `close-modal-${size}.png`));

  await page.keyboard.press("Escape");
  await waitDialogGone();
  await assertRunning();
  assert.equal(await activeText(), "取消运行", "Esc restores focus");
  await shot(path.join(shots, `close-after-escape-${size}.png`));

  const secondOpen = postClose(appPid, "继续运行");
  await dialog.waitFor();
  const secondClose = postClose(appPid);
  await waitDialogGone();
  assert.equal(secondOpen.nativeDialogs, 0);
  assert.equal(secondClose.nativeDialogs, 0);
  await waitForProcess(appPid, true);
  await assertRunning();
  assert.equal(await activeText(), "取消运行", "second X restores focus");
  await shot(path.join(shots, `close-after-second-x-${size}.png`));

  postClose(appPid);
  await dialog.waitFor();
  await page.evaluate(() => {
    window.__closeFrames = 0;
    const tick = () => {
      window.__closeFrames += 1;
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
  const closed = page.waitForEvent("close", { timeout: 60000 }).catch(() => null);
  const frameMeasureStart = Date.now();
  await danger.click();
  await progress.waitFor({ timeout: 10000 });
  assert.equal(await page.locator(".close-dialog").getAttribute("aria-busy"), "true");
  assert.equal(await progress.getAttribute("aria-live"), "polite");
  assert.equal(await safe.isDisabled(), true);
  assert.equal(await danger.isDisabled(), true);
  await page.keyboard.press("Tab");
  assert.equal(
    await page.evaluate(() => document.querySelector(".close-dialog")?.contains(document.activeElement) ?? false),
    true,
    "Tab escaped the dialog while canceling",
  );
  await page.keyboard.press("Shift+Tab");
  assert.equal(
    await page.evaluate(() => document.querySelector(".close-dialog")?.contains(document.activeElement) ?? false),
    true,
    "Shift+Tab escaped the dialog while canceling",
  );
  await page.waitForTimeout(150);
  await shot(path.join(shots, `close-progress-${size}-a.png`));
  await page.waitForTimeout(1000);
  const frames = await page.evaluate(() => window.__closeFrames ?? 0);
  const frameElapsedMs = Date.now() - frameMeasureStart;
  await shot(path.join(shots, `close-progress-${size}-b.png`));
  // The window painted continuously while cleanup ran. Measured rate is about
  // 30 fps in the headless WebView2, so require a conservative 20 fps floor
  // over the actual elapsed window rather than a fixed count.
  assert.ok(
    frames >= Math.floor((frameElapsedMs / 1000) * 20),
    `requestAnimationFrame ticks (${frames}) did not advance at 20 fps across ${frameElapsedMs}ms`,
  );
  const closeEvent = await closed;
  assert.ok(closeEvent, "the page close event never fired");
  await waitForProcess(appPid, false);
  assert.equal(existsSync(lock), false, "project lock remained after exit");
  const markers = existsSync(markerDir) ? readdirSync(markerDir) : [];
  assert.ok(!markers.some((name) => name.endsWith(".pending")), "pending marker remained");
  const db = new DatabaseSync(path.join(dataDir, "heron.db"), { readOnly: true });
  try {
    const rows = db.prepare("SELECT status FROM runs WHERE experiment_id = ?").all("close-active-run");
    assert.deepEqual(rows.map(({ status }) => status), ["canceled"]);
    assert.equal(db.prepare("PRAGMA integrity_check").get().integrity_check, "ok");
  } finally {
    db.close();
  }
  results.uia = first;
  results.uiaMeaning = {
    focusSeen: "AutomationElement.FocusedElement reported the safe button",
    buttonHadFocus: "true only if the close-safe UIA element itself reported HasKeyboardFocus",
    nativeDialogs: "native #32770 dialog count; expected 0",
  };
  results.ax = axTree;
  results.secondX = { open: secondOpen, close: secondClose, appAlive: true };
  results.confirmed = {
    exited: true,
    lockReleased: true,
    markerReleased: true,
    runStatus: "canceled",
    animationFrames: frames,
    animationElapsedMs: frameElapsedMs,
    ariaBusy: true,
    ariaLive: "polite",
  };
  const allowed = (process.env.HERON_E2E_ALLOW_CONSOLE_ERRORS ?? "").split("|").filter(Boolean);
  results.consoleErrors = {
    allowed: consoleErrors.filter((text) => allowed.some((pattern) => text.includes(pattern))),
    unexpected: consoleErrors.filter((text) => !allowed.some((pattern) => text.includes(pattern))),
  };
  assert.deepEqual(results.consoleErrors.unexpected, [], "unexpected console errors");
  results.screenshots = [
    `close-modal-${size}.png`,
    `close-after-escape-${size}.png`,
    `close-after-second-x-${size}.png`,
    `close-progress-${size}-a.png`,
    `close-progress-${size}-b.png`,
  ];
  writeFileSync(path.join(shots, `close-active-run-${size}.json`), JSON.stringify(results, null, 2));
  console.log(`close-active-run: ${size} in-app modal focus, trap, AX tree, second-X, progress and exit passed`);
}
