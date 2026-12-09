import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";

const root = path.resolve(import.meta.dirname, "..", "..");
const resultScript = path.join(root, "tests", "e2e", "window-close-result.ps1");

test(
  "close result keeps non-ASCII labels and paths through the pipe and the record",
  { skip: process.platform !== "win32" && "Windows PowerShell 5.1 only" },
  () => {
    const dir = mkdtempSync(path.join(os.tmpdir(), "heron-close-result-"));
    try {
      const recordPath = path.join(dir, "close-dialog.json");
      const quote = (value) => `'${value.replaceAll("'", "''")}'`;
      const command = [
        // Reproduce a default console: Windows PowerShell 5.1 writes piped
        // JSON in this code page unless the writer switches to UTF-8.
        "[Console]::OutputEncoding = [System.Text.Encoding]::Default",
        `. ${quote(resultScript)}`,
        `Write-CloseResult -RecordPath ${quote(recordPath)} -Result ([pscustomobject]@{ ` +
          "buttons = @('取消并退出', '继续运行'); shot = 'C:\\证据\\close-dialog.png' })",
      ].join("; ");
      const { stdout, status, error } = spawnSync(
        "powershell",
        ["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", command],
        { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] },
      );
      assert.ifError(error);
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
