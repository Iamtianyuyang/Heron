import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

// The fake ACP adapter runs as "<python> ... fake_acp_agent.py ...". Query by
// command line so the check does not depend on a pid file written by
// short-lived discovery sessions.
function adapterPids() {
  const script = [
    "Get-CimInstance Win32_Process",
    "| Where-Object { ($_.Name -match 'python' -and $_.CommandLine -match 'fake_acp_agent\\.py') -or ($_.Name -match 'cmd' -and $_.CommandLine -match '\\.pid\\.cmd') }",
    "| ForEach-Object { $_.ProcessId }",
  ].join(" ");
  const output = execFileSync("powershell.exe", ["-NoProfile", "-Command", script], { encoding: "utf8" });
  return output.split(/\s+/).filter(Boolean).map(Number);
}

// Windows-only scenario (run via run-desktop.ps1): the CIM query and tasklist
// are Windows tools, so there is no Unix branch to imply unsupported coverage.
function alive(pid) {
  const output = execFileSync("tasklist", ["/FI", `PID eq ${pid}`], { encoding: "utf8" });
  return output.includes(String(pid));
}

export default async function run({ page, setViewport, shot, getEvents }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  const dataDir = process.env.HERON_DATA_DIR;
  assert.ok(shots && dataDir);
  mkdirSync(shots, { recursive: true });
  const config = JSON.parse(readFileSync(path.join(dataDir, "config.json"), "utf8"));
  const root = config.recent_projects[0].root;
  const evidence = { adapterStarted: false, cancelled: false, adaptersGone: false };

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

  // A permission request keeps the turn pending until the user decides or
  // cancels, so the adapter process is live when the cancel is measured.
  await panel.locator(".agent-prompt-textarea").fill("ask permission");
  await panel.getByRole("button", { name: "发送消息" }).click();
  await panel.getByRole("button", { name: "停止" }).waitFor({ timeout: 30000 });

  let tracked = [];
  const seen = new Set();
  const startDeadline = Date.now() + 30000;
  while (Date.now() < startDeadline) {
    for (const pid of adapterPids().filter(alive)) seen.add(pid);
    tracked = [...seen];
    if (tracked.length > 0) {
      // Keep accumulating briefly so a second adapter or descendant that
      // starts a moment later is still tracked.
      await page.waitForTimeout(1000);
      for (const pid of adapterPids().filter(alive)) seen.add(pid);
      tracked = [...seen];
      break;
    }
    await page.waitForTimeout(100);
  }
  assert.ok(tracked.length > 0, "the agent adapter never started alive");
  evidence.adapterStarted = true;
  await shot(`${shots}/agent-containment-running-1440.png`);

  await panel.getByRole("button", { name: "停止" }).click();
  await page.waitForFunction(
    () => {
      const clear = document.querySelector('.agent-panel button[aria-label="清空对话"]');
      return clear && !clear.disabled;
    },
    null, { timeout: 60000 },
  );
  evidence.cancelled = true;

  const goneDeadline = Date.now() + 10000;
  let remaining = tracked;
  while (Date.now() < goneDeadline) {
    remaining = tracked.filter(alive);
    if (remaining.length === 0) break;
    await page.waitForTimeout(200);
  }
  evidence.adaptersGone = remaining.length === 0;
  assert.deepEqual(remaining, [], "agent adapter processes survived the cancel");
  await shot(`${shots}/agent-containment-cancelled-1440.png`);

  const consoleErrors = (await getEvents()).map((event) => event.params?.text ?? event);
  writeFileSync(path.join(shots, "agent-containment.json"), JSON.stringify({
    run_sha: process.env.HERON_E2E_COMMIT ?? null,
    ...evidence,
    adapters: tracked,
    console_errors: consoleErrors,
  }, null, 2));
  console.log("agent-containment: cancelled turn left no adapter process");
}
