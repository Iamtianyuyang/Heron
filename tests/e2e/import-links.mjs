import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import sample from "../../frontend/src/lib/__tests__/fixtures/theory-links.contract.json" with { type: "json" };

export default async function ({ page }) {
  if (process.env.HERON_E2E_ISOLATED !== "1") {
    throw new Error("HERON_E2E_ISOLATED=1 is required");
  }
  const root = mkdtempSync(path.resolve("tmp/dev/e2e-import-"));
  mkdirSync(path.join(root, "src"));
  writeFileSync(path.join(root, "src/model.py"), "def model():\n    return 1\n");
  const result = await page.evaluate(async (root) => {
    const invoke = window.__TAURI_INTERNALS__.invoke;
    const project = await invoke("import_project_at", { root });
    const file = {
      schema: 2,
      regions: [],
      evidence: [],
      links: [{
        id: "lnk_import_test",
        theory: { path: "theory/test.md", quote: { text: "model", hash: "sha256:abcd" } },
        code: { path: "src/model.py", start: 1, end: 2, hash: "sha256:abcd" },
      }],
    };
    let rejected = false;
    try {
      await invoke("save_links", { projectRoot: `${project.root}-other`, file, expectedHash: null });
    } catch {
      rejected = true;
    }
    if (!rejected) throw new Error("save accepted a different project root");
    await invoke("save_links", { projectRoot: project.root, file, expectedHash: null });
    return { project, loaded: await invoke("load_links") };
  }, root);
  assert.deepEqual(result.project.code_roots, ["src"]);
  assert.equal(result.loaded.file.links[0].code.path, "src/model.py");
  // Exercise the same request and error as the Rust and frontend contract tests
  // against the registered commands, using the hash from the legacy write.
  const updated = await page.evaluate(async ({ projectRoot, expectedHash, file }) => {
    const invoke = window.__TAURI_INTERNALS__.invoke;
    const saved = await invoke("save_links", { projectRoot, file, expectedHash });
    const stale = await invoke("save_links", {
      projectRoot, file: { schema: 3 }, expectedHash,
    }).catch((error) => error);
    return { saved, stale, reloaded: await invoke("load_links") };
  }, { projectRoot: result.project.root, expectedHash: result.loaded.hash, file: sample.file });
  assert.deepEqual(updated.saved.file, sample.file);
  assert.notEqual(updated.saved.hash, result.loaded.hash);
  assert.deepEqual(updated.stale, sample.conflict);
  assert.deepEqual(updated.reloaded, updated.saved);
  console.log("Desktop IPC saved and reloaded the imported links and rejected a stale write.");
}
