import { appendFileSync, cpSync, mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import path from "node:path";

const root = path.resolve(import.meta.dirname, "..", "..");
const base = path.join(root, "tmp", "dev");
mkdirSync(base, { recursive: true });
const run = mkdtempSync(path.join(base, "e2e-"));
const project = path.join(run, "project");
const data = path.join(run, "data");
cpSync(path.join(root, "examples", "ddpm-2d"), project, {
  recursive: true,
  filter: (source) => ![".heron.lock", "__pycache__", ".git", "data"].includes(path.basename(source)),
});
const theory = path.join(project, "theory", "ddpm.md");
if (process.env.HERON_SEED_EXTERNAL_LINK === "1") {
  appendFileSync(theory, "\n\n[external-audit](http://127.0.0.1:8765/clicked)\n");
}
mkdirSync(data);
writeFileSync(path.join(data, "config.json"), JSON.stringify({
  recent_projects: [{ root: project, name: "DDPM 2D (E2E)" }],
}));
console.log(run);
