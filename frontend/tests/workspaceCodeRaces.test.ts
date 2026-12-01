import { test } from "node:test";
import assert from "node:assert/strict";
import { useWorkspace } from "../src/composables/useWorkspace.ts";
import type { Bridge, ProjectFile, ProjectTree } from "../src/lib/types.ts";

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => { resolve = done; });
  return { promise, resolve };
}

const project = (root: string) => ({ name: root, root, description: null, branch: null, revision: null, dirty: false, missingDirs: [], codeRoots: ["code"] });
const tree: ProjectTree = { truncated: false, entries: [{ path: "code/a.py", kind: "file", size: 1 }] };
const tick = () => new Promise((resolve) => setTimeout(resolve, 0));

test("a pending code read cannot repopulate a closed project", async () => {
  const pending = deferred<ProjectFile>();
  const bridge = {
    mode: "unavailable",
    getOpenProject: async () => project("A"),
    listRecentProjects: async () => [],
    closeProject: async () => {},
    getProjectTree: async () => tree,
    readProjectFile: () => pending.promise,
  } as unknown as Bridge;
  const workspace = useWorkspace(bridge);
  await workspace.boot();
  await workspace.closeProject();
  pending.resolve({ path: "code/a.py", content: "stale" });
  await tick();
  assert.equal(workspace.state.project, null);
  assert.equal(workspace.state.file, null);
  assert.equal(workspace.state.fileLoading, false);
});

test("switching files keeps the old content marked as loading until the new read completes", async () => {
  const next = deferred<ProjectFile>();
  const bridge = {
    mode: "unavailable",
    getOpenProject: async () => project("A"),
    listRecentProjects: async () => [],
    getProjectTree: async () => tree,
    readProjectFile: (path: string) => path === "code/a.py"
      ? Promise.resolve({ path, content: "A" }) : next.promise,
  } as unknown as Bridge;
  const workspace = useWorkspace(bridge);
  await workspace.boot();
  await tick();
  workspace.selectCode("code/b.py");
  assert.equal(workspace.state.selectedPath, "code/b.py");
  assert.equal(workspace.state.file?.path, "code/a.py");
  assert.equal(workspace.state.fileLoading, true);
  next.resolve({ path: "code/b.py", content: "B" });
  await tick();
  assert.equal(workspace.state.file?.path, "code/b.py");
  assert.equal(workspace.state.fileLoading, false);
});

test("switching projects clears old code before the new tree and ignores old file reads", async () => {
  const oldRead = deferred<ProjectFile>();
  const newTree = deferred<ProjectTree>();
  const newRead = deferred<ProjectFile>();
  let treeCount = 0;
  let readCount = 0;
  const bridge = {
    mode: "unavailable",
    getOpenProject: async () => project("A"),
    listRecentProjects: async () => [],
    openProjectAt: async () => project("B"),
    getProjectTree: () => ++treeCount === 1 ? Promise.resolve(tree) : newTree.promise,
    readProjectFile: () => ++readCount === 1 ? oldRead.promise : newRead.promise,
  } as unknown as Bridge;
  const workspace = useWorkspace(bridge);
  await workspace.boot();
  oldRead.resolve({ path: "code/a.py", content: "A" });
  await tick();
  assert.equal(workspace.state.file?.content, "A");
  // A second A read remains pending as project B starts opening.
  const lateA = deferred<ProjectFile>();
  bridge.readProjectFile = () => lateA.promise;
  workspace.selectCode("code/a.py");
  const switching = workspace.openRecent("B");
  await tick();
  assert.equal(workspace.state.project?.root, "B");
  assert.equal(workspace.state.file, null, "old file must disappear before B tree resolves");
  lateA.resolve({ path: "code/a.py", content: "late A" });
  await tick();
  assert.equal(workspace.state.file, null, "an old project's file must not return");
  bridge.readProjectFile = () => newRead.promise;
  newTree.resolve(tree);
  await switching;
  newRead.resolve({ path: "code/a.py", content: "B" });
  await tick();
  assert.equal(workspace.state.file?.content, "B");
});
