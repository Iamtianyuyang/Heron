#!/usr/bin/env node
// Heron local verification gate.
//
// Mirrors the checks that gate a merge/release and adds a machine-readable
// record under tmp/maintainer/. Run it from any worktree; it resolves the
// repository root from this file.
//
// Usage:
//   node maintainer/scripts/verify.mjs [--quick] [--install] [--e2e]
//        [--safe-install] [--only <id,id>] [--json <path>]
//
// Exit code 0 only when every required step passes.

import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";

const root = path.resolve(import.meta.dirname, "..", "..");
const args = process.argv.slice(2);
const flags = new Set(args.filter((arg) => arg.startsWith("--")));
const valueAfter = (name) => {
  const index = args.indexOf(name);
  return index >= 0 ? args[index + 1] : undefined;
};

const quick = flags.has("--quick");
const install = flags.has("--install");
const safeInstall = flags.has("--safe-install");
const e2e = flags.has("--e2e");
const only = valueAfter("--only")?.split(",").map((item) => item.trim()).filter(Boolean);
const jsonPath = valueAfter("--json");

const isWindows = process.platform === "win32";
const node = process.execPath;
const npm = isWindows ? "npm.cmd" : "npm";
const cargo = "cargo";
const go = "go";
const gofmt = "gofmt";
const uv = "uv";

const env = {
  ...process.env,
  CI: "1",
  // Keep test/runtime data away from the user's live Heron data.
  HERON_DATA_DIR: path.join(root, "tmp", "maintainer", "data"),
};
mkdirSync(env.HERON_DATA_DIR, { recursive: true });

