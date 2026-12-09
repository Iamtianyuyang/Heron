import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const appPid = Number(process.env.HERON_E2E_APP_PID ?? "");
  assert.ok(Number.isInteger(appPid) && appPid > 0, "HERON_E2E_APP_PID is required");
  const config = JSON.parse(
    readFileSync(path.join(process.env.HERON_DATA_DIR, "config.json"), "utf8"),
  );
  const root = config.recent_projects[0].root;
  const projectLock = path.join(root, ".heron.lock");
  const markerDir = path.join(process.env.HERON_DATA_DIR, "run-markers");

  await setViewport(1440, 900);
  const recent = page.locator(".start-screen .recent-row").filter({ hasText: root });
  await recent.waitFor({ timeout: 30000 });
  await recent.click();
  await page.locator(".unified-workspace").waitFor({ timeout: 30000 });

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

  const running = page.locator(".exp-section-head .exp-chip").filter({ hasText: "运行中" });
  await running.waitFor({ timeout: 30000 });
  assert.ok(existsSync(projectLock), "the active project must hold its lock");
  assert.ok(readdirSync(markerDir).some((name) => name.endsWith(".pending")), "the active run must have a pending marker");
  await shot(path.join(process.env.HERON_E2E_SHOTS, "close-before.png"));

  // The confirmation dialog is a native Tauri dialog, so drive it through
  // Win32/UIAutomation rather than the CDP page.
  const dialogShot = path.join(process.env.HERON_E2E_SHOTS, "close-dialog.png");
  const recordPath = path.join(process.env.HERON_E2E_SHOTS, "close-dialog.json");
  const { stdout, status, error } = spawnSync(
    "powershell",
    [
      "-NoProfile",
      "-ExecutionPolicy",
      "Bypass",
      "-File",
      "tests/e2e/window-close.ps1",
      "-AppPid",
      String(appPid),
      "-ProjectRoot",
      root,
      "-Shot",
      dialogShot,
    ],
    { encoding: "utf8", timeout: 180000, stdio: ["ignore", "pipe", "inherit"] },
  );
  if (error) throw error;
  if (status !== 0) {
    process.stderr.write(stdout);
    throw new Error(`window-close.ps1 failed (exit ${status})`);
  }
  const result = JSON.parse(stdout.trim().split(/\r?\n/).filter(Boolean).pop());
  assert.equal(result.dialogSeen, true);
  assert.equal(result.messageSeen, true);
  assert.ok(
    result.clickedBy === "uia" || result.clickedBy === "task-dialog-custom-ok",
    `clickedBy: ${result.clickedBy}`,
  );
  assert.equal(result.exited, true);
  assert.equal(result.runnerBefore, 1);
  assert.equal(result.runnerAfter, 0);
  // A confirmed exit must also release the project-run marker; a leftover
  // pending marker would keep the project locked on the next start.
  assert.ok(!existsSync(projectLock), "the project lock remained after confirmed exit");
  const markers = existsSync(markerDir) ? readdirSync(markerDir) : [];
  assert.ok(
    !markers.some((name) => name.endsWith(".pending")),
    `project-run cleanup marker still pending after exit: ${markers.join(", ")}`,
  );
  const db = new DatabaseSync(path.join(process.env.HERON_DATA_DIR, "heron.db"), { readOnly: true });
  try {
    const rows = db.prepare("SELECT status FROM runs WHERE experiment_id = ?").all("close-active-run");
    assert.deepEqual(rows.map(({ status }) => status), ["canceled"]);
  } finally {
    db.close();
  }
  console.log("close-active-run: native confirmation shown while the run was active");
  console.log(`close-active-run: confirmed via ${result.clickedBy} (UIA buttons: ${result.buttons.join(", ")})`);
  console.log("close-active-run: confirming canceled the runner, persisted canceled status, released the run marker and project lock, and exited");
  assert.equal(result.buttonsIncludeRunLabel, false, "the dialog's UIA tree must not include the workspace run label");
  assert.ok(!result.buttons.includes("运行实验"), "the native dialog must not include the workspace's run button");
  // The durable record is written by the helper for both capture outcomes.
  assert.ok(existsSync(recordPath), "the scenario must record its result next to the shots");
  const record = JSON.parse(readFileSync(recordPath, "utf8"));
  for (const key of [
    "commit",
    "dialogSeen",
    "messageSeen",
    "buttons",
    "buttonsIncludeRunLabel",
    "clickedBy",
    "shot",
    "captureFailed",
    "captureFailureReason",
    "exited",
    "runnerBefore",
    "runnerAfter",
  ]) {
    // Also catches a console encoding that garbles the piped strings.
    assert.deepEqual(record[key], result[key], `close-dialog.json ${key} must match the reported result`);
  }
  if (result.captureFailed === true) {
    assert.equal(result.shot, null);
    assert.ok(result.captureFailureReason, "capture failures must explain why no screenshot was written");
    assert.ok(!existsSync(dialogShot), "a failed capture must leave no screenshot");
    console.warn(JSON.stringify({ captureFailed: true, captureFailureReason: result.captureFailureReason, record: recordPath }));
  } else {
    assert.equal(result.captureFailed, false);
    assert.equal(result.shot, dialogShot);
    assert.ok(existsSync(dialogShot), "a successful capture must write the dialog screenshot");
    console.log(`close-active-run: dialog screenshot ${result.shot} (record ${recordPath})`);
  }
}
