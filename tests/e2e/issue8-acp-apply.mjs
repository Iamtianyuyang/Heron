import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(shots, "HERON_E2E_SHOTS is required");
  mkdirSync(shots, { recursive: true });
  const config = JSON.parse(readFileSync(path.join(process.env.HERON_DATA_DIR, "config.json"), "utf8"));
  const root = config.recent_projects[0].root;
  assert.equal(config.agent_runtime, "acp");
  const target = path.join(root, "src", "agent_created.py");
  const numerics = path.join(root, "src", "numerics.py");
  writeFileSync(numerics, "a = 1\n");

  await page.waitForFunction(
    () => document.querySelector(".start-screen .recent-row") || document.querySelector(".workspace-dock"),
    null,
    { timeout: 30000 },
  );
  if (await page.locator(".start-screen").isVisible()) {
    await page.locator(".start-screen .recent-row").filter({ hasText: root }).click();
  }
  await page.locator(".unified-workspace").waitFor({ timeout: 30000 });
  const panel = page.locator(".agent-panel");
  const toggle = page.getByRole("button", { name: "显示或隐藏 Coding Agent" });
  if (!(await panel.isVisible())) await toggle.click();
  await panel.waitFor({ timeout: 30000 });
  const prompt = panel.locator(".agent-prompt-textarea");
  const sizes = [[1440, 900], [960, 640]];
  const records = [];

  async function send(text, file) {
    await prompt.fill(text);
    await prompt.press("Enter");
    const card = panel.locator(".agent-tool").filter({ hasText: file }).last();
    await card.waitFor({ timeout: 60000 });
    return card;
  }

  for (const [width, height] of sizes) {
    await setViewport(width, height);
    if (!(await panel.isVisible())) await toggle.click();
    await panel.waitFor({ timeout: 30000 });

    // New-file proposal: click Apply, then inspect disk, tree and source tab.
    if (execFileSync("powershell", ["-NoProfile", "-Command", `Test-Path '${target.replaceAll("'", "''")}'`], { encoding: "utf8" }).trim() === "True") {
      execFileSync("powershell", ["-NoProfile", "-Command", `Remove-Item -LiteralPath '${target.replaceAll("'", "''")}' -Force`]);
    }
    const create = await send("create file", "src/agent_created.py");
    await create.getByRole("button", { name: "应用修改" }).click();
    await create.getByText("已写入", { exact: true }).waitFor({ timeout: 30000 });
    assert.equal(readFileSync(target, "utf8"), "# created by agent proposal\nVALUE = 7\n");
    await page.getByText("src/agent_created.py", { exact: true }).first().waitFor({ timeout: 30000 });
    await page.getByRole("tab", { name: /agent_created\.py/ }).first().waitFor({ timeout: 30000 });
    await shot(`${shots}/issue8-acp-new-${width}.png`);
    records.push({ step: "new-file", width, height, bytes: readFileSync(target, "utf8"), tree: true, sourceTab: true });

    // Conflict: change the target behind the proposal, then apply again.
    writeFileSync(target, "# manual conflict\n");
    const conflict = await send("create file", "src/agent_created.py");
    await conflict.getByRole("button", { name: "应用修改" }).click();
    await conflict.getByText("应用失败", { exact: false }).waitFor({ timeout: 30000 });
    assert.equal(readFileSync(target, "utf8"), "# manual conflict\n");
    assert.match(await conflict.innerText(), /已存在|已变化/);
    await shot(`${shots}/issue8-acp-conflict-${width}.png`);
    records.push({ step: "conflict", width, height, bytes: readFileSync(target, "utf8"), diffVisible: await conflict.locator(".agent-tool-diff").isVisible() });

    // Reset the files for the next size without another write.
    writeFileSync(target, "# manual conflict\n");
    writeFileSync(numerics, "a = 1\n");
  }

  writeFileSync(path.join(shots, "issue8-acp-apply.json"), JSON.stringify({
    commit: process.env.HERON_E2E_COMMIT ?? null,
    runtime: config.agent_runtime,
    fixture: config.agent_args[0],
    records,
  }, null, 2));
  console.log("issue8-acp: new-file apply and conflict passed at both sizes; refresh failure is covered by Vitest because WebView2 exposes a non-writable Tauri invoke");
}
