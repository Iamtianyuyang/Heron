import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import path from "node:path";

const root = path.resolve(import.meta.dirname, "..", "..");
const read = (file) => readFileSync(path.join(root, file), "utf8");
const version = (file) => JSON.parse(read(file)).version;
const git = (...args) => execFileSync("git", args, { cwd: root, encoding: "utf8", timeout: 30000 }).trim();

try {
  if (process.argv.length > 3 || (process.argv[2] && process.argv[2] !== "status")) {
    throw new Error("Usage: node maintainer/scripts/release.mjs status (read-only)");
  }
  const versions = {
    cargo: read("Cargo.toml").match(/^\[workspace\.package\]\r?\nversion = "([^"]+)"/m)?.[1],
    root: version("package.json"),
    frontend: version("frontend/package.json"),
    tauri: version("src-tauri/tauri.conf.json"),
  };
  const releases = JSON.parse(execFileSync("gh", ["api", "--paginate", "--slurp", "repos/Iamtianyuyang/Heron/releases?per_page=100"], {
    cwd: root, encoding: "utf8", timeout: 60000,
  })).flat();
  const published = releases.filter((release) => !release.draft && release.published_at);
  console.log(JSON.stringify({
    head: git("rev-parse", "HEAD"),
    dirty: Boolean(git("status", "--porcelain")),
    versions,
    currentPublished: published.some((release) => release.tag_name === `v${versions.tauri}`),
    published: published.slice(0, 5).map((release) => ({ tag: release.tag_name, url: release.html_url })),
  }, null, 2));
  if (!versions.cargo || new Set(Object.values(versions)).size !== 1) process.exitCode = 1;
} catch (error) {
  console.error(`release status failed: ${error.message}`);
  process.exitCode = 1;
}