const quote = (value) => (/[\s"]/u.test(value) ? `"${value.replaceAll('"', '\\"')}"` : value);

function runStep(step) {
  const started = Date.now();
  const printable = [step.cmd, ...step.args].map(quote).join(" ");
  process.stdout.write(`\n== ${step.name}\n   $ ${printable}\n`);
  const result = spawnSync(step.cmd, step.args, {
    cwd: step.cwd ?? root,
    env,
    encoding: "utf8",
    timeout: step.timeoutMs ?? 30 * 60 * 1000,
    maxBuffer: 32 * 1024 * 1024,
    shell: isWindows,
  });
  const durationMs = Date.now() - started;
  const output = `${result.stdout ?? ""}${result.stderr ?? ""}`;
  const emptyOutputFailure = step.expectEmptyOutput && output.trim().length > 0;
  const ok = result.status === 0 && !result.error && !emptyOutputFailure;
  const tail = output.trim().split(/\r?\n/).slice(-40).join("\n");
  if (ok) {
    process.stdout.write(`   PASS (${(durationMs / 1000).toFixed(1)}s)\n`);
  } else {
    process.stdout.write(`   FAIL (${(durationMs / 1000).toFixed(1)}s)\n`);
    if (result.error) process.stdout.write(`   error: ${result.error.message}\n`);
    if (emptyOutputFailure) process.stdout.write(`   unexpected output:\n${tail}\n`);
    else if (tail) process.stdout.write(`${tail}\n`);
  }
  return {
    id: step.id,
    name: step.name,
    command: printable,
    status: ok ? "pass" : "fail",
    exitCode: result.status,
    durationMs,
    outputTail: tail,
    error: result.error?.message,
  };
}

const steps = [
  {
    id: "npm-install",
    name: "Install frontend dependencies",
    cmd: npm,
    args: ["ci", ...(safeInstall ? ["--ignore-scripts"] : [])],
    enabled: install || safeInstall,
    timeoutMs: 20 * 60 * 1000,
  },
  {
    id: "typecheck",
    name: "Frontend typecheck (vue-tsc)",
    cmd: npm,
    args: ["run", "typecheck"],
    timeoutMs: 15 * 60 * 1000,
  },
  {
    id: "frontend-tests",
    name: "Frontend tests (vitest + node:test)",
    cmd: npm,
    args: ["run", "test"],
    timeoutMs: 20 * 60 * 1000,
  },
  {
    id: "frontend-build",
    name: "Frontend build (vue-tsc + vite)",
    cmd: npm,
    args: ["run", "build"],
    enabled: !quick,
    timeoutMs: 20 * 60 * 1000,
  },
  {
    id: "rust-fmt",
    name: "Rust format check",
    cmd: cargo,
    args: ["fmt", "--all", "--", "--check"],
    timeoutMs: 10 * 60 * 1000,
  },
  {
    id: "rust-clippy",
    name: "Rust clippy (workspace, -D warnings)",
    cmd: cargo,
    args: ["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"],
    timeoutMs: 40 * 60 * 1000,
  },
  {
    id: "rust-tests",
    name: "Rust workspace tests",
    cmd: cargo,
    args: ["test", "--workspace"],
    enabled: !quick,
    timeoutMs: 40 * 60 * 1000,
  },
  {
    id: "go-fmt",
    name: "Go format check (gofmt -l)",
    cmd: gofmt,
    args: ["-l", "."],
    cwd: path.join(root, "services", "heron-network"),
    expectEmptyOutput: true,
    timeoutMs: 5 * 60 * 1000,
  },
  {
    id: "go-vet",
    name: "Go vet",
    cmd: go,
    args: ["vet", "./..."],
    cwd: path.join(root, "services", "heron-network"),
    timeoutMs: 10 * 60 * 1000,
  },
  {
    id: "go-tests",
    name: "Go tests",
    cmd: go,
    args: ["test", "./..."],
    cwd: path.join(root, "services", "heron-network"),
    timeoutMs: 10 * 60 * 1000,
  },
  {
    id: "python-example",
    name: "Python example tests (DDPM 2D)",
    cmd: uv,
    args: [
      "run", "--python", "3.13", "--with", "numpy", "--with", "matplotlib",
      "python", "-m", "unittest", "discover", "-s", "code/tests", "-v",
    ],
    cwd: path.join(root, "examples", "ddpm-2d"),
    enabled: !quick,
    timeoutMs: 15 * 60 * 1000,
  },
  {
    id: "e2e",
    name: "Desktop E2E smoke (CDP)",
    cmd: node,
    args: ["tests/e2e/run.mjs", "tests/e2e/agent-smoke.mjs"],
    enabled: e2e,
    timeoutMs: 20 * 60 * 1000,
  },
];

const selected = steps.filter((step) => {
  if (step.enabled === false) return false;
  if (only?.length && !only.includes(step.id)) return false;
  return true;
});

if (install && safeInstall) {
  console.error("Use either --install or --safe-install, not both.");
  process.exit(2);
}

if (only?.length) {
  const unknown = only.filter((id) => !steps.some((step) => step.id === id));
  if (unknown.length) {
    console.error(`Unknown step id(s): ${unknown.join(", ")}`);
    console.error(`Known ids: ${steps.map((step) => step.id).join(", ")}`);
    process.exit(2);
  }
}

const git = (gitArgs) =>
  spawnSync("git", gitArgs, { cwd: root, encoding: "utf8", shell: isWindows }).stdout?.trim() ?? "";

const commit = git(["rev-parse", "HEAD"]);
const branch = git(["rev-parse", "--abbrev-ref", "HEAD"]);
const status = git(["status", "--porcelain"]);
const startedAt = new Date();
const started = Date.now();

if (!existsSync(path.join(root, "node_modules")) && !install && !safeInstall) {
  console.error("node_modules is missing. Re-run with --install (or --safe-install after inspecting the lockfile).");
  process.exit(2);
}

process.stdout.write(
  `Heron verify\ncommit ${commit || "unknown"} (${branch || "unknown"})\n` +
    `tree ${status ? "DIRTY" : "clean"}\n`,
);
if (status) process.stdout.write(`${status.split(/\r?\n/).slice(0, 20).join("\n")}\n`);

const results = [];
for (const step of selected) {
  results.push(runStep(step));
}

const finishedAt = new Date();
const ok = results.every((result) => result.status === "pass");
const record = {
  schema: 1,
  tool: "maintainer/scripts/verify.mjs",
  commit,
  branch,
  dirty: Boolean(status),
  startedAt: startedAt.toISOString(),
  finishedAt: finishedAt.toISOString(),
  durationMs: Date.now() - started,
  quick,
  e2e,
  ok,
  steps: results,
};

const outDir = path.join(root, "tmp", "maintainer");
mkdirSync(outDir, { recursive: true });
const stamp = finishedAt.toISOString().replace(/[:.]/g, "-");
const defaultJson = path.join(outDir, `verify-${commit.slice(0, 12) || "unknown"}-${stamp}.json`);
const targetJson = jsonPath ? path.resolve(root, jsonPath) : defaultJson;
mkdirSync(path.dirname(targetJson), { recursive: true });
writeFileSync(targetJson, `${JSON.stringify(record, null, 2)}\n`);

const summary = [
  `# Heron verification ${ok ? "PASS" : "FAIL"}`,
  "",
  `- commit: \`${commit || "unknown"}\` (${branch || "unknown"})`,
  `- tree: ${status ? "dirty" : "clean"}`,
  `- started: ${record.startedAt}`,
  `- duration: ${(record.durationMs / 1000).toFixed(1)}s`,
  "",
  "| Step | Result | Time |",
  "| --- | --- | --- |",
  ...results.map(
    (result) =>
      `| ${result.name} | ${result.status.toUpperCase()} | ${(result.durationMs / 1000).toFixed(1)}s |`,
  ),
  "",
  `Raw output: \`${path.relative(root, targetJson)}\``,
  "",
].join("\n");
const summaryPath = targetJson.replace(/\.json$/u, ".md");
writeFileSync(summaryPath, summary);

process.stdout.write(`\n${summary}\n`);
process.stdout.write(`Record: ${path.relative(root, targetJson)}\n`);
process.exit(ok ? 0 : 1);
