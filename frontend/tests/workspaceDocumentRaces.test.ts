import { test } from "node:test";
import assert from "node:assert/strict";
import { useWorkspace } from "../src/composables/useWorkspace.ts";
import type { Bridge, ProjectBinaryFile, ProjectFile, ProjectInfo, ProjectTree } from "../src/lib/types.ts";

function deferred<T>() {
  const { promise, resolve, reject } = Promise.withResolvers<T>();
  return { promise, resolve, reject };
}

const codePath = "code/main.py";
const theoryPath = "theory/a.md";
const experimentPath = "experiments/README.md";
const pdfPath = "papers/a.pdf";
const pdf: ProjectBinaryFile = { path: pdfPath, base64: "JVBERi0=" };
const tree: ProjectTree = {
  truncated: false,
  entries: [codePath, theoryPath, experimentPath, pdfPath].map((path) => ({
    path, kind: "file", size: 10,
  })),
};

function fixture() {
  const project = (root: string): ProjectInfo => ({
    name: root, root, description: null, branch: null, revision: null,
    dirty: false, missingDirs: [], codeRoots: ["code"],
  });
  const bridge = {
    mode: "unavailable",
    getOpenProject: async () => project("A"),
    openProjectAt: async (root: string) => project(root),
    closeProject: async () => {},
    getProjectTree: async () => tree,
    listRecentProjects: async () => [],
    readProjectFile: async (path: string) => ({ path, content: "A" }),
  } as unknown as Bridge;
  const workspace = useWorkspace(bridge);
  return { bridge, workspace, state: workspace.state };
}

for (const channel of ["theory", "experiment"] as const) {
  const firstPath = channel === "theory" ? theoryPath : experimentPath;
  const secondPath = channel === "theory" ? "theory/b.md" : "experiments/b.md";
  const select = channel === "theory" ? "selectTheory" : "selectExperiment";
  const file = `${channel}File` as const;
  const error = `${channel}Error` as const;
  const loading = `${channel}Loading` as const;
  const selected = `${channel}Path` as const;

  async function startReads() {
    const { bridge, workspace, state } = fixture();
    await workspace.boot();
    const older = deferred<ProjectFile>();
    const current = deferred<ProjectFile>();
    bridge.readProjectFile = (path) => path === firstPath ? older.promise : current.promise;
    workspace[select](firstPath);
    workspace[select](secondPath);
    assert.equal(state[selected], secondPath);
    assert.equal(state[loading], true);
    return { bridge, workspace, state, older, current };
  }

  test(`${channel} keeps the current file when an older read succeeds last`, async () => {
    const { state, older, current } = await startReads();
    const latest = { path: secondPath, content: "current" };
    current.resolve(latest);
    await current.promise;
    assert.deepEqual(state[file], latest);
    older.resolve({ path: firstPath, content: "stale" });
    await older.promise;
    assert.deepEqual(state[file], latest);
    assert.equal(state[selected], secondPath);
    assert.equal(state[error], null);
    assert.equal(state[loading], false);
  });

  test(`${channel} ignores an older failure after the current read succeeds`, async () => {
    const { state, older, current } = await startReads();
    const latest = { path: secondPath, content: "current" };
    current.resolve(latest);
    await current.promise;
    older.reject(new Error("stale failure"));
    await older.promise.catch(() => {});
    assert.deepEqual(state[file], latest);
    assert.equal(state[error], null);
    assert.equal(state[loading], false);
  });

  test(`${channel} keeps the current error after an older success and permits retry`, async () => {
    const { bridge, workspace, state, older, current } = await startReads();
    current.reject(new Error("current failure"));
    await current.promise.catch(() => {});
    assert.equal(state[error], "current failure");
    assert.equal(state[loading], false);
    older.resolve({ path: firstPath, content: "stale" });
    await older.promise;
    assert.equal(state[file], null);
    assert.equal(state[error], "current failure");

    const retry = deferred<ProjectFile>();
    bridge.readProjectFile = () => retry.promise;
    workspace[select](secondPath);
    assert.equal(state[error], null);
    assert.equal(state[loading], true);
    const result = { path: secondPath, content: "retry" };
    retry.resolve(result);
    await retry.promise;
    assert.deepEqual(state[file], result);
    assert.equal(state[loading], false);
  });

  test(`${channel} stays loading if an older read finishes first`, async () => {
    const { state, older, current } = await startReads();
    older.resolve({ path: firstPath, content: "stale" });
    await older.promise;
    assert.equal(state[loading], true);
    current.resolve({ path: secondPath, content: "current" });
    await current.promise;
    assert.equal(state[loading], false);
  });
}

