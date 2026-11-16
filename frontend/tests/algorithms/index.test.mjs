import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { exampleEntries, exampleFiles, fakeReader, startVite } from "./helpers.mjs";

let server;
let buildAlgorithmIndex;
let filterModules;
let moduleMatches;

before(async () => {
  server = await startVite();
  ({ buildAlgorithmIndex, filterModules, moduleMatches } =
    await server.ssrLoadModule("/src/features/algorithms/index.ts"));
});

after(async () => {
  await server?.close();
});

function project(files) {
  return {
    entries: Object.entries(files).map(([filePath, content]) => ({
      path: filePath,
      kind: "file",
      size: content.length,
    })),
    readFile: fakeReader(new Map(Object.entries(files))),
  };
}

const FIXTURE = {
  "code/plain.py":
    '"""Plain module."""\ndef solve(x: int) -> int:\n    """Solve the input."""\n    return x\n',
  "code/broken.py":
    '"""Broken links."""\ndef run():\n    """Run.\n\n    Theory: theory/main.md#not-there\n    Validation: code/tests/test_ok.py::test_absent\n    """\n    return 0\n',
  "code/ok.py":
    '"""Ok module."""\ndef train():\n    """Train.\n\n    Theory: theory/main.md#training\n    Validation: code/tests/test_ok.py::test_train\n    """\n    return 1\n',
  "code/unsafe.py":
    '"""Unsafe links."""\ndef run():\n    """Run.\n\n    Theory: ../escape.md#x\n    """\n    return 2\n',
  "code/tests/test_ok.py": "def test_train():\n    assert True\n",
  "theory/main.md": "# Main theory\n\n## Training\n\nText.\n",
  "code/README.md": "# Code notes\n",
  "code/__init__.py": "",
};

test("indexes the real DDPM example from source and resolved references", async () => {
  const index = await buildAlgorithmIndex({
    entries: exampleEntries(),
    readFile: fakeReader(exampleFiles()),
  });
  assert.equal(index.modules.length, 1);
  const module = index.modules[0];
  assert.equal(module.path, "code/ddpm.py");
  assert.equal(module.name, "ddpm");
  assert.equal(module.status, "linked");
  assert.equal(module.theoryTitle, "Denoising Diffusion Probabilistic Models");
  assert.equal(module.missing.length, 0);
  assert.equal(module.theory.length, 2);
  assert.equal(module.validation.length, 2);
  assert.ok(module.theory.every((item) => item.state === "resolved"));
  const training = module.validation.find(
    (item) => item.test === "test_training_loss_is_finite",
  );
  assert.equal(training.line, 40);
  const sampling = module.validation.find(
    (item) => item.test === "test_sampler_shapes_and_finiteness",
  );
  assert.equal(sampling.line, 47);
  assert.equal(index.counts.linked, 1);
  assert.equal(index.counts.unregistered, 0);
  assert.ok(!index.modules.some((item) => item.path.includes("/tests/")));
  assert.ok(!JSON.stringify(index).includes("测试通过"));
  assert.ok(!JSON.stringify(index).includes("验证通过"));
});

test("marks modules without references as pending and keeps files separate", async () => {
  const index = await buildAlgorithmIndex(project(FIXTURE));
  assert.deepEqual(
    index.modules.map((module) => module.path),
    ["code/broken.py", "code/ok.py", "code/plain.py", "code/unsafe.py"],
  );
  const plain = index.modules.find((module) => module.path === "code/plain.py");
  assert.equal(plain.status, "pending");
  assert.deepEqual(plain.missing, ["缺少理论引用", "缺少验证入口"]);
  assert.ok(!index.modules.some((item) => item.path.includes("/tests/")));
  assert.deepEqual(
    index.unregistered.map((item) => item.path),
    ["code/__init__.py", "code/README.md"],
  );
  assert.equal(index.counts.unregistered, 2);
});

test("reports broken anchors, missing tests, and unsafe paths without inventing evidence", async () => {
  const index = await buildAlgorithmIndex(project(FIXTURE));
  const ok = index.modules.find((module) => module.path === "code/ok.py");
  assert.equal(ok.status, "linked");
  assert.equal(ok.theoryTitle, "Main theory");
  assert.equal(ok.validation[0].line, 1);

  const broken = index.modules.find(
    (module) => module.path === "code/broken.py",
  );
  assert.equal(broken.status, "partial");
  assert.equal(broken.theory[0].state, "missing-anchor");
  assert.equal(broken.validation[0].state, "missing-test");
  assert.ok(broken.missing.includes("理论引用均未解析"));
  assert.ok(broken.missing.includes("验证入口均未解析"));
  assert.ok(broken.missing.includes("存在失效引用"));

  const unsafe = index.modules.find(
    (module) => module.path === "code/unsafe.py",
  );
  assert.equal(unsafe.theory[0].state, "unsafe");
  assert.ok(unsafe.missing.includes("缺少验证入口"));
});

test("keeps unreadable modules visible with their error", async () => {
  const files = new Map(Object.entries(FIXTURE));
  const index = await buildAlgorithmIndex({
    entries: Object.keys(FIXTURE).map((filePath) => ({
      path: filePath,
      kind: "file",
      size: null,
    })),
    readFile: async (filePath) => {
      if (filePath === "code/ok.py") {
        throw new Error("读取失败");
      }
      if (!files.has(filePath)) {
        throw new Error(`文件不存在: ${filePath}`);
      }
      return files.get(filePath);
    },
  });
  const ok = index.modules.find((module) => module.path === "code/ok.py");
  assert.equal(ok.status, "unreadable");
  assert.equal(ok.error, "读取失败");
  assert.equal(index.counts.unreadable, 1);
});

test("caps indexed modules and reports how many were skipped", async () => {
  const index = await buildAlgorithmIndex(project(FIXTURE), { maxFiles: 2 });
  assert.equal(index.modules.length, 2);
  assert.equal(index.truncatedFiles, 2);
});

test("filters by interface, theory title, reference, and status", async () => {
  const index = await buildAlgorithmIndex({
    entries: exampleEntries(),
    readFile: fakeReader(exampleFiles()),
  });
  const module = index.modules[0];
  assert.equal(moduleMatches(module, "train_ddpm"), true);
  assert.equal(moduleMatches(module, "denoising"), true);
  assert.equal(moduleMatches(module, "test_sampler"), true);
  assert.equal(moduleMatches(module, "unrelated"), false);
  assert.equal(filterModules(index.modules, "", "linked").length, 1);
  assert.equal(filterModules(index.modules, "", "attention").length, 0);

  const fixture = await buildAlgorithmIndex(project(FIXTURE));
  assert.equal(filterModules(fixture.modules, "", "attention").length, 3);
  assert.equal(
    filterModules(fixture.modules, "solve", "all").map((item) => item.path)[0],
    "code/plain.py",
  );
});
