import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

function postClose(appPid, expectFocusName = "") {
  const args = ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "tests/e2e/window-close-app.ps1", "-AppPid", String(appPid)];
  if (expectFocusName) args.push("-ExpectFocusName", expectFocusName);
  const result = spawnSync("powershell", args, { encoding: "utf8", timeout: 30000, stdio: ["ignore", "pipe", "pipe"] });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`window-close-app.ps1 failed: ${result.stderr || result.stdout}`);
  return JSON.parse(result.stdout.trim().split(/\r?\n/).filter(Boolean).pop());
}

// Every process the agent turn starts: the ACP adapters and the tool
// descendant they spawn. Matching by command line keeps the check independent
// of which short-lived session wrote a pid file.
function trackedPids() {
  const script = [
    "Get-CimInstance Win32_Process",
    "| Where-Object { $_.Name -match 'python' -and ($_.CommandLine -match 'fake_acp_agent\\.py' -or $_.CommandLine -match 'heartbeat = os.environ') }",
    "| ForEach-Object { $_.ProcessId }",
  ].join(" ");
  const output = execFileSync("powershell.exe", ["-NoProfile", "-Command", script], { encoding: "utf8" });
  return output.split(/\s+/).filter(Boolean).map(Number);
}

function processAlive(pid) {
  const result = spawnSync("tasklist", ["/FI", `PID eq ${pid}`, "/FO", "CSV", "/NH"], { encoding: "utf8" });
  return result.stdout
    .split(/\r?\n/)
    .filter(Boolean)
    .map((line) => line.split(",")[1]?.replace(/^"|"$/g, "") ?? "")
    .includes(String(pid));
}

export default async function run({ page, setViewport, shot, getEvents }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  const dataDir = process.env.HERON_DATA_DIR;
  const appPid = Number(process.env.HERON_E2E_APP_PID ?? "");
  assert.ok(shots && dataDir && appPid > 0);
  mkdirSync(shots, { recursive: true });
  const config = JSON.parse(readFileSync(path.join(dataDir, "config.json"), "utf8"));
  const root = config.recent_projects[0].root;
  const evidence = { closePrompt: false, appExited: false, descendantsGone: false };

  await setViewport(1440, 900);
  await page.waitForFunction(
    () => document.querySelector(".start-screen .recent-row") || document.querySelector(".workspace-dock"),
    null, { timeout: 30000 },
  );
  if (await page.locator(".start-screen").isVisible()) {
    await page.locator(".start-screen .recent-row").filter({ hasText: root }).click();
  }
  await page.locator(".workspace-dock").waitFor({ timeout: 30000 });
  const panel = page.locator(".agent-panel");
  const toggle = page.getByRole("button", { name: "显示或隐藏 Coding Agent" });
  if (!(await panel.isVisible())) await toggle.click();
  await panel.waitFor({ timeout: 30000 });

  // A permission request keeps the turn pending while its tool descendant runs.
  await panel.locator(".agent-prompt-textarea").fill("ask permission");
  await panel.getByRole("button", { name: "发送消息" }).click();
  await panel.getByRole("button", { name: "停止" }).waitFor({ timeout: 30000 });

  let tracked = [];
  const startDeadline = Date.now() + 30000;
  while (Date.now() < startDeadline) {
    tracked = trackedPids().filter(processAlive);
    if (tracked.length > 0) break;
    await page.waitForTimeout(100);
  }
  assert.ok(tracked.length > 0, "the agent process tree never started");
  await shot(`${shots}/agent-exit-before-1440.png`);

  const closeResult = postClose(appPid, "继续运行");
  const dialog = page.locator(".close-dialog");
  await dialog.waitFor({ timeout: 15000 });
  const dialogText = await dialog.innerText();
  evidence.closePrompt = /Agent|仍在运行/.test(dialogText);
  assert.equal(evidence.closePrompt, true, `close prompt did not name running agent work: ${dialogText}`);
  await shot(`${shots}/agent-exit-dialog-1440.png`);

  const closed = page.waitForEvent("close", { timeout: 90000 }).catch(() => null);
  await page.getByRole("button", { name: "取消并退出" }).click();
  await closed;
  const exitDeadline = Date.now() + 20000;
  while (processAlive(appPid) && Date.now() < exitDeadline) {
    await page.waitForTimeout(200);
  }
  evidence.appExited = !processAlive(appPid);
  assert.equal(evidence.appExited, true, "app did not exit after confirmation");

  const goneDeadline = Date.now() + 10000;
  let remaining = tracked;
  while (Date.now() < goneDeadline) {
    remaining = tracked.filter(processAlive);
    if (remaining.length === 0) break;
    await page.waitForTimeout(200);
  }
  evidence.descendantsGone = remaining.length === 0;
  assert.deepEqual(remaining, [], "agent process tree survived app exit (a writer could still touch the project)");

  const consoleErrors = (await getEvents()).map((event) => event.params?.text ?? event);
  writeFileSync(path.join(shots, "agent-exit.json"), JSON.stringify({
    run_sha: process.env.HERON_E2E_COMMIT ?? null,
    ...evidence,
    closeFocus: closeResult.focusedName ?? null,
    tracked,
    console_errors: consoleErrors,
  }, null, 2));
  console.log("agent-exit: close confirmed, app exited, no descendant survived");
}
