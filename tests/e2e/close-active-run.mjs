import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const appPid = Number(process.env.HERON_E2E_APP_PID ?? "");
  assert.ok(Number.isInteger(appPid) && appPid > 0, "HERON_E2E_APP_PID is required");
  const config = JSON.parse(
    readFileSync(path.join(process.env.HERON_DATA_DIR, "config.json"), "utf8"),
  );
  const root = config.recent_projects[0].root;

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
  await shot(path.join(process.env.HERON_E2E_SHOTS, "close-before.png"));

  // The confirmation dialog is a native Tauri dialog, so drive it through
  // Win32/UIAutomation rather than the CDP page.
  const output = execFileSync(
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
      path.join(process.env.HERON_E2E_SHOTS, "close-dialog.png"),
    ],
    { encoding: "utf8", timeout: 180000 },
  );
  const result = JSON.parse(output.trim().split(/\r?\n/).filter(Boolean).pop());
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
  const markerDir = path.join(process.env.HERON_DATA_DIR, "run-markers");
  const markers = existsSync(markerDir) ? readdirSync(markerDir) : [];
  assert.ok(
    !markers.some((name) => name.endsWith(".pending")),
    `project-run cleanup marker still pending after exit: ${markers.join(", ")}`,
  );
  console.log("close-active-run: native confirmation shown while the run was active");
  console.log(`close-active-run: confirmed via ${result.clickedBy} (UIA buttons: ${result.buttons.join(", ")})`);
  console.log("close-active-run: confirming canceled the runner, released the run marker, and the app exited");
  console.log(`close-active-run: dialog screenshot ${result.shot}`);
}
