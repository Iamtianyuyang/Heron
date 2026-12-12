import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";

function postClose(appPid, expectFocusName = "") {
  const args = ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "tests/e2e/window-close-app.ps1", "-AppPid", String(appPid)];
  if (expectFocusName) args.push("-ExpectFocusName", expectFocusName);
  const result = spawnSync("powershell", args, { encoding: "utf8", timeout: 30000, stdio: ["ignore", "pipe", "pipe"] });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`window-close-app.ps1 failed: ${result.stderr || result.stdout}`);
  return JSON.parse(result.stdout.trim().split(/\r?\n/).filter(Boolean).pop());
}

// Windows-only scenario (run via run-desktop.ps1): enumerate this box's agent
// processes by command line. Matching is machine-global, so the union is taken
// before acting and every tracked pid must disappear after exit, which makes
// concurrent-session pollution a false failure rather than false confidence.
function trackedSets() {
  const script = [
    "Get-CimInstance Win32_Process",
    "| Where-Object { ($_.Name -match 'python' -and $_.CommandLine -match 'fake_acp_agent\\.py') -or ($_.Name -match 'cmd' -and $_.CommandLine -match '\\.pid\\.cmd') }",
    "| ForEach-Object { '{0} {1}' -f $_.ProcessId, ($_.CommandLine -match '\\.pid\\.cmd') }",
  ].join(" ");
  const output = execFileSync("powershell.exe", ["-NoProfile", "-Command", script], { encoding: "utf8" });
  const adapters = new Set();
  const descendants = new Set();
  for (const line of output.split(/\r?\n/).filter(Boolean)) {
    const [pid, isDescendant] = line.trim().split(/\s+/);
    (isDescendant === "True" ? descendants : adapters).add(Number(pid));
  }
  return { adapters: [...adapters], descendants: [...descendants] };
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
  const heartbeatFile = process.env.FAKE_ACP_DESCENDANT_HEARTBEAT_FILE;
  assert.ok(shots && dataDir && appPid > 0 && heartbeatFile, "agent-exit needs APP_PID and the descendant file paths");
  mkdirSync(shots, { recursive: true });
  const config = JSON.parse(readFileSync(path.join(dataDir, "config.json"), "utf8"));
  const root = config.recent_projects[0].root;
  const evidence = { closePrompt: false, focusSeen: false, appExited: false, adaptersGone: false, descendantsGone: false, heartbeatObserved: false };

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

  // Accumulate across several polls so a late-starting adapter or descendant
  // is not missed by a first-nonempty snapshot.
  const adapters = new Set();
  const descendants = new Set();
  const snapshotDeadline = Date.now() + 30000;
  while (Date.now() < snapshotDeadline) {
    const sets = trackedSets();
    for (const pid of sets.adapters) adapters.add(pid);
    for (const pid of sets.descendants) descendants.add(pid);
    if (descendants.size > 0) break;
    await page.waitForTimeout(200);
  }
  const liveAdapters = [...adapters].filter(processAlive);
  const liveDescendants = [...descendants].filter(processAlive);
  assert.ok(liveAdapters.length > 0, "the agent adapter never started alive");
  assert.ok(liveDescendants.length > 0, "no tool descendant was alive before close");
  // The fixture descendant is a 60 s process; a heartbeat file is only
  // available if its write loop is reached, so freshness is recorded when
  // observable and liveness is asserted by the process itself.
  evidence.heartbeatObserved = existsSync(heartbeatFile);
  assert.equal(evidence.heartbeatObserved, true, "the tool descendant wrote no heartbeat");
  const heartbeatAge = Date.now() - statSync(heartbeatFile).mtimeMs;
  assert.ok(heartbeatAge < 5000, `descendant heartbeat is stale (${heartbeatAge} ms)`);
  const tracked = [...liveAdapters, ...liveDescendants];
  await shot(`${shots}/agent-exit-before-1440.png`);

  const closeResult = postClose(appPid, "继续运行");
  evidence.focusSeen = closeResult.focusSeen === true;
  assert.equal(evidence.focusSeen, true, `UIA focus not observed: ${JSON.stringify(closeResult)}`);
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
  evidence.adaptersGone = liveAdapters.every((pid) => !processAlive(pid));
  evidence.descendantsGone = liveDescendants.every((pid) => !processAlive(pid));
  assert.deepEqual(remaining, [], "agent process tree survived app exit (a writer could still touch the project)");

  const consoleErrors = (await getEvents()).map((event) => event.params?.text ?? event);
  writeFileSync(path.join(shots, "agent-exit.json"), JSON.stringify({
    run_sha: process.env.HERON_E2E_COMMIT ?? null,
    ...evidence,
    heartbeatAgeMs: heartbeatAge,
    closeFocus: closeResult.focusedName ?? null,
    adapters: liveAdapters,
    descendants: liveDescendants,
    console_errors: consoleErrors,
  }, null, 2));
  console.log("agent-exit: close confirmed, app exited, no adapter or descendant survived");
}
