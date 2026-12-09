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
  const line = result.stdout.trim().split(/\r?\n/).filter(Boolean).pop();
  return JSON.parse(line);
}

function processAlive(pid) {
  const result = spawnSync("tasklist", ["/FI", `PID eq ${pid}`, "/NH"], {
    encoding: "utf8",
  });
  return result.stdout.includes(String(pid));
}

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  assert.equal(process.env.HERON_E2E_CLOSE_FAULT, "delay-settle-2000");
  const appPid = Number(process.env.HERON_E2E_APP_PID ?? "");
  assert.ok(Number.isInteger(appPid) && appPid > 0, "HERON_E2E_APP_PID is required");
  const shots = process.env.HERON_E2E_SHOTS;
  const dataDir = process.env.HERON_DATA_DIR;
  const config = JSON.parse(readFileSync(path.join(dataDir, "config.json"), "utf8"));
  const root = config.recent_projects[0].root;
  const lock = path.join(root, ".heron.lock");
  const markerDir = path.join(dataDir, "run-markers");
  const commit = spawnSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).stdout.trim();
  const results = { commit, appPid, sizes: {}, consoleErrors: [] };

  const dialog = page.locator(".close-dialog");
  const progress = page.locator(".close-progress");
  const safe = page.locator(".close-safe");
  const danger = page.locator(".close-danger");
  const activeText = () =>
    page.evaluate(() => document.activeElement?.textContent?.trim() ?? "");
  const waitDialogGone = () => dialog.waitFor({ state: "detached", timeout: 15000 });
  const assertRunning = async (label) => {
    const chip = page.locator(".exp-section-head .exp-chip").filter({ hasText: "运行中" });
    await chip.waitFor({ timeout: 15000 });
    assert.ok(existsSync(lock), `${label}: project lock must remain`);
  };
  const openRun = async () => {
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
  };
  const assertFocus = async (label, uia) => {
    assert.equal(await activeText(), "继续运行", `${label}: initial safe focus`);
    assert.equal(uia.focusSeen, true, `${label}: UIA focus ${JSON.stringify(uia)}`);
    assert.match(uia.focusedControlType ?? "", /Button/, `${label}: UIA control type`);
    assert.equal(uia.focusedName, "继续运行");
    assert.equal(uia.nativeDialogs, 0, `${label}: no native dialog`);
    assert.equal(await page.locator(".close-dialog").getByText("运行实验", { exact: true }).count(), 0);
    assert.equal(
      await page.evaluate(() => document.querySelector(".app")?.hasAttribute("inert") ?? false),
      true,
      `${label}: app root must be inert`,
    );
  };
  const assertTrap = async (label) => {
    await page.keyboard.press("Tab");
    assert.equal(await activeText(), "取消并退出", `${label}: Tab wraps to danger`);
    await page.keyboard.press("Shift+Tab");
    assert.equal(await activeText(), "继续运行", `${label}: Shift+Tab wraps to safe`);
  };

  await setViewport(1440, 900);
  const recent = page.locator(".start-screen .recent-row").filter({ hasText: root });
  await recent.waitFor({ timeout: 30000 });
  await recent.click();
  await page.locator(".unified-workspace").waitFor({ timeout: 30000 });
  await openRun();
  await page.getByRole("button", { name: "取消运行", exact: true }).focus();
  assert.equal(await activeText(), "取消运行", "focus starts on the run cancel action");
  assert.ok(readdirSync(markerDir).some((name) => name.endsWith(".pending")), "pending marker missing");
  await shot(path.join(shots, "close-active-before.png"));

  const first = postClose(appPid, "继续运行");
  await dialog.waitFor();
  await assertFocus("1440", first);
  await assertTrap("1440");
  await shot(path.join(shots, "close-modal-1440.png"));
  await page.keyboard.press("Escape");
  await waitDialogGone();
  await assertRunning("after Esc 1440");
  assert.equal(await activeText(), "取消运行", "1440: focus restored to run action");
  results.sizes["1440x900"] = { uia: first, firstEscape: "dismissed", runStillActive: true };

  const secondOpen = postClose(appPid, "继续运行");
  await dialog.waitFor();
  const second = postClose(appPid);
  await waitDialogGone();
  assert.equal(second.nativeDialogs, 0);
  assert.equal(processAlive(appPid), true, "second X must leave the app running");
  await assertRunning("after second X");
  assert.equal(await activeText(), "取消运行", "second X: focus restored to run action");
  results.secondX = { open: secondOpen, close: second, appAlive: true };

  await setViewport(960, 640);
  await page.getByRole("button", { name: "取消运行", exact: true }).focus();
  const small = postClose(appPid, "继续运行");
  await dialog.waitFor();
  await assertFocus("960", small);
  await assertTrap("960");
  await shot(path.join(shots, "close-modal-960.png"));
  await page.keyboard.press("Escape");
  await waitDialogGone();
  await assertRunning("after Esc 960");
  results.sizes["960x640"] = { uia: small, firstEscape: "dismissed", runStillActive: true };

  postClose(appPid, "继续运行");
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
  await danger.click();
  await progress.waitFor({ timeout: 10000 });
  assert.equal(await page.locator(".close-dialog").getAttribute("aria-busy"), "true");
  assert.equal(await safe.isDisabled(), true);
  assert.equal(await danger.isDisabled(), true);
  await page.waitForTimeout(150);
  await shot(path.join(shots, "close-progress-960-a.png"));
  await page.waitForTimeout(1000);
  const frames = await page.evaluate(() => window.__closeFrames ?? 0);
  await shot(path.join(shots, "close-progress-960-b.png"));
  assert.ok(frames >= 10, `requestAnimationFrame ticks did not advance: ${frames}`);
  await closed;
  assert.equal(processAlive(appPid), false, "app did not exit after confirmation");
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
  results.confirmed = {
    exited: true,
    lockReleased: true,
    markerReleased: true,
    runStatus: "canceled",
    animationFrames: frames,
  };
  results.screenshots = [
    "close-modal-1440.png",
    "close-modal-960.png",
    "close-progress-960-a.png",
    "close-progress-960-b.png",
  ];
  writeFileSync(path.join(shots, "close-active-run.json"), JSON.stringify(results, null, 2));
  console.log("close-active-run: in-app modal focus, trap, second-X, cancellation and exit passed");
}
