import test from "node:test";
import assert from "node:assert/strict";
import {
  MAX_OUTPUT_HEIGHT,
  MAX_OUTPUT_LOGS,
  MIN_OUTPUT_HEIGHT,
  clampOutputHeight,
  createOutputStore,
  formatLogTime,
  getOutputStore,
  resetOutputStoreRegistry,
} from "../src/composables/useOutput.ts";
import type { OutputStorage } from "../src/composables/useOutput.ts";

function memoryStorage(): OutputStorage & { data: Map<string, string> } {
  const data = new Map<string, string>();
  return {
    data,
    getItem: (key) => data.get(key) ?? null,
    setItem: (key, value) => {
      data.set(key, value);
    },
  };
}

function makeStore(storage: OutputStorage | null = null, now = () => 1000) {
  return createOutputStore("C:/projects/demo", "Demo project", {
    storage,
    now,
  });
}

test("collapsed, height, and tab preferences persist per project", () => {
  const storage = memoryStorage();
  const store = makeStore(storage);
  assert.equal(store.state.collapsed, true);
  assert.equal(store.state.tab, "output");

  store.toggleCollapsed();
  store.setHeight(320);
  store.setTab("artifacts");
  store.saveUiState();

  const restored = makeStore(storage);
  assert.equal(restored.state.collapsed, false);
  assert.equal(restored.state.height, 320);
  assert.equal(restored.state.tab, "artifacts");

  const other = createOutputStore("C:/projects/other", "Other", { storage });
  assert.equal(other.state.collapsed, true);
  assert.equal(other.state.height, 180);

  storage.setItem("heron.output.v1:C:/projects/demo", "{not json");
  const broken = makeStore(storage);
  assert.equal(broken.state.collapsed, true);
  assert.equal(broken.state.tab, "output");
});

test("height clamps to supported bounds", () => {
  assert.equal(clampOutputHeight(Number.NaN), 180);
  assert.equal(clampOutputHeight(10), MIN_OUTPUT_HEIGHT);
  assert.equal(clampOutputHeight(10000), MAX_OUTPUT_HEIGHT);
  assert.equal(clampOutputHeight(241.6), 242);
});

test("Windows path casing and separators reach one output store", () => {
  resetOutputStoreRegistry();
  const upper = getOutputStore("C:\\Work\\Demo", "Demo");
  const lower = getOutputStore("c:/work/demo", "Demo");
  assert.equal(lower, upper);

  // POSIX paths stay case-sensitive: two spellings are different projects.
  const posixUpper = getOutputStore("/Work/Demo", "Demo");
  const posixLower = getOutputStore("/work/demo", "Demo");
  assert.notEqual(posixUpper, posixLower);
  resetOutputStoreRegistry();
});

test("stdout and stderr chunks keep line boundaries, level, source, and time", () => {
  const store = makeStore();
  store.beginRun({ id: "run-a", startedAt: 900 });
  store.appendStream("stdout", "epoch 0\nloss 2.0\n");
  store.appendStream("stdout", "partial");
  store.flushNow();

  assert.deepEqual(
    store.state.logs.map((entry) => [entry.text, entry.level, entry.source]),
    [
      ["epoch 0", "info", "stdout"],
      ["loss 2.0", "info", "stdout"],
    ],
  );
  assert.equal(store.state.logs[0]?.time, 1000);

  store.appendStream("stderr", "undefined variable\n");
  store.flushNow();
  const last = store.state.logs.at(-1);
  assert.equal(last?.text, "undefined variable");
  assert.equal(last?.level, "error");
  assert.equal(last?.source, "stderr");
});

test("a failed run exposes exit code, real error, and problems", () => {
  const store = makeStore();
  assert.equal(store.executionLabel.value, "未检测");
  assert.equal(store.headerStatus.value, "未接入");
  assert.equal(store.statusTone.value, "idle");

  store.beginRun({ id: "run-failed", startedAt: 500 });
  store.setRunStatus("running");
  store.appendStream("stdout", "start\n");
  store.appendStream("stderr", "Traceback: boom\n");
  store.appendStream("stdout", "tail without newline");
  store.finishRun({
    status: "failed",
    exitCode: 2,
    error: "进程以退出码 2 结束",
    finishedAt: 2500,
  });

  assert.equal(store.state.run?.status, "failed");
  assert.equal(store.state.run?.exitCode, 2);
  assert.equal(store.state.run?.error, "进程以退出码 2 结束");
  assert.equal(store.state.run?.finishedAt, 2500);
  assert.equal(store.executionLabel.value, "失败 · 退出 2");
  assert.equal(store.headerStatus.value, "失败");
  assert.equal(store.statusTone.value, "error");
  assert.ok(
    store.state.logs.some((entry) => entry.text === "tail without newline"),
  );
  assert.ok(
    store.state.logs.some(
      (entry) => entry.source === "执行器" && entry.level === "error",
    ),
  );
  assert.ok(
    store.problems.value.some((entry) => entry.text === "Traceback: boom"),
  );

  store.setExecutor("unavailable");
  assert.equal(store.executionLabel.value, "失败 · 退出 2");
});

