import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import path from "node:path";

// The scenario writes to the real clipboard, so it must put the developer's
// text back. Non-text clipboard content is left untouched and never replaced.
const NO_TEXT = "<<heron-e2e-no-text-clipboard>>";

function readClipboard() {
  return execFileSync(
    "powershell",
    [
      "-NoProfile",
      "-Command",
      `Add-Type -AssemblyName System.Windows.Forms; if ([System.Windows.Forms.Clipboard]::ContainsText()) { [Console]::Out.Write([System.Windows.Forms.Clipboard]::GetText()) } else { [Console]::Out.Write('${NO_TEXT}') }`,
    ],
    { encoding: "utf8" },
  );
}

function writeClipboard(text) {
  // Pass the text through stdin so quotes or newlines in the saved content
  // cannot break the PowerShell command line.
  execFileSync(
    "powershell",
    ["-NoProfile", "-Command", "Set-Clipboard -Value ([Console]::In.ReadToEnd())"],
    { input: text, encoding: "utf8" },
  );
}

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const config = JSON.parse(readFileSync(path.join(process.env.HERON_DATA_DIR, "config.json"), "utf8"));
  const root = config.recent_projects[0].root;
  const primary = `heron.agent.history.v1:${root}`;
  const backup = `heron.agent.history.backup.v1:${root}`;
  const sibling = `${primary}.unreadable`;
  const corrupt = '{"auditFixture":';
  const siblingHistory = '[{"id":1,"role":"user","text":"sibling project history"}]';

  await setViewport(1440, 900);
  const recent = page.locator(".start-screen .recent-row").filter({ hasText: root });
  // A reused window may still show a project; close it through its own menu
  // and reload so the scenario starts from the latest frontend and a clean state.
  if (!(await recent.count())) {
    const switcher = page.locator("#project-switcher-button");
    if (await switcher.count()) {
      await switcher.click();
      await page.getByRole("menuitem", { name: "关闭项目" }).click();
    }
    await page.reload({ waitUntil: "domcontentloaded" });
  }
  await recent.waitFor({ timeout: 30000 });
  await page.evaluate(({ primary, sibling, corrupt, siblingHistory }) => {
    localStorage.setItem(primary, corrupt);
    localStorage.setItem(sibling, siblingHistory);
  }, { primary, sibling, corrupt, siblingHistory });
  await recent.click();
  // The AppBar exists on the start screen too; wait for the workspace before
  // toggling, otherwise the click can land before WorkspaceView is mounted.
  await page.locator(".unified-workspace").waitFor({ timeout: 30000 });
  const toggle = page.getByRole("button", { name: "显示或隐藏 Coding Agent" });
  await toggle.waitFor({ timeout: 30000 });
  const warning = page.locator(".agent-history-warning");
  if (!(await warning.isVisible())) await toggle.click();
  await warning.waitFor({ timeout: 30000 });
  assert.match(await warning.innerText(), /不是有效的 JSON.*已备份/);
  const stored = await page.evaluate((keys) => keys.map((key) => localStorage.getItem(key)), [primary, backup, sibling]);
  assert.deepEqual(stored, [corrupt, corrupt, siblingHistory]);
  await shot(path.join(process.env.HERON_E2E_SHOTS, "agent-history-warning.png"));
  await warning.getByRole("button", { name: "关闭", exact: true }).click();
  await warning.waitFor({ state: "hidden" });
  assert.deepEqual(
    await page.evaluate((keys) => keys.map((key) => localStorage.getItem(key)), [primary, backup, sibling]),
    stored,
  );

  // Close and reopen the project so history loads again, then make only the
  // backup write fail. This exercises the path where the corrupt value has no
  // second copy, so Close must stay unavailable until the copy succeeds.
  await page.locator("#project-switcher-button").click();
  await page.getByRole("menuitem", { name: "关闭项目" }).click();
  const reopened = page.locator(".start-screen .recent-row").filter({ hasText: root });
  await reopened.waitFor({ timeout: 30000 });
  await page.evaluate(({ primary, backup, corrupt }) => {
    localStorage.removeItem(backup);
    localStorage.setItem(primary, corrupt);
    const original = Storage.prototype.setItem;
    Storage.prototype.setItem = function (key, value) {
      if (key === backup) {
        throw new DOMException("quota exceeded", "QuotaExceededError");
      }
      return original.call(this, key, value);
    };
  }, { primary, backup, corrupt });
  await reopened.click();
  const secondToggle = page.getByRole("button", { name: "显示或隐藏 Coding Agent" });
  await secondToggle.waitFor({ timeout: 30000 });
  if (!(await warning.isVisible())) await secondToggle.click();
  await warning.waitFor({ timeout: 30000 });
  assert.match(await warning.innerText(), /无法备份.*历史保存已暂停/);
  assert.equal(await warning.getByRole("button", { name: "关闭", exact: true }).count(), 0);
  const savedClipboard = readClipboard();
  try {
    await warning.getByRole("button", { name: "复制原始内容" }).click();
    await warning.getByRole("button", { name: "已复制" }).waitFor();
    assert.equal(readClipboard().trimEnd(), corrupt);
    await shot(path.join(process.env.HERON_E2E_SHOTS, "agent-history-copy-gate.png"));
  } finally {
    if (savedClipboard !== NO_TEXT) {
      try {
        writeClipboard(savedClipboard);
      } catch {
        // A failed restore must not hide the scenario result.
      }
    }
  }
  await warning.getByRole("button", { name: "关闭", exact: true }).click();
  await warning.waitFor({ state: "hidden" });
  assert.equal(await page.evaluate((key) => localStorage.getItem(key), primary), corrupt);
  console.log("agent-history: warning visible and dismissible, corrupt value backed up, sibling history preserved");
  console.log("agent-history: backup failure keeps Close hidden until the raw value is copied to the clipboard");
}
