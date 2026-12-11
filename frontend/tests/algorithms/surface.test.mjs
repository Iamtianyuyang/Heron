import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { createSSRApp } from "vue";
import { renderToString } from "vue/server-renderer";
import { exampleEntries, exampleFiles, fakeReader, startVite } from "./helpers.mjs";

let server;
let AlgorithmsSurface;
let buildAlgorithmIndex;
let realIndex;

before(async () => {
  server = await startVite();
  ({ default: AlgorithmsSurface } = await server.ssrLoadModule(
    "/src/features/algorithms/AlgorithmsSurface.vue",
  ));
  ({ buildAlgorithmIndex } = await server.ssrLoadModule(
    "/src/features/algorithms/index.ts",
  ));
  realIndex = await buildAlgorithmIndex({
    entries: exampleEntries(),
    readFile: fakeReader(exampleFiles()),
  });
});

after(async () => {
  await server?.close();
});

async function render(state, selectedId) {
  return renderToString(
    createSSRApp(AlgorithmsSurface, { state, selectedId }),
  );
}

function module(overrides = {}) {
  return {
    id: "code/example.py",
    name: "example",
    path: "code/example.py",
    doc: "",
    summary: "",
    interfaces: [],
    theory: [],
    validation: [],
    theoryTitle: null,
    status: "pending",
    missing: ["缺少理论引用", "缺少验证入口"],
    size: null,
    lineCount: 3,
    error: null,
    ...overrides,
  };
}

function emptyIndex(overrides = {}) {
  return {
    modules: [],
    unregistered: [],
    unregisteredTotal: 0,
    truncatedFiles: 0,
    notices: [],
    counts: {
      modules: 0,
      linked: 0,
      partial: 0,
      pending: 0,
      unreadable: 0,
      unregistered: 0,
    },
    ...overrides,
  };
}

test("renders the real module, its interfaces, and resolved evidence entries", async () => {
  const html = await render(
    { loading: false, error: null, index: realIndex },
    "code/ddpm.py",
  );
  assert.match(html, /算法模块/);
  assert.match(html, /ddpm/);
  assert.match(html, /已关联/);
  assert.match(html, /train_ddpm/);
  assert.match(html, /sample_ddpm/);
  assert.match(html, /theory\/ddpm\.md#training-objective/);
  assert.match(html, /code\/tests\/test_ddpm\.py::test_training_loss_is_finite/);
  assert.match(html, /测试函数位于第 40 行/);
  assert.match(html, /证据边界/);
  assert.match(html, /未标注/);
  assert.match(html, /project\.yaml 0\.1 不包含领域字段/);
  assert.doesNotMatch(html, /测试通过|验证通过|性能数据/);
});

test("renders an actionable pending state without fake results", async () => {
  const pending = emptyIndex({
    modules: [module()],
    counts: {
      modules: 1,
      linked: 0,
      partial: 0,
      pending: 1,
      unreadable: 0,
      unregistered: 0,
    },
  });
  const html = await render(
    { loading: false, error: null, index: pending },
    "code/example.py",
  );
  assert.match(html, /待补充/);
  assert.match(html, /缺少理论引用/);
  assert.match(html, /缺少验证入口/);
  assert.match(html, /Theory: theory/);
  assert.match(html, /Validation: code\/tests/);
  assert.doesNotMatch(html, /is-linked status-chip/);
});

test("renders empty, loading, and error states", async () => {
  const empty = await render(
    { loading: false, error: null, index: emptyIndex() },
    null,
  );
  assert.match(empty, /code\/ 中还没有可索引的 Python 实现文件/);

  const loading = await render(
    { loading: true, error: null, index: null },
    null,
  );
  assert.match(loading, /正在索引/);

  const failed = await render(
    { loading: false, error: "索引失败", index: null },
    null,
  );
  assert.match(failed, /索引失败/);
  assert.match(failed, /重新索引/);
});

test("lists unregistered files without presenting them as modules", async () => {
  const index = emptyIndex({
    modules: [module()],
    unregistered: [
      {
        path: "code/README.md",
        reason: "非 Python 实现文件，尚未登记为算法模块",
        size: 10,
      },
    ],
    unregisteredTotal: 1,
    counts: {
      modules: 1,
      linked: 0,
      partial: 0,
      pending: 1,
      unreadable: 0,
      unregistered: 1,
    },
  });
  const html = await render(
    { loading: false, error: null, index },
    "code/example.py",
  );
  assert.match(html, /未登记文件 1/);
  assert.match(html, /code\/README\.md/);
  assert.match(html, /尚未登记为算法模块/);
});

test("reports the reference cap once", async () => {
  const index = emptyIndex({
    notices: ["共 9968 条引用超出索引上限，已忽略（每个接口最多 32 条，每个模块最多 32 条）。"],
  });
  const html = await render(
    { loading: false, error: null, index },
    null,
  );
  assert.match(html, /9968 条引用超出索引上限/);
  assert.equal(html.match(/超出索引上限/g)?.length, 1);
});

test("escapes untrusted docstrings", async () => {
  const index = emptyIndex({
    modules: [
      module({
        summary: '<script>alert("x")</script>',
      }),
    ],
    counts: {
      modules: 1,
      linked: 0,
      partial: 0,
      pending: 1,
      unreadable: 0,
      unregistered: 0,
    },
  });
  const html = await render(
    { loading: false, error: null, index },
    "code/example.py",
  );
  assert.doesNotMatch(html, /<script>alert/);
  assert.match(html, /&lt;script&gt;/);
});