test("long output keeps the newest entries and reports dropped lines", () => {
  const store = makeStore();
  store.beginRun({ id: "run-long" });
  const total = MAX_OUTPUT_LOGS + 25;
  const text = Array.from({ length: total }, (_, index) => `line ${index + 1}`).join(
    "\n",
  );
  store.appendStream("stdout", `${text}\n`);
  store.flushNow();

  assert.equal(store.state.logs.length, MAX_OUTPUT_LOGS);
  assert.equal(store.state.droppedLogs, 25);
  assert.equal(store.state.logs[0]?.text, "line 26");
  assert.equal(store.state.logs[0]?.seq, 26);
  assert.equal(store.state.logs.at(-1)?.text, `line ${total}`);

  const huge = makeStore();
  huge.beginRun({ id: "run-huge" });
  const hugeTotal = MAX_OUTPUT_LOGS * 4;
  huge.appendStream(
    "stdout",
    `${Array.from({ length: hugeTotal }, (_, index) => `huge ${index + 1}`).join("\n")}\n`,
  );
  huge.flushNow();
  assert.equal(huge.state.logs.length, MAX_OUTPUT_LOGS);
  assert.equal(huge.state.droppedLogs, hugeTotal - MAX_OUTPUT_LOGS);
  assert.equal(
    huge.state.logs[0]?.text,
    `huge ${hugeTotal - MAX_OUTPUT_LOGS + 1}`,
  );
});

test("artifacts retain their run id and project, and clear separation", () => {
  const store = makeStore();
  store.beginRun({ id: "run-artifacts" });
  store.setArtifacts([
    {
      name: "samples.npz",
      path: "artifacts/samples.npz",
      size: 2048,
      sha256: "a".repeat(64),
    },
    {
      name: "loss.png",
      path: "artifacts/loss.png",
      size: null,
      sha256: null,
      runId: "run-other",
      projectRoot: "C:/projects/other",
    },
  ]);

  assert.equal(store.state.artifacts.length, 2);
  assert.deepEqual(
    {
      runId: store.state.artifacts[0]?.runId,
      projectRoot: store.state.artifacts[0]?.projectRoot,
    },
    { runId: "run-artifacts", projectRoot: "C:/projects/demo" },
  );
  assert.equal(store.state.artifacts[1]?.runId, "run-other");
  assert.equal(store.state.artifacts[1]?.projectRoot, "C:/projects/other");

  store.appendStream("stdout", "one line\n");
  store.flushNow();
  store.clear();
  assert.equal(store.state.logs.length, 0);
  assert.equal(store.state.artifacts.length, 2);
  assert.equal(store.state.run?.id, "run-artifacts");

  store.beginRun({ id: "run-next" });
  assert.equal(store.state.artifacts.length, 0);
  assert.equal(store.state.logs.length, 0);
  assert.equal(store.state.run?.status, "queued");
});

test("executor readiness changes only the panel status, not the status bar guess", () => {
  const store = makeStore();
  store.setExecutor("ready");
  assert.equal(store.headerStatus.value, "就绪");
  assert.equal(store.executionLabel.value, "未检测");
  assert.equal(store.statusTone.value, "idle");

  store.setExecutor("unavailable", "没有执行器");
  assert.equal(store.headerStatus.value, "未接入");
  assert.equal(store.state.executor.detail, "没有执行器");
});

test("registry returns one store per project and keeps runs isolated", () => {
  resetOutputStoreRegistry();
  const first = getOutputStore("C:\\projects\\a", "Project A");
  const again = getOutputStore("C:/projects/a");
  const second = getOutputStore("C:/projects/b", "Project B");

  assert.equal(first, again);
  assert.notEqual(first, second);

  first.beginRun({ id: "run-a" });
  first.appendSystem("only in A");
  first.flushNow();

  assert.equal(first.state.run?.id, "run-a");
  assert.equal(second.state.run, null);
  assert.equal(second.state.logs.length, 0);
  assert.equal(first.state.projectName, "Project A");
  assert.equal(second.state.projectName, "Project B");
});

test("toText includes time, level, source, and message for copying", () => {
  const store = makeStore();
  store.beginRun({ id: "run-copy" });
  store.append({ level: "warn", source: "执行器", text: "disk low", time: 0 });
  store.flushNow();

  const text = store.toText();
  assert.match(formatLogTime(0), /^\d{2}:\d{2}:\d{2}\.\d{3}$/);
  assert.ok(text.includes("WARN 执行器: disk low"));
  assert.ok(text.startsWith("["));
});
