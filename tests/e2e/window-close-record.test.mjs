import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";

const root = path.resolve(import.meta.dirname, "..", "..");
const script = path.join(root, "tests", "e2e", "window-close.ps1");

test(
  "an aborted close still writes one close-dialog.json record",
  { skip: process.platform !== "win32" && "Win32/UIA close helper on Windows only" },
  () => {
    const dir = mkdtempSync(path.join(os.tmpdir(), "heron-close-record-"));
    try {
      const shot = path.join(dir, "shots", "close-dialog.png");
      const recordPath = path.join(dir, "shots", "close-dialog.json");
      const { stdout, stderr, status, error } = spawnSync(
        "powershell",
        [
          "-NoProfile",
          "-ExecutionPolicy",
          "Bypass",
          "-File",
          script,
          "-AppPid",
          "-1",
          "-ProjectRoot",
          dir,
          "-Shot",
          shot,
        ],
        { encoding: "utf8", timeout: 60000, stdio: ["ignore", "pipe", "pipe"] },
      );
      assert.ifError(error);
      assert.equal(status, 1);
      const lines = stdout.trim().split(/\r?\n/).filter(Boolean);
      assert.equal(lines.length, 1, `expected one JSON line, got: ${lines.join(" | ")}`);
      const result = JSON.parse(lines[0]);
      assert.deepEqual(Object.keys(result).sort(), [
        "buttons",
        "buttonsIncludeRunLabel",
        "captureFailed",
        "captureFailureReason",
        "clickedBy",
        "commit",
        "dialogSeen",
        "exited",
        "messageSeen",
        "runnerAfter",
        "runnerBefore",
        "shot",
      ]);
      assert.equal(result.dialogSeen, false);
      assert.equal(result.messageSeen, false);
      assert.deepEqual(result.buttons, []);
      assert.equal(result.clickedBy, null);
      assert.equal(result.shot, null);
      assert.equal(result.captureFailed, true);
      assert.match(result.captureFailureReason, /not running/u);
      assert.equal(result.exited, null);
      assert.equal(result.runnerBefore, 0);
      assert.equal(result.runnerAfter, null);
      assert.match(stderr, /not running/u);
      // The missing shots directory must not suppress the record.
      assert.ok(existsSync(recordPath), "the abort must still write close-dialog.json");
      assert.deepEqual(JSON.parse(readFileSync(recordPath, "utf8")), result);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  },
);
