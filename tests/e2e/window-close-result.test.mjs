import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";

const root = path.resolve(import.meta.dirname, "..", "..");
const resultScript = path.join(root, "tests", "e2e", "window-close-result.ps1");
const quote = (value) => `'${value.replaceAll("'", "''")}'`;

function runPowershell(command) {
  const { stdout, stderr, status, error } = spawnSync(
    "powershell",
    ["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", command],
    { encoding: "utf8", timeout: 60000, stdio: ["ignore", "pipe", "pipe"] },
  );
  assert.ifError(error);
  return { stdout, stderr, status };
}

test(
  "close result keeps non-ASCII labels and paths through the pipe and the record",
  { skip: process.platform !== "win32" && "Windows PowerShell 5.1 only" },
  () => {
    const dir = mkdtempSync(path.join(os.tmpdir(), "heron-close-result-"));
    try {
      const recordPath = path.join(dir, "close-dialog.json");
      const command = [
        "$ErrorActionPreference = 'Stop'",
        // A fixed legacy code page, so the negative control does not depend on
        // the machine's ANSI code page (65001 would make the check vacuous).
        "[Console]::OutputEncoding = [System.Text.Encoding]::GetEncoding(1252)",
        "if ([Console]::OutputEncoding.CodePage -eq 65001) { throw 'console is UTF-8' }",
        `. ${quote(resultScript)}`,
        `Write-CloseResult -RecordPath ${quote(recordPath)} -Result ([pscustomobject]@{ ` +
          "buttons = @('取消并退出', '继续运行'); shot = 'C:\\证据\\close-dialog.png' })",
      ].join("; ");
      const { stdout, status } = runPowershell(command);
      assert.equal(status, 0);
      const parsed = JSON.parse(stdout.trim().split(/\r?\n/).filter(Boolean).pop());
      assert.deepEqual(parsed.buttons, ["取消并退出", "继续运行"]);
      assert.equal(parsed.shot, "C:\\证据\\close-dialog.png");
      assert.deepEqual(JSON.parse(readFileSync(recordPath, "utf8")), parsed);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  },
);

test(
  "close result survives a missing or unwritable record path",
  { skip: process.platform !== "win32" && "Windows PowerShell 5.1 only" },
  () => {
    const dir = mkdtempSync(path.join(os.tmpdir(), "heron-close-result-"));
    try {
      // A missing shots directory is created; a file in its place is reported
      // on stderr instead of replacing the result.
      const nested = path.join(dir, "shots", "close-dialog.json");
      const blockedParent = path.join(dir, "blocked");
      writeFileSync(blockedParent, "");
      const blocked = path.join(blockedParent, "close-dialog.json");
      const command = (recordPath) =>
        [
          "$ErrorActionPreference = 'Stop'",
          `. ${quote(resultScript)}`,
          `Write-CloseResult -RecordPath ${quote(recordPath)} -Result ([pscustomobject]@{ ` +
            "captureFailed = $true; captureFailureReason = 'dialog did not appear' })",
        ].join("; ");

      const nestedRun = runPowershell(command(nested));
      assert.equal(nestedRun.status, 0);
      const nestedResult = JSON.parse(nestedRun.stdout.trim());
      assert.deepEqual(nestedResult, {
        captureFailed: true,
        captureFailureReason: "dialog did not appear",
      });
      assert.deepEqual(JSON.parse(readFileSync(nested, "utf8")), nestedResult);
      assert.equal(nestedRun.stderr.trim(), "");

      const blockedRun = runPowershell(command(blocked));
      assert.equal(blockedRun.status, 0);
      assert.equal(JSON.parse(blockedRun.stdout.trim()).captureFailureReason, "dialog did not appear");
      assert.ok(!existsSync(blocked), "the blocked record path must not be created");
      assert.match(blockedRun.stderr, /close record not written to/);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  },
);