for (const pdfFirst of [true, false]) {
  const order = pdfFirst ? "PDF to Markdown" : "Markdown to PDF";
  test(`theory keeps text and binary consistent when switching ${order}`, async () => {
    const { bridge, workspace, state } = fixture();
    await workspace.boot();
    const markdown = deferred<ProjectFile>();
    const binary = deferred<ProjectBinaryFile>();
    const text = { path: theoryPath, content: "Markdown" };
    bridge.readProjectFile = () => markdown.promise;
    bridge.readProjectBinaryFile = () => binary.promise;
    workspace.selectTheory(pdfFirst ? pdfPath : theoryPath);
    workspace.selectTheory(pdfFirst ? theoryPath : pdfPath);

    if (pdfFirst) {
      markdown.resolve(text);
      await markdown.promise;
      binary.resolve(pdf);
      await binary.promise;
    } else {
      binary.resolve(pdf);
      await binary.promise;
      markdown.resolve(text);
      await markdown.promise;
    }
    assert.equal(state.theoryPath, pdfFirst ? theoryPath : pdfPath);
    assert.deepEqual(state.theoryFile, pdfFirst ? text : null);
    assert.deepEqual(state.theoryBinary, pdfFirst ? null : pdf);
    assert.equal(state.theoryError, null);
    assert.equal(state.theoryLoading, false);
  });
}

test("old document reads cannot commit during a project switch and new defaults load", async () => {
  const { bridge, workspace, state } = fixture();
  await workspace.boot();
  const oldTheory = deferred<ProjectBinaryFile>();
  const oldExperiment = deferred<ProjectFile>();
  bridge.readProjectBinaryFile = () => oldTheory.promise;
  bridge.readProjectFile = () => oldExperiment.promise;
  workspace.selectTheory(pdfPath);
  workspace.selectExperiment(experimentPath);

  const newTree = deferred<ProjectTree>();
  bridge.getProjectTree = () => newTree.promise;
  const switching = workspace.openRecent("B");
  await Promise.resolve();
  assert.equal(state.project?.root, "B");
  oldTheory.resolve(pdf);
  oldExperiment.reject(new Error("old project failure"));
  await Promise.allSettled([oldTheory.promise, oldExperiment.promise]);
  assert.equal(state.theoryFile, null);
  assert.equal(state.theoryBinary, null);
  assert.equal(state.theoryLoading, false);
  assert.equal(state.experimentFile, null);
  assert.equal(state.experimentError, null);
  assert.equal(state.experimentLoading, false);

  bridge.readProjectFile = async (path) => ({ path, content: "B" });
  newTree.resolve(tree);
  await switching;
  assert.equal(state.theoryPath, theoryPath);
  assert.deepEqual(state.theoryFile, { path: theoryPath, content: "B" });
  assert.equal(state.experimentPath, experimentPath);
  assert.deepEqual(state.experimentFile, { path: experimentPath, content: "B" });
});

test("closing a project clears loading and discards pending document reads", async () => {
  const { bridge, workspace, state } = fixture();
  await workspace.boot();
  const theory = deferred<ProjectFile>();
  const experiment = deferred<ProjectFile>();
  bridge.readProjectFile = (path) => path === theoryPath ? theory.promise : experiment.promise;
  workspace.selectTheory(theoryPath);
  workspace.selectExperiment(experimentPath);
  await workspace.closeProject();
  const loadingAfterClose = [state.theoryLoading, state.experimentLoading];
  theory.reject(new Error("late theory failure"));
  experiment.resolve({ path: experimentPath, content: "late experiment" });
  await Promise.allSettled([theory.promise, experiment.promise]);
  assert.equal(state.project, null);
  assert.equal(state.theoryPath, null);
  assert.equal(state.experimentPath, null);
  assert.equal(state.theoryFile, null);
  assert.equal(state.theoryBinary, null);
  assert.equal(state.experimentFile, null);
  assert.equal(state.theoryError, null);
  assert.equal(state.experimentError, null);
  assert.deepEqual(loadingAfterClose, [false, false]);
});

test("code, theory, and experiment reads can all be current at once", async () => {
  const { bridge, workspace, state } = fixture();
  const files = [codePath, theoryPath, experimentPath].map((path) => ({ path, content: "current" }));
  const reads = new Map(files.map((file) => [file.path, deferred<ProjectFile>()]));
  bridge.readProjectFile = (path) => reads.get(path)!.promise;
  await workspace.boot();
  assert.equal(state.fileLoading, true);
  assert.equal(state.theoryLoading, true);
  assert.equal(state.experimentLoading, true);
  for (const file of files) reads.get(file.path)!.resolve(file);
  await Promise.all([...reads.values()].map((read) => read.promise));
  assert.deepEqual([state.file, state.theoryFile, state.experimentFile], files);
  assert.deepEqual([state.fileLoading, state.theoryLoading, state.experimentLoading], [false, false, false]);
});
