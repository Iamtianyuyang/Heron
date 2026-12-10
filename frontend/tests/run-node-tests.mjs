#!/usr/bin/env node
// Run the frontend's node:test files from explicit paths.
//
// `node --test "tests/**/*.test.mjs"` exits 0 when the glob matches nothing,
// so deleting every node:test file would still leave `npm test` green. This
// runner resolves the globs first, refuses to run when a pattern matches no
// files, and then starts `node --test` with the explicit file list.
//
// Positional arguments replace the default patterns, for example:
//   node tests/run-node-tests.mjs "tests/algorithms/**/*.test.mjs"

import { spawnSync } from "node:child_process";
import { globSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const frontendRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const defaultPatterns = ["tests/**/*.test.mjs", "tests/**/*.test.ts"];
const patterns = process.argv.slice(2).length > 0 ? process.argv.slice(2) : defaultPatterns;

const files = new Set();
for (const pattern of patterns) {
  const matches = globSync(pattern, { cwd: frontendRoot }).sort();
  if (matches.length === 0) {
    console.error(`No Node test files matched "${pattern}"; refusing to run an empty suite.`);
    process.exit(2);
  }
  for (const match of matches) files.add(path.resolve(frontendRoot, match));
}

console.log(`node:test (${files.size} files)`);
const result = spawnSync(
  process.execPath,
  [
    "--experimental-strip-types",
    "--test",
    "--import",
    "./tests/register-loader.mjs",
    ...[...files].sort(),
  ],
  { cwd: frontendRoot, stdio: "inherit" },
);
if (result.error) {
  console.error(result.error.message);
  process.exit(1);
}
process.exit(result.status ?? 1);
