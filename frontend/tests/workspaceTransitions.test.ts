import { test } from "node:test";
import assert from "node:assert/strict";
import { useWorkspace } from "../src/composables/useWorkspace.ts";
import type { Bridge, ProjectInfo, ProjectTree } from "../src/lib/types.ts";

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => { resolve = done; });
  return { promise, resolve };
}

const project = (root: string): ProjectInfo => ({
  name: root,
  root,
  description: null,
  branch: null,
  revision: null,
  dirty: false,
  missingDirs: [],
  codeRoots: ["code"],
});

function treeFor(root: string): ProjectTree {
  const tag = root.toLowerCase();
  return {
    truncated: false,
    entries: [
      { path: `code/${tag}.py`, kind: "file", size: 1 },
      { path: `theory/${tag}.md`, kind: "file", size: 1 },
      { path: `experiments/${tag}.txt`, kind: "file", size: 1 },
    ],
  };
}

const tick = () => new Promise((resolve) => setTimeout(resolve, 0));

test("the newest project keeps its tree and paths when tree reads resolve out of order", async () => {
  const treeA = deferred<ProjectTree>();
  const treeB = deferred<ProjectTree>();
  const pending = [treeA, treeB];
  let treeCalls = 0;
  const bridge = {
    mode: "unavailable",
    getOpenProject: async () => null,
    listRecentProjects: async () => [],
    openProjectAt: async (root: string) => project(root),
    getProjectTree: () => pending[treeCalls++].promise,
    readProjectFile: async (path: string) => ({ path, content: path }),
  } as unknown as Bridge;
  const workspace = useWorkspace(bridge);

  const openingA = workspace.openRecent("/work/a");
  const openingB = workspace.openRecent("/work/b");
  await tick();
  assert.equal(workspace.state.project?.root, "/work/b");
  assert.equal(workspace.state.busy, true);

  // The newer project resolves first and fills the workspace.
  treeB.resolve(treeFor("b"));
  await tick();
  assert.equal(workspace.state.tree?.entries[0]?.path, "code/b.py");
  assert.deepEqual(workspace.state.openPaths, ["code/b.py"]);
  assert.equal(workspace.state.selectedPath, "code/b.py");
  assert.deepEqual(workspace.state.theoryPaths, ["theory/b.md"]);
  assert.equal(workspace.state.theoryPath, "theory/b.md");
  assert.deepEqual(workspace.state.experimentPaths, ["experiments/b.txt"]);
  assert.equal(workspace.state.experimentPath, "experiments/b.txt");

  // The superseded project resolves last and must write nothing.
  treeA.resolve(treeFor("a"));
  await Promise.all([openingA, openingB]);
  await tick();
  assert.equal(workspace.state.project?.root, "/work/b");
  assert.deepEqual(
    workspace.state.tree?.entries.map((entry) => entry.path),
    ["code/b.py", "theory/b.md", "experiments/b.txt"],
  );
  assert.deepEqual(workspace.state.openPaths, ["code/b.py"]);
  assert.equal(workspace.state.selectedPath, "code/b.py");
  assert.deepEqual(workspace.state.theoryPaths, ["theory/b.md"]);
  assert.equal(workspace.state.theoryPath, "theory/b.md");
  assert.deepEqual(workspace.state.experimentPaths, ["experiments/b.txt"]);
  assert.equal(workspace.state.experimentPath, "experiments/b.txt");
  assert.equal(workspace.state.file?.path, "code/b.py");
  assert.equal(workspace.state.busy, false);
});

test("a close during an in-flight enter leaves no tree behind", async () => {
  const treeA = deferred<ProjectTree>();
  const bridge = {
    mode: "unavailable",
    getOpenProject: async () => null,
    listRecentProjects: async () => [],
    openProjectAt: async (root: string) => project(root),
    getProjectTree: () => treeA.promise,
    closeProject: async () => {},
    readProjectFile: async (path: string) => ({ path, content: path }),
  } as unknown as Bridge;
  const workspace = useWorkspace(bridge);

  const opening = workspace.openRecent("/work/a");
  await tick();
  assert.equal(workspace.state.project?.root, "/work/a");
  assert.equal(workspace.state.busy, true);

  // The close owns the workspace while the tree read is still pending. The
  // backend close has finished, but the superseded enter is still in flight,
  // so busy stays raised until every transition ends.
  const closing = workspace.closeProject();
  await closing;
  assert.equal(workspace.state.project, null);
  assert.equal(workspace.state.tree, null);
  assert.equal(workspace.state.busy, true);

  treeA.resolve(treeFor("a"));
  await opening;
  await tick();
  assert.equal(workspace.state.project, null);
  assert.equal(workspace.state.tree, null);
  assert.deepEqual(workspace.state.openPaths, []);
  assert.deepEqual(workspace.state.theoryPaths, []);
  assert.deepEqual(workspace.state.experimentPaths, []);
  assert.equal(workspace.state.selectedPath, null);
  assert.equal(workspace.state.theoryPath, null);
  assert.equal(workspace.state.experimentPath, null);
  assert.equal(workspace.state.busy, false);
});

test("a refresh that completes after a close does not repopulate the tree", async () => {
  const refreshTree = deferred<ProjectTree>();
  let treeCalls = 0;
  const bridge = {
    mode: "unavailable",
    getOpenProject: async () => project("/work/a"),
    listRecentProjects: async () => [],
    getProjectTree: () => {
      treeCalls += 1;
      return treeCalls === 1
        ? Promise.resolve(treeFor("a"))
        : refreshTree.promise;
    },
    closeProject: async () => {},
    readProjectFile: async (path: string) => ({ path, content: path }),
  } as unknown as Bridge;
  const workspace = useWorkspace(bridge);
  await workspace.boot();
  await tick();

  const refreshing = workspace.refresh();
  await tick();
  const closing = workspace.closeProject();
  await closing;

  refreshTree.resolve(treeFor("a"));
  await refreshing;
  await tick();
  assert.equal(workspace.state.project, null);
  assert.equal(workspace.state.tree, null);
  assert.deepEqual(workspace.state.openPaths, []);
  assert.equal(workspace.state.busy, false);
});

test("a refresh that finishes during a close keeps busy raised until the close ends", async () => {
  const closeGate = deferred<void>();
  const refreshOpen = deferred<ProjectInfo>();
  let openCalls = 0;
  const bridge = {
    mode: "unavailable",
    getOpenProject: () => {
      openCalls += 1;
      return openCalls === 1
        ? Promise.resolve(project("/work/a"))
        : refreshOpen.promise;
    },
    listRecentProjects: async () => [],
    getProjectTree: async () => treeFor("a"),
    closeProject: () => closeGate.promise,
    readProjectFile: async (path: string) => ({ path, content: path }),
  } as unknown as Bridge;
  const workspace = useWorkspace(bridge);
  await workspace.boot();
  await tick();

  // The close owns the backend and holds busy; a refresh starts during it and
  // resolves first. It must not re-enable the project switcher mid-close.
  const closing = workspace.closeProject();
  await tick();
  const refreshing = workspace.refresh();
  await tick();
  assert.equal(workspace.state.busy, true);

  refreshOpen.resolve(project("/work/a"));
  await refreshing;
  await tick();
  assert.equal(workspace.state.busy, true, "busy must stay raised while the close is in flight");
  assert.equal(workspace.state.project?.root, "/work/a");

  closeGate.resolve();
  await closing;
  await tick();
  assert.equal(workspace.state.busy, false);
  assert.equal(workspace.state.project, null);
  assert.equal(workspace.state.tree, null);
});
