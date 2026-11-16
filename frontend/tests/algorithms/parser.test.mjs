import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import {
  exampleFiles,
  startVite,
} from "./helpers.mjs";

let server;
let parsePythonModule;

before(async () => {
  server = await startVite();
  ({ parsePythonModule } = await server.ssrLoadModule(
    "/src/features/algorithms/python.ts",
  ));
});

after(async () => {
  await server?.close();
});

test("parses the real DDPM module docstring and linked interfaces", () => {
  const parsed = parsePythonModule(exampleFiles().get("code/ddpm.py"));
  assert.match(parsed.summary, /Compact NumPy implementation of DDPM/);
  const train = parsed.interfaces.find((item) => item.name === "train_ddpm");
  assert.ok(train);
  assert.equal(train.line, 142);
  assert.equal(train.endLine, 186);
  assert.equal(train.returns, "TrainedModel");
  assert.equal(train.isPublic, true);
  assert.equal(train.isMethod, false);
  assert.match(train.summary, /Train a noise-prediction network/);
  assert.deepEqual(train.theory, ["theory/ddpm.md#training-objective"]);
  assert.deepEqual(train.validation, [
    "code/tests/test_ddpm.py::test_training_loss_is_finite",
  ]);
  const steps = train.parameters.find((item) => item.name === "steps");
  assert.equal(steps.kind, "keyword-only");
  assert.equal(steps.required, true);
  assert.equal(steps.annotation, "int");
  const batchSize = train.parameters.find(
    (item) => item.name === "batch_size",
  );
  assert.equal(batchSize.defaultValue, "256");
  assert.equal(batchSize.required, false);
  const progress = train.parameters.find((item) => item.name === "progress");
  assert.equal(progress.annotation, null);
  assert.equal(progress.defaultValue, "None");

  const sample = parsed.interfaces.find((item) => item.name === "sample_ddpm");
  assert.ok(sample);
  assert.deepEqual(sample.theory, ["theory/ddpm.md#sampling"]);
  assert.equal(sample.returns, "np.ndarray");

  const validate = parsed.interfaces.find(
    (item) => item.name === "Parameters.validate",
  );
  assert.ok(validate);
  assert.equal(validate.signature, "() -> None");
  assert.equal(validate.parameters.length, 0);
});

test("parses class methods and removes self", () => {
  const parsed = parsePythonModule(
    [
      "class Solver:",
      '    """Solver."""',
      "",
      "    def run(self, x: int) -> int:",
      '        """Run."""',
      "        return x",
      "",
      "    def _hidden(self):",
      "        pass",
      "",
    ].join("\n"),
  );
  const run = parsed.interfaces.find((item) => item.name === "Solver.run");
  assert.ok(run);
  assert.equal(run.isMethod, true);
  assert.equal(run.isPublic, true);
  assert.equal(run.parameters.length, 1);
  assert.equal(run.parameters[0].name, "x");
  assert.equal(run.signature, "(x: int) -> int");
  const hidden = parsed.interfaces.find(
    (item) => item.name === "Solver._hidden",
  );
  assert.ok(hidden);
  assert.equal(hidden.isPublic, false);
});

test("ignores def text inside docstrings and comments", () => {
  const parsed = parsePythonModule(
    [
      '"""Module.',
      "",
      "def fake(): pass",
      '"""',
      "# def commented(): pass",
      "def real(x: int) -> str:",
      '    """Doc.',
      "",
      "    Theory: theory.md#a",
      '    """',
      "    return str(x)",
      "",
    ].join("\n"),
  );
  assert.deepEqual(
    parsed.interfaces.map((item) => item.name),
    ["real"],
  );
  assert.deepEqual(parsed.interfaces[0].theory, ["theory.md#a"]);
});

test("parses multiline signatures, defaults, and reference lists", () => {
  const parsed = parsePythonModule(
    [
      "@decorator",
      "async def fetch(",
      '    first: dict[str, int] = {"a": 1},',
      "    *values: tuple[int, ...],",
      "    flag: bool = True,",
      ") -> list[str]:",
      '    """Fetch.',
      "",
      "    Theory: theory.md#fetch, theory.md#more",
      "    Validation: tests/test_fetch.py::test_fetch, tests/test_fetch.py",
      '    """',
      "    return []",
      "",
    ].join("\n"),
  );
  assert.equal(parsed.interfaces.length, 1);
  const fetch = parsed.interfaces[0];
  assert.equal(fetch.name, "fetch");
  assert.equal(fetch.returns, "list[str]");
  const first = fetch.parameters.find((item) => item.name === "first");
  assert.equal(first.defaultValue, '{"a": 1}');
  assert.equal(first.annotation, "dict[str, int]");
  const values = fetch.parameters.find((item) => item.name === "values");
  assert.equal(values.kind, "variadic");
  assert.equal(values.required, false);
  const flag = fetch.parameters.find((item) => item.name === "flag");
  assert.equal(flag.kind, "keyword-only");
  assert.deepEqual(fetch.theory, ["theory.md#fetch", "theory.md#more"]);
  assert.deepEqual(fetch.validation, [
    "tests/test_fetch.py::test_fetch",
    "tests/test_fetch.py",
  ]);
});

test("handles modules without a docstring", () => {
  const parsed = parsePythonModule("def add(a, b):\n    return a + b\n");
  assert.equal(parsed.doc, "");
  assert.equal(parsed.summary, "");
  assert.equal(parsed.interfaces[0].name, "add");
  assert.equal(parsed.interfaces[0].summary, "");
});
