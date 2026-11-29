import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { startVite } from "./helpers.mjs";

let server;
let createNavigation;

before(async () => {
  server = await startVite();
  ({ createNavigation } = await server.ssrLoadModule(
    "/src/composables/useNavigation.ts",
  ));
});

after(async () => {
  await server?.close();
});

function fakeWorkspace() {
  const calls = [];
  return {
    calls,
    selectCode: (path) => calls.push(["code", path]),
    selectTheory: (path) => calls.push(["theory", path]),
    selectExperiment: (path) => calls.push(["experiment", path]),
  };
}

test("exposes typed algorithm navigation without changing other views", () => {
  const workspace = fakeWorkspace();
  const navigation = createNavigation(workspace);
  assert.equal(navigation.view.value, "workspace");
  assert.equal(navigation.algorithmId.value, null);

  navigation.openAlgorithm("code/ddpm.py");
  assert.equal(navigation.view.value, "algorithms");
  assert.equal(navigation.algorithmId.value, "code/ddpm.py");

  navigation.selectAlgorithm("code/other.py");
  assert.equal(navigation.view.value, "algorithms");
  assert.equal(navigation.algorithmId.value, "code/other.py");

  navigation.navigate("experiments");
  assert.equal(navigation.algorithmId.value, "code/other.py");
  assert.equal(navigation.view.value, "experiments");
});

test("opens source, theory, and experiments through the existing targets", () => {
  const workspace = fakeWorkspace();
  const navigation = createNavigation(workspace);

  navigation.openCode("code/ddpm.py");
  assert.deepEqual(workspace.calls.at(-1), ["code", "code/ddpm.py"]);
  assert.equal(navigation.view.value, "workspace");

  navigation.openTheory("theory/ddpm.md");
  assert.deepEqual(workspace.calls.at(-1), ["theory", "theory/ddpm.md"]);
  assert.equal(navigation.view.value, "workspace");

  navigation.openExperiment("experiments/run_demo.py");
  assert.deepEqual(workspace.calls.at(-1), [
    "experiment",
    "experiments/run_demo.py",
  ]);
  assert.equal(navigation.view.value, "experiments");
});
