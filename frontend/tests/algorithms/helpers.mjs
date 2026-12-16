import { readFileSync, readdirSync, statSync } from "node:fs";
import path from "node:path";
import { createServer } from "vite";

const frontendRoot = path.resolve(import.meta.dirname, "../..");
export const repositoryRoot = path.resolve(frontendRoot, "..");
export const exampleRoot = path.join(repositoryRoot, "examples", "ddpm-2d");

const SKIP_DIRS = new Set(["__pycache__", ".git", "node_modules"]);

function walk(directory) {
  const files = [];
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    if (SKIP_DIRS.has(entry.name)) {
      continue;
    }
    const absolute = path.join(directory, entry.name);
    if (entry.isDirectory()) {
      files.push(...walk(absolute));
    } else if (entry.isFile()) {
      files.push(absolute);
    }
  }
  return files;
}

export function exampleEntries() {
  return walk(exampleRoot).map((absolute) => ({
    path: path.relative(exampleRoot, absolute).replaceAll("\\", "/"),
    kind: "file",
    size: statSync(absolute).size,
  }));
}

export function exampleFiles() {
  const files = new Map();
  for (const absolute of walk(exampleRoot)) {
    files.set(
      path.relative(exampleRoot, absolute).replaceAll("\\", "/"),
      readFileSync(absolute, "utf8"),
    );
  }
  return files;
}

export async function startVite() {
  return createServer({
    root: frontendRoot,
    // SSR tests never serve a browser. Avoid concurrent client dependency
    // scans that can outlive the short-lived test workers on Windows.
    optimizeDeps: { noDiscovery: true, include: [] },
    configFile: path.join(frontendRoot, "vite.config.ts"),
    server: { middlewareMode: true },
    appType: "custom",
    logLevel: "silent",
  });
}

export function fakeReader(files) {
  return async (relativePath) => {
    if (!files.has(relativePath)) {
      throw new Error(`文件不存在: ${relativePath}`);
    }
    return files.get(relativePath);
  };
}
