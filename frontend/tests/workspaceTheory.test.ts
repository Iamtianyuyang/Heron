import { test } from "node:test";
import assert from "node:assert/strict";
import { useWorkspace } from "../src/composables/useWorkspace.ts";
import type { Bridge } from "../src/lib/types.ts";

function fakeBridge(): Bridge {
  return {
    mode: "unavailable",
    getOpenProject: async () => ({
      name: "Demo",
      description: null,
      root: "/tmp/demo",
      branch: null,
      revision: null,
      dirty: false,
      missingDirs: [],
      codeRoots: [],
    }),
    getProjectTree: async () => ({
      truncated: false,
      entries: [
        { path: "code/ddpm.py", kind: "file", size: 10 },
        { path: "theory/ddpm.md", kind: "file", size: 10 },
        { path: "theory/notes.txt", kind: "file", size: 10 },
        { path: "papers/ddpm.pdf", kind: "file", size: 10 },
        { path: "papers/readme.md", kind: "file", size: 10 },
      ],
    }),
    readProjectFile: async (path) => ({ path, content: "# Demo theory\n" }),
    readProjectBinaryFile: async (path) => ({ path, base64: "JVBERi0=" }),
    listRecentProjects: async () => [],
  } as unknown as Bridge;
}

test("lists theory Markdown and paper PDFs as readable theory paths", async () => {
  const workspace = useWorkspace(fakeBridge());
  await workspace.boot();
  assert.deepEqual(workspace.state.theoryPaths, [
    "theory/ddpm.md",
    "papers/ddpm.pdf",
  ]);
  assert.equal(workspace.state.theoryFile?.path, "theory/ddpm.md");
});

test("loads a PDF theory file through the binary bridge", async () => {
  const workspace = useWorkspace(fakeBridge());
  await workspace.boot();
  workspace.selectTheory("papers/ddpm.pdf");
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(workspace.state.theoryPath, "papers/ddpm.pdf");
  assert.equal(workspace.state.theoryBinary?.path, "papers/ddpm.pdf");
  assert.equal(workspace.state.theoryBinary?.base64, "JVBERi0=");
  assert.equal(workspace.state.theoryFile, null);
  assert.equal(workspace.state.theoryError, null);
});

test("a rejected project close preserves the workspace and exposes the reason", async () => {
  const bridge = fakeBridge();
  bridge.closeProject = async () => { throw new Error("项目实验正在运行"); };
  const workspace = useWorkspace(bridge);
  await workspace.boot();
  await workspace.closeProject();
  assert.equal(workspace.state.project?.root, "/tmp/demo");
  assert.equal(workspace.state.theoryPath, "theory/ddpm.md");
  assert.match(workspace.state.error ?? "", /项目实验正在运行/);
});
