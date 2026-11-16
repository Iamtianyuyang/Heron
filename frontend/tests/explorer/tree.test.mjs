import assert from "node:assert/strict";
import test from "node:test";
import {
  ancestorPaths,
  availableDirectories,
  buildTree,
  categorize,
  firstChildIndex,
  firstSelectableIndex,
  lastSelectableIndex,
  parentIndex,
  retainExpanded,
  searchTree,
  stepSelectableIndex,
  treePaths,
  visibleRows,
} from "../../src/features/explorer/tree.ts";

const isText = (path) => !path.endsWith(".bin");
const entries = [
  { path: "README.md", kind: "file", size: 10 },
  { path: "code", kind: "dir", size: null },
  { path: "code/model.py", kind: "file", size: 20 },
  { path: "code/tests", kind: "dir", size: null },
  { path: "code/tests/test_model.py", kind: "file", size: 30 },
  { path: "code/nested/deep", kind: "dir", size: null },
  { path: "code/nested/deep/run.py", kind: "file", size: 40 },
  { path: "theory", kind: "dir", size: null },
  { path: "theory/model.md", kind: "file", size: 50 },
  { path: "data/empty", kind: "dir", size: null },
  { path: "paper.bin", kind: "file", size: 60 },
];

test("builds real nesting, implicit parents and directory-first order", () => {
  const tree = buildTree(entries, isText);
  assert.deepEqual(
    tree.map((node) => node.name),
    ["code", "data", "theory", "paper.bin", "README.md"],
  );
  const code = tree.find((node) => node.path === "code");
  assert.ok(code);
  assert.deepEqual(
    code.children.map((node) => node.name),
    ["nested", "tests", "model.py"],
  );
  const data = tree.find((node) => node.path === "data");
  assert.ok(data);
  assert.equal(data.children[0].path, "data/empty");
  const binary = tree.find((node) => node.path === "paper.bin");
  assert.equal(binary.previewable, false);
  assert.equal(binary.category, "binary");
  const nested = code.children[0];
  assert.equal(nested.children[0].path, "code/nested/deep");
});

test("classifies docs, tests, experiments, data and code by real path", () => {
  assert.equal(categorize("code/model.py", "file"), "code");
  assert.equal(categorize("code/tests/test_model.py", "file"), "test");
  assert.equal(categorize("tests/test_model.py", "file"), "test");
  assert.equal(categorize("theory/model.md", "file"), "doc");
  assert.equal(categorize("papers/paper.pdf", "file", false), "doc");
  assert.equal(categorize("experiments/run.py", "file"), "experiment");
  assert.equal(categorize("data/sample.csv", "file"), "data");
  assert.equal(categorize("notes.txt", "file"), "text");
  assert.equal(categorize("blob.bin", "file", false), "binary");
  assert.equal(categorize("anything", "dir"), "folder");
});

test("computes ancestors and retains only project-owned expansion", () => {
  assert.deepEqual(ancestorPaths("code/tests/test_model.py"), [
    "code",
    "code/tests",
  ]);
  assert.deepEqual(ancestorPaths("README.md"), []);
  const tree = buildTree(entries, isText);
  const retained = retainExpanded(
    new Set(["code", "code/tests", "stale/path"]),
    tree,
  );
  assert.deepEqual([...retained].sort(), ["code", "code/tests"]);
  assert.ok(availableDirectories(tree).has("code/nested/deep"));
  assert.ok(treePaths(tree).has("code/model.py"));
});

test("flattens expanded branches and reports empty directories", () => {
  const tree = buildTree(entries, isText);
  const collapsed = visibleRows(tree, new Set());
  assert.deepEqual(
    collapsed.map((row) => row.path),
    ["code", "data", "theory", "paper.bin", "README.md"],
  );
  const expanded = visibleRows(tree, new Set(["code", "code/tests"]));
  assert.deepEqual(
    expanded.map((row) => row.path),
    [
      "code",
      "code/nested",
      "code/tests",
      "code/tests/test_model.py",
      "code/model.py",
      "data",
      "theory",
      "paper.bin",
      "README.md",
    ],
  );
  const empty = visibleRows(tree, new Set(["data", "data/empty"]));
  const hint = empty.find((row) => row.kind === "empty");
  assert.ok(hint);
  assert.equal(hint.name, "空目录");
  assert.equal(hint.selectable, false);
  assert.equal(hint.depth, 2);
});

test("filters by path and keeps ancestors while force-expanding matches", () => {
  const tree = buildTree(entries, isText);
  const fileMatch = searchTree(tree, "test_model");
  assert.equal(fileMatch.matches, 1);
  const fileRows = visibleRows(fileMatch.tree, new Set(), true);
  assert.deepEqual(
    fileRows.map((row) => row.path),
    ["code", "code/tests", "code/tests/test_model.py"],
  );

  const directoryMatch = searchTree(tree, "tests");
  assert.equal(directoryMatch.matches, 1);
  const directoryRows = visibleRows(directoryMatch.tree, new Set(), true);
  assert.deepEqual(
    directoryRows.map((row) => row.path),
    ["code", "code/tests", "code/tests/test_model.py"],
  );

  const pathMatch = searchTree(tree, "deep/run");
  assert.equal(pathMatch.matches, 1);
  assert.deepEqual(
    visibleRows(pathMatch.tree, new Set(), true).map((row) => row.path),
    ["code", "code/nested", "code/nested/deep", "code/nested/deep/run.py"],
  );

  assert.deepEqual(searchTree(tree, "missing").tree, []);
  assert.equal(searchTree(tree, "").matches, 0);
});

test("steps through selectable rows and finds parents and children", () => {
  const tree = buildTree(entries, isText);
  const rows = visibleRows(
    tree,
    new Set(["code", "code/nested", "code/tests", "data", "data/empty"]),
  );
  const code = rows.findIndex((row) => row.path === "code");
  assert.equal(stepSelectableIndex(rows, code, 1), code + 1);
  assert.equal(firstSelectableIndex(rows), 0);
  assert.equal(lastSelectableIndex(rows), rows.length - 1);
  const model = rows.findIndex((row) => row.path === "code/model.py");
  assert.equal(rows[parentIndex(rows, model)].path, "code");
  assert.equal(rows[firstChildIndex(rows, code)].path, "code/nested");
  const emptyDir = rows.findIndex((row) => row.path === "data/empty");
  assert.equal(rows[emptyDir + 1].kind, "empty");
  assert.equal(firstChildIndex(rows, emptyDir), -1);
  assert.equal(stepSelectableIndex(rows, 0, -1), 0);
  assert.equal(stepSelectableIndex(rows, rows.length - 1, 1), lastSelectableIndex(rows));
});
