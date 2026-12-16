import { test } from "node:test";
import assert from "node:assert/strict";
import { nextTick, reactive, watch } from "vue";
import type { WorkspaceApi } from "../src/composables/useWorkspace.ts";
import { useExperiments } from "../src/composables/useExperiments.ts";
import {
  experimentFeed,
  resetExperimentFeed,
} from "../src/composables/experimentFeed.ts";
import {
  applyExperimentFeed,
  createExperimentFeedCursor,
} from "../src/composables/experimentFeedBridge.ts";
import { createOutputStore } from "../src/composables/useOutput.ts";
import {
  createUnavailableProjectRunAdapter,
  type ExperimentArtifact,
  type ExperimentRun,
  type ProjectRunAdapter,
  type ProjectRunConfig,
} from "../src/lib/projectRun.ts";
import { toExperimentParameter } from "../src/lib/experimentParameters.ts";
import type { ParameterView_Serialize } from "../src/lib/bindings.ts";

function parameter(
  name: string,
  kind: string,
  overrides: Partial<ParameterView_Serialize> = {},
): ParameterView_Serialize {
  return {
    name,
    kind,
    required: false,
    unit: null,
    default: null,
    minimum: null,
    maximum: null,
    exclusive_minimum: null,
    exclusive_maximum: null,
    options: [],
    ...overrides,
  };
}

function config(name: string): ProjectRunConfig {
  return {
    experimentId: "demo",
    experimentName: name,
    runnerKind: "python",
    entry: "experiments/run_demo.py",
    timeoutSeconds: 600,
    parameters: [
      toExperimentParameter(
        parameter("samples", "integer", {
          required: true,
          default: "800",
          minimum: 1,
          maximum: 5000,
        }),
      ),
      toExperimentParameter(
        parameter("enabled", "boolean", { default: "true" }),
      ),
    ],
    outputs: [{ name: "samples", format: "png" }],
  };
}

function run(status: ExperimentRun["status"], id = "run-1"): ExperimentRun {
  return {
    id,
    status,
    validationStatus: status === "succeeded" ? "passed" : "not_run",
    parametersJson: "{\"samples\":800}",
    environmentJson: "{\"os\":\"windows\"}",
    runDir: `C:/data/runs/${id}`,
    revision: "abcdef0123456789",
    revisionKind: "content_hash",
    dirty: false,
    exitCode: status === "succeeded" ? 0 : null,
    error: status === "failed" ? "runner failed" : null,
    createdAt: 1,
    startedAt: 2,
    finishedAt: status === "succeeded" ? 4 : null,
  };
}

const ARTIFACT: ExperimentArtifact = {
  name: "samples.png",
  path: "artifacts/samples.png",
  size: 1024,
  sha256: "b".repeat(64),
};

function fakeAdapter(overrides: Partial<ProjectRunAdapter> = {}): ProjectRunAdapter {
  return {
    kind: "tauri",
    missing: [],
    reason: null,
    getConfig: async () => config("demo"),
    selectInput: async () => null,
    startRun: async () => run("queued"),
    getRun: async () => run("succeeded"),
    listRuns: async () => [],
    cancelRun: async () => undefined,
    getEvents: async (_runId, from) => [
      { seq: 0, ts: 2, type: "progress", progress: 1, message: "done" },
    ].filter((event) => event.seq >= from),
    listArtifacts: async () => [ARTIFACT],
    getMetrics: async () => [{ name: "loss", value: "0.1" }],
    readLog: async (_runId, stream) => `${stream} log`,
    readArtifact: async () => "data:image/png;base64,AAAA",
    exportArtifact: async () => "C:/exports/samples.png",
    ...overrides,
  };
}

function fakeWorkspace(root: string | null): WorkspaceApi {
  const state = reactive({
    project: root ? { root } : null,
  });
  return { state } as unknown as WorkspaceApi;
}

const delay = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

async function settle(): Promise<void> {
  await delay(0);
  await nextTick();
  await delay(0);
}

async function waitFor(
  predicate: () => boolean,
  timeoutMs = 1000,
): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (!predicate()) {
    if (Date.now() > deadline) {
      throw new Error("condition was not reached before the timeout");
    }
    await delay(5);
  }
}

test("unavailable interface keeps the page disabled with the real blocker", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const adapter = createUnavailableProjectRunAdapter(["startProjectRun"]);
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });

  api.start();
  await settle();

  assert.equal(api.state.configState, "unavailable");
  assert.equal(api.canRun.value, false);
  assert.match(api.runDisabledReason.value ?? "", /插件运行协议/);
  assert.equal(experimentFeed.status, "unavailable");

  await api.submit();
  assert.match(api.state.error ?? "", /插件运行协议/);
  assert.equal(api.state.runs.length, 0);
  api.dispose();
});

test("a missing project config blocks the run with a precise reason", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const adapter = fakeAdapter({ getConfig: async () => null });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });

  api.start();
  await settle();

  assert.equal(api.state.configState, "missing");
  assert.equal(api.canRun.value, false);
  assert.match(api.runDisabledReason.value ?? "", /没有注册运行配置/);
  assert.equal(api.parameters.value.length, 0);
  assert.equal(experimentFeed.status, "idle");
  api.dispose();
});

test("valid parameters submit once and real run details reach the UI and feed", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  let resolveStart: (value: ExperimentRun) => void = () => undefined;
  const pending = new Promise<ExperimentRun>((resolve) => {
    resolveStart = resolve;
  });
  let startCalls = 0;
  let finished = false;
  const adapter = fakeAdapter({
    startRun: ({ onEvent }) => {
      startCalls += 1;
      onEvent({ seq: 0, ts: 1, type: "progress", progress: 0, message: null });
      return pending;
    },
    getRun: async () => run(finished ? "succeeded" : "queued"),
    getEvents: async () => [
      { seq: 1, ts: 2, type: "progress", progress: 1, message: "done" },
    ],
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });

  api.start();
  await settle();

  assert.equal(api.state.configState, "ready");
  assert.equal(api.state.draft.samples, "800");
  assert.equal(api.state.draft.enabled, true);
  assert.equal(api.canRun.value, true);

  api.updateDraft("samples", "0");
  assert.equal(api.canRun.value, false);
  await api.submit();
  assert.match(api.state.error ?? "", /参数校验/);
  assert.equal(startCalls, 0);

  api.updateDraft("samples", "2000");
  assert.equal(api.canRun.value, true);

  const first = api.submit();
  const second = api.submit();
  await second;
  assert.match(api.state.error ?? "", /请勿重复提交/);
  assert.equal(startCalls, 1);

  resolveStart(run("queued"));
  await first;
  await settle();

  assert.equal(api.state.run?.id, "run-1");
  assert.equal(api.state.runs.length, 1);
  assert.equal(api.activeRun.value, true);
  assert.equal(api.canRun.value, false);
  assert.equal(experimentFeed.status, "queued");

  finished = true;
  await waitFor(
    () => api.state.run?.status === "succeeded" && api.state.artifacts.length > 0,
  );

  assert.equal(api.state.run?.validationStatus, "passed");
  assert.equal(api.state.artifacts[0].name, "samples.png");
  assert.equal(api.state.metrics[0].name, "loss");
  assert.equal(api.state.stdout, "stdout log");
  assert.equal(api.state.stderr, "stderr log");
  assert.deepEqual(api.state.events.map((event) => event.seq), [0, 1]);
  assert.equal(experimentFeed.status, "succeeded");
  assert.equal(experimentFeed.artifacts.length, 1);

  await api.previewArtifact(ARTIFACT);
  assert.equal(api.state.preview?.name, "samples.png");
  assert.match(api.state.preview?.dataUrl ?? "", /^data:image\/png/);

  await api.exportArtifact(ARTIFACT);
  assert.equal(api.state.exportedPath, "C:/exports/samples.png");
  api.dispose();
});

test("a failed run keeps failure facts and allows a retry", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const adapter = fakeAdapter({
    startRun: async () => run("failed"),
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });

  api.start();
  await settle();
  await api.submit();
  await settle();

  assert.equal(api.state.run?.status, "failed");
  assert.equal(api.state.run?.validationStatus, "not_run");
  assert.equal(api.state.run?.error, "runner failed");
  assert.equal(api.activeRun.value, false);
  assert.equal(api.canRun.value, true);
  assert.equal(experimentFeed.status, "failed");
  api.dispose();
});

test("cancel calls the real backend and settles on a canceled status", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  let canceled = false;
  let cancelCalls = 0;
  const adapter = fakeAdapter({
    startRun: async () => run("running"),
    cancelRun: async () => {
      cancelCalls += 1;
      canceled = true;
    },
    getRun: async () => run(canceled ? "canceled" : "running"),
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });

  api.start();
  await settle();
  await api.submit();
  await settle();

  assert.equal(api.state.run?.status, "running");
  assert.equal(api.activeRun.value, true);

  await api.cancel();
  assert.equal(cancelCalls, 1);

  await waitFor(() => api.state.run?.status === "canceled");
  assert.equal(api.activeRun.value, false);
  assert.equal(experimentFeed.status, "canceled");
  api.dispose();
});

test("switching projects clears runs, drafts and the info tab", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  let activeProject = "A";
  const adapter = fakeAdapter({
    getConfig: async () => config(activeProject),
    listRuns: async () => (activeProject === "A" ? [run("succeeded")] : []),
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });

  api.start();
  await settle();

  assert.equal(api.state.projectRoot, "C:/project-a");
  assert.equal(api.state.config?.experimentName, "A");
  assert.equal(api.state.runs.length, 1);
  assert.equal(api.state.run?.id, "run-1");

  api.setTab("README.md");
  assert.equal(api.state.tab, "README.md");

  activeProject = "B";
  (workspace.state as { project: { root: string } | null }).project = {
    root: "C:/project-b",
  };
  await nextTick();
  await settle();

  assert.equal(api.state.projectRoot, "C:/project-b");
  assert.equal(api.state.tab, "run");
  assert.equal(api.state.config?.experimentName, "B");
  assert.equal(api.state.runs.length, 0);
  assert.equal(api.state.run, null);
  assert.equal(api.state.draft.samples, "800");
  assert.equal(experimentFeed.projectRoot, "C:/project-b");
  api.dispose();
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

test("a slow preview cannot replace a newer one after switching away and back", async () => {
  const slow = deferred<string>();
  let reads = 0;
  const api = useExperiments(fakeWorkspace("C:/project-a"), fakeAdapter({
    readArtifact: () => ++reads === 1 ? slow.promise : Promise.resolve("new image"),
  }));
  const first = run("succeeded", "A");
  await api.selectRun(first);
  const pending = api.previewArtifact(ARTIFACT);
  await api.selectRun(run("succeeded", "B"));
  assert.equal(api.state.previewLoading, false);
  await api.selectRun(first);
  await api.previewArtifact(ARTIFACT);
  slow.resolve("old image");
  await pending;
  assert.equal(api.state.preview?.dataUrl, "new image");
  api.dispose();
});

test("discarded reads cannot show errors, stop another preview or reopen a closed image", async () => {
  const first = deferred<string>();
  const second = deferred<string>();
  const queue = [first, second];
  const api = useExperiments(fakeWorkspace("C:/project-a"), fakeAdapter({
    readArtifact: () => queue.shift()!.promise,
  }));
  await api.selectRun(run("succeeded", "A"));
  const old = api.previewArtifact(ARTIFACT);
  const latest = api.previewArtifact({ ...ARTIFACT, name: "another.png" });
  first.reject(new Error("previous read failed"));
  await old;
  assert.equal(api.state.error, null);
  assert.equal(api.state.previewLoading, true);
  api.closePreview();
  second.resolve("late image");
  await latest;
  assert.equal(api.state.preview, null);
  assert.equal(api.state.previewLoading, false);
  api.dispose();
});

test("routes live events by run id and keeps historical detail buffers isolated", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const runA = run("running", "A");
  const runB = run("succeeded", "B");
  let emitA: ((event: { seq: number; ts: number | null; type: string; progress: number | null; message: string | null }) => void) | null = null;
  const start = deferred<ExperimentRun>();
  let bDetails = false;
  const pendingB = deferred<Array<{ seq: number; ts: number; type: string; progress: number | null; message: string | null }>>();
  const adapter = fakeAdapter({
    listRuns: async () => [runB],
    startRun: ({ onEvent }) => {
      emitA = onEvent;
      return start.promise;
    },
    getEvents: async (runId) => {
      if (runId === "B" && bDetails) return pendingB.promise;
      if (runId === "B") return [{ seq: 0, ts: 1, type: "progress", progress: 1, message: "B-detail" }];
      return [];
    },
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 10000 });
  api.start();
  await settle();

  const submitting = api.submit();
  await settle();
  emitA?.({ seq: 0, ts: 1, type: "progress", progress: 0.1, message: "A-before-B" });
  start.resolve(runA);
  await submitting;
  await settle();
  assert.deepEqual(api.state.events.map((event) => event.message), ["A-before-B"]);

  bDetails = true;
  const selectingB = api.selectRun(runB);
  await settle();
  emitA?.({ seq: 1, ts: 2, type: "progress", progress: 0.2, message: "A-while-B-pending" });
  pendingB.resolve([{ seq: 0, ts: 3, type: "progress", progress: 1, message: "B-detail" }]);
  await selectingB;
  await settle();

  assert.equal(api.state.run?.id, "B");
  assert.deepEqual(api.state.events.map((event) => event.message), ["B-detail"]);

  emitA?.({ seq: 2, ts: 4, type: "progress", progress: 0.3, message: "A-while-B-shown" });
  assert.deepEqual(api.state.events.map((event) => event.message), ["B-detail"]);
  assert.equal(experimentFeed.events.some((event) => event.message?.startsWith("A-")), false);

  bDetails = false;
  await api.selectRun(runA);
  await settle();
  assert.equal(api.state.run?.id, "A");
  assert.deepEqual(
    api.state.events.map((event) => event.message),
    ["A-before-B", "A-while-B-pending", "A-while-B-shown"],
  );
  api.dispose();
});

test("shows loading before details settle and distinguishes empty results", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const events = deferred<[]>();
  const adapter = fakeAdapter({
    listRuns: async () => [run("succeeded")],
    getEvents: () => events.promise,
    listArtifacts: async () => [],
    getMetrics: async () => [],
    readLog: async () => "",
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 10000 });
  api.start();
  await settle();
  await settle();
  assert.equal(api.state.detailLoading, true);
  assert.equal(api.state.events.length, 0);
  events.resolve([]);
  await settle();
  await settle();
  assert.equal(api.state.detailLoading, false);
  assert.equal(api.state.detailErrors.events, null);
  assert.deepEqual(api.state.events, []);
  api.dispose();
});

test("each detail resource failure is isolated and leaves other sections usable", async () => {
  const resources = ["events", "artifacts", "metrics", "stdout", "stderr"] as const;
  for (const resource of resources) {
    const workspace = fakeWorkspace(`C:/project-${resource}`);
    const adapter = fakeAdapter({
      listRuns: async () => [run("succeeded")],
      getEvents: resource === "events" ? async () => { throw new Error("events unavailable"); } : async () => [{ seq: 0, ts: 1, type: "progress", progress: 1, message: "event-ok" }],
      listArtifacts: resource === "artifacts" ? async () => { throw new Error("artifacts unavailable"); } : async () => [ARTIFACT],
      getMetrics: resource === "metrics" ? async () => { throw new Error("metrics unavailable"); } : async () => [{ name: "loss", value: "0.1" }],
      readLog: resource === "stdout" || resource === "stderr"
        ? async (_runId, stream) => {
            if (stream === resource) throw new Error(`${resource} unavailable`);
            return `${stream} ok`;
          }
        : async (_runId, stream) => `${stream} ok`,
    });
    const api = useExperiments(workspace, adapter, { pollIntervalMs: 10000 });
    api.start();
    await settle();
    await settle();
    assert.equal(api.state.detailLoading, false, resource);
    assert.match(api.state.detailErrors[resource] ?? "", /unavailable/, resource);
    const others = resources.filter((item) => item !== resource);
    for (const other of others) assert.equal(api.state.detailErrors[other], null, `${resource}/${other}`);
    if (resource !== "events") assert.equal(api.state.events.length, 1, resource);
    if (resource !== "artifacts") assert.equal(api.state.artifacts.length, 1, resource);
    if (resource !== "metrics") assert.equal(api.state.metrics.length, 1, resource);
    if (resource === "stdout") {
      assert.equal(experimentFeed.stdoutError, "stdout unavailable");
      assert.equal(experimentFeed.stderr, "stderr ok");
    } else if (resource === "stderr") {
      assert.equal(experimentFeed.stderrError, "stderr unavailable");
      assert.equal(experimentFeed.stdout, "stdout ok");
    }
    api.dispose();
  }
});

test("retries the selected historical run in place without restarting or resetting drafts", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const latest = run("succeeded", "latest");
  const historical = run("succeeded", "historical");
  let eventsFail = true;
  let startCalls = 0;
  let historicalEventReads = 0;
  const retryEvents = deferred<Array<{ seq: number; ts: number; type: string; progress: number | null; message: string | null }>>();
  const adapter = fakeAdapter({
    listRuns: async () => [latest, historical],
    startRun: async () => { startCalls += 1; return run("running", "new"); },
    getEvents: async (runId) => {
      if (runId !== "historical") return [];
      historicalEventReads += 1;
      if (eventsFail) return retryEvents.promise;
      return [{ seq: 0, ts: 1, type: "progress", progress: 1, message: "retried" }];
    },
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 10000 });
  api.start();
  await settle();
  api.updateDraft("samples", "2000");
  const draftBefore = { ...api.state.draft };

  const selecting = api.selectRun(historical);
  await settle();
  assert.equal(api.state.detailLoading, true);
  eventsFail = false;
  retryEvents.reject(new Error("first read failed"));
  await selecting;
  assert.match(api.state.detailErrors.events ?? "", /first read failed/);
  assert.equal(historicalEventReads, 1);

  const retry = api.retryDetails();
  const duplicate = api.retryDetails();
  await settle();
  await retry;
  await duplicate;
  assert.equal(historicalEventReads, 2, "the duplicate retry starts no second read");
  assert.equal(api.state.run?.id, "historical");
  assert.deepEqual(api.state.draft, draftBefore);
  assert.equal(startCalls, 0);
  assert.equal(api.state.detailErrors.events, null);
  assert.deepEqual(api.state.events.map((event) => event.message), ["retried"]);
  api.dispose();
});

test("ignores stale detail responses after switching run", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const latest = run("succeeded", "latest");
  const historical = run("succeeded", "historical");
  const slow = deferred<Array<{ seq: number; ts: number; type: string; progress: number | null; message: string | null }>>();
  const adapter = fakeAdapter({
    listRuns: async () => [latest, historical],
    getEvents: (runId) => runId === "historical"
      ? slow.promise
      : Promise.resolve([{ seq: 0, ts: 1, type: "progress", progress: 1, message: "latest-event" }]),
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 10000 });
  api.start();
  await settle();

  const selectingHistorical = api.selectRun(historical);
  await settle();
  const selectingLatest = api.selectRun(latest);
  await settle();
  slow.resolve([{ seq: 0, ts: 2, type: "progress", progress: 1, message: "stale-historical" }]);
  await selectingHistorical;
  await selectingLatest;
  await settle();

  assert.equal(api.state.run?.id, "latest");
  assert.deepEqual(api.state.events.map((event) => event.message), ["latest-event"]);
  api.dispose();
});

test("prunes a completed selected run only after its stored snapshot loads", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const runA = run("running", "A");
  const runB = run("succeeded", "B");
  let emitA: ((event: { seq: number; ts: number | null; type: string; progress: number | null; message: string | null }) => void) | null = null;
  let completed = false;
  let aEvents = [
    { seq: 0, ts: 1, type: "progress" as const, progress: 0.2, message: "stored-A" },
    { seq: 4, ts: 2, type: "progress" as const, progress: 0.4, message: "live-only-A" },
  ];
  const start = deferred<ExperimentRun>();
  const adapter = fakeAdapter({
    listRuns: async () => [runB],
    startRun: ({ onEvent }) => { emitA = onEvent; return start.promise; },
    getRun: async () => run(completed ? "succeeded" : "running", "A"),
    getEvents: async (runId, from) => runId === "A" ? aEvents.filter((event) => event.seq >= from) : [],
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });
  api.start();
  await settle();
  const submitting = api.submit();
  await settle();
  emitA?.({ seq: 4, ts: 2, type: "progress", progress: 0.4, message: "live-only-A" });
  start.resolve(runA);
  await submitting;
  completed = true;
  await waitFor(() => api.state.run?.id === "A" && api.state.run.status === "succeeded" && !api.state.detailLoading);
  assert.deepEqual(api.state.events.map((event) => event.message), ["stored-A", "live-only-A"]);

  await api.selectRun(runB);
  aEvents = [];
  await api.selectRun(runA);
  assert.deepEqual(api.state.events, []);
  api.dispose();
});

test("publishes the merged event list so a retry keeps buffered live events in the feed", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const runA = run("running", "A");
  const runB = run("succeeded", "B");
  let emitA: ((event: { seq: number; ts: number | null; type: string; progress: number | null; message: string | null }) => void) | null = null;
  const start = deferred<ExperimentRun>();
  const adapter = fakeAdapter({
    listRuns: async () => [runB],
    startRun: ({ onEvent }) => { emitA = onEvent; return start.promise; },
    getEvents: async (runId) => runId === "A" ? [] : [],
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 10000 });
  api.start();
  await settle();
  const submitting = api.submit();
  await settle();
  start.resolve(runA);
  await submitting;
  emitA?.({ seq: 1, ts: 1, type: "progress", progress: 0.2, message: "live-before-B" });
  await api.selectRun(runB);
  emitA?.({ seq: 2, ts: 2, type: "progress", progress: 0.4, message: "live-while-B" });
  await api.selectRun(runA);
  assert.deepEqual(api.state.events.map((event) => event.message), ["live-before-B", "live-while-B"]);
  await api.retryDetails();
  assert.deepEqual(
    experimentFeed.events.map((event) => event.message),
    ["live-before-B", "live-while-B"],
  );
  api.dispose();
});


test("prunes an unselected terminal run only after its stored snapshot loads", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const runA = run("running", "A");
  const runB = run("succeeded", "B");
  let emitA: ((event: { seq: number; ts: number | null; type: string; progress: number | null; message: string | null }) => void) | null = null;
  let completed = false;
  let aEvents = [
    { seq: 0, ts: 1, type: "progress" as const, progress: 0, message: "start-A" },
    { seq: 1, ts: 3, type: "progress" as const, progress: 1, message: "complete-A" },
  ];
  const start = deferred<ExperimentRun>();
  const adapter = fakeAdapter({
    listRuns: async () => [runB],
    startRun: ({ onEvent }) => { emitA = onEvent; return start.promise; },
    getRun: async () => run(completed ? "succeeded" : "running", "A"),
    getEvents: async (runId, from) => runId === "A" ? aEvents.filter((event) => event.seq >= from) : [],
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });
  api.start();
  await settle();
  const submitting = api.submit();
  await settle();
  emitA?.({ seq: 0, ts: 1, type: "progress", progress: 0, message: "start-A" });
  start.resolve(runA);
  await submitting;
  await api.selectRun(runB);
  completed = true;
  await waitFor(() => api.state.runs.find((item) => item.id === "A")?.status === "succeeded");
  await api.selectRun(run("succeeded", "A"));
  assert.deepEqual(
    api.state.events.map((event) => event.seq),
    [0, 1],
  );
  assert.deepEqual(
    api.state.events.map((event) => event.message),
    ["start-A", "complete-A"],
  );
  await api.selectRun(runB);
  aEvents = [];
  await api.selectRun(run("succeeded", "A"));
  assert.deepEqual(api.state.events, []);
  api.dispose();
});

test("keeps the live buffer when the terminal stored-events read fails", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const runA = run("running", "A");
  const runB = run("succeeded", "B");
  let emitA: ((event: { seq: number; ts: number | null; type: string; progress: number | null; message: string | null }) => void) | null = null;
  let completed = false;
  let aEvents = [{ seq: 4, ts: 2, type: "progress" as const, progress: 0.4, message: "live-only-A" }];
  const start = deferred<ExperimentRun>();
  const adapter = fakeAdapter({
    listRuns: async () => [runB],
    startRun: ({ onEvent }) => { emitA = onEvent; return start.promise; },
    getRun: async () => run(completed ? "succeeded" : "running", "A"),
    getEvents: async (runId) => {
      if (runId !== "A") return [];
      if (completed && aEvents[0]?.message === "reject") throw new Error("malformed final line");
      return aEvents;
    },
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });
  api.start();
  await settle();
  const submitting = api.submit();
  await settle();
  emitA?.({ seq: 4, ts: 2, type: "progress", progress: 0.4, message: "live-only-A" });
  start.resolve(runA);
  await submitting;
  await api.selectRun(runB);
  aEvents = [{ seq: 99, ts: 9, type: "progress", progress: 1, message: "reject" }];
  completed = true;
  await waitFor(() => api.state.runs.find((item) => item.id === "A")?.status === "succeeded");
  await delay(20);
  aEvents = [];
  await api.selectRun(run("succeeded", "A"));
  assert.deepEqual(api.state.events.map((event) => event.message), ["live-only-A"]);

  aEvents = [{ seq: 4, ts: 2, type: "progress", progress: 0.4, message: "live-only-A" }];
  await api.retryDetails();
  assert.deepEqual(api.state.events.map((event) => event.message), ["live-only-A"]);
  await api.selectRun(runB);
  aEvents = [];
  await api.selectRun(run("succeeded", "A"));
  assert.deepEqual(api.state.events, []);
  api.dispose();
});

test("ignores late live events after a terminal snapshot read", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const runA = run("running", "A");
  const runB = run("succeeded", "B");
  let emitA: ((event: { seq: number; ts: number | null; type: string; progress: number | null; message: string | null }) => void) | null = null;
  let completed = false;
  let aEvents = [{ seq: 0, ts: 1, type: "progress" as const, progress: 1, message: "snapshot-A" }];
  const start = deferred<ExperimentRun>();
  const adapter = fakeAdapter({
    listRuns: async () => [runB],
    startRun: ({ onEvent }) => { emitA = onEvent; return start.promise; },
    getRun: async () => run(completed ? "succeeded" : "running", "A"),
    getEvents: async (runId) => runId === "A" ? aEvents : [],
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });
  api.start();
  await settle();
  const submitting = api.submit();
  await settle();
  start.resolve(runA);
  await submitting;
  completed = true;
  await waitFor(() => api.state.run?.id === "A" && api.state.run.status === "succeeded" && !api.state.detailLoading);
  emitA?.({ seq: 7, ts: 7, type: "progress", progress: 1, message: "late-only" });
  emitA?.({ seq: 0, ts: 1, type: "progress", progress: 1, message: "snapshot-A" });
  assert.deepEqual(api.state.events.map((event) => event.seq), [0, 7]);
  await api.selectRun(runB);
  await api.selectRun(run("succeeded", "A"));
  assert.deepEqual(api.state.events.map((event) => event.seq), [0]);
  assert.equal(api.state.events.filter((event) => event.seq === 0).length, 1);
  api.dispose();
});

test("clears stale feed events and the drawer mirror when the events read fails", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  let fail = false;
  const adapter = fakeAdapter({
    listRuns: async () => [run("succeeded", "A")],
    getEvents: async () => {
      if (fail) throw new Error("events unavailable");
      return [{ seq: 0, ts: 1, type: "progress", progress: 1, message: "visible" }];
    },
    readLog: async (_runId, stream) => (stream === "stdout" ? "stdout line\n" : ""),
  });
  // Mirror the output panel's watch target list so the drawer store sees the
  // same feed transitions the real component applies.
  resetExperimentFeed("C:/project-a", "idle", null);
  const store = createOutputStore("C:/project-a", "Project A", {
    storage: null,
    now: () => 1_000,
  });
  const cursor = createExperimentFeedCursor();
  const stop = watch(
    () => [
      experimentFeed.projectRoot,
      experimentFeed.runId,
      experimentFeed.status,
      experimentFeed.updatedAt,
      experimentFeed.events.length,
      experimentFeed.eventsEpoch,
      experimentFeed.stdout.length,
      experimentFeed.stderr.length,
      experimentFeed.artifacts.length,
      experimentFeed.message,
    ],
    () => applyExperimentFeed(store, experimentFeed, cursor),
    { immediate: true },
  );
  const drawerLogs = () =>
    store.state.logs.map((entry) => [entry.source, entry.text]);

  const api = useExperiments(workspace, adapter, { pollIntervalMs: 10000 });
  api.start();
  await settle();
  store.flushNow();
  assert.deepEqual(experimentFeed.events.map((event) => event.message), ["visible"]);
  assert.deepEqual(drawerLogs(), [
    ["实验 · progress", "visible"],
    ["stdout", "stdout line"],
  ]);

  fail = true;
  await api.retryDetails();
  await settle();
  store.flushNow();
  assert.match(api.state.detailErrors.events ?? "", /unavailable/);
  assert.deepEqual(api.state.events, []);
  assert.deepEqual(experimentFeed.events, []);
  assert.deepEqual(drawerLogs(), [["stdout", "stdout line"]]);

  fail = false;
  await api.retryDetails();
  await settle();
  store.flushNow();
  assert.deepEqual(drawerLogs(), [
    ["stdout", "stdout line"],
    ["实验 · progress", "visible"],
  ]);
  stop();
  api.dispose();
});

test("deterministically proves the buffer is pruned before reselect", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const runA = run("running", "A");
  const runB = run("succeeded", "B");
  let emitA: ((event: { seq: number; ts: number | null; type: string; progress: number | null; message: string | null }) => void) | null = null;
  let completed = false;
  let settled = false;
  let stored = [
    { seq: 0, ts: 1, type: "progress", progress: 0.1, message: "stored-start" },
    { seq: 1, ts: 2, type: "progress", progress: 1, message: "stored-done" },
  ];
  const settleRead = deferred<typeof stored>();
  const start = deferred<ExperimentRun>();
  const adapter = fakeAdapter({
    listRuns: async () => [runB],
    startRun: ({ onEvent }) => { emitA = onEvent; return start.promise; },
    getRun: async () => run(completed ? "succeeded" : "running", "A"),
    getEvents: async (runId, from) => {
      if (runId !== "A") return [];
      const events = completed && !settled
        ? await settleRead.promise
        : stored;
      return events.filter((event) => event.seq >= from);
    },
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });
  api.start();
  await settle();
  const submitting = api.submit();
  await settle();
  start.resolve(runA);
  await submitting;
  emitA?.({ seq: 0, ts: 1, type: "progress", progress: 0.1, message: "live-start" });
  emitA?.({ seq: 1, ts: 2, type: "progress", progress: 1, message: "live-done" });
  completed = true;
  await waitFor(() => api.state.detailLoading);
  settled = true;
  settleRead.resolve(stored);
  await waitFor(() => !api.state.detailLoading);
  assert.deepEqual(api.state.events.map((event) => event.message), ["live-start", "live-done"]);

  await api.selectRun(runB);
  stored = [
    { seq: 0, ts: 3, type: "progress", progress: 0.1, message: "new-start" },
    { seq: 1, ts: 4, type: "progress", progress: 1, message: "new-done" },
  ];
  await api.selectRun(runA);
  assert.deepEqual(api.state.events.map((event) => event.message), ["new-start", "new-done"]);
  assert.equal(api.state.events.some((event) => event.message?.startsWith("live-")), false);
  api.dispose();
});

test("a stale terminal settle does not cancel a newer run poll", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const runB = run("succeeded", "B");
  const aRead = deferred<Array<{ seq: number; ts: number; type: string; progress: number | null; message: string | null }>>();
  let aReadStarted = false;
  let aCompleted = false;
  let cCompleted = false;
  let starts = 0;
  let emitA: ((event: { seq: number; ts: number | null; type: string; progress: number | null; message: string | null }) => void) | null = null;
  const adapter = fakeAdapter({
    listRuns: async () => [runB],
    startRun: async ({ onEvent }) => {
      starts += 1;
      if (starts === 1) emitA = onEvent;
      return run("running", starts === 1 ? "A" : "C");
    },
    getRun: async (runId) => {
      if (runId === "A") return run(aCompleted ? "succeeded" : "running", "A");
      if (runId === "C") return run(cCompleted ? "succeeded" : "running", "C");
      return runB;
    },
    getEvents: async (runId) => {
      if (runId === "A" && aCompleted) {
        aReadStarted = true;
        return aRead.promise;
      }
      return [];
    },
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 300 });
  api.start();
  await settle();
  await api.submit();
  await settle();
  emitA?.({ seq: 0, ts: 1, type: "progress", progress: 0.1, message: "A-start" });
  await api.selectRun(runB);
  aCompleted = true;
  await waitFor(() => aReadStarted, 2000);
  await api.submit();
  cCompleted = true;
  aRead.resolve([{ seq: 0, ts: 1, type: "progress", progress: 0.1, message: "A-start" }]);
  await waitFor(
    () => api.state.runs.find((item) => item.id === "C")?.status === "succeeded",
    2000,
  );
  assert.equal(api.state.runs.find((item) => item.id === "A")?.status, "succeeded");
  api.dispose();
});

test("keeps a live buffer when the terminal read fulfills empty", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const runA = run("running", "A");
  const runB = run("succeeded", "B");
  let emitA: ((event: { seq: number; ts: number | null; type: string; progress: number | null; message: string | null }) => void) | null = null;
  let completed = false;
  const start = deferred<ExperimentRun>();
  const adapter = fakeAdapter({
    listRuns: async () => [runB],
    startRun: ({ onEvent }) => { emitA = onEvent; return start.promise; },
    getRun: async () => run(completed ? "succeeded" : "running", "A"),
    getEvents: async () => [],
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });
  api.start();
  await settle();
  const submitting = api.submit();
  await settle();
  start.resolve(runA);
  await submitting;
  emitA?.({ seq: 0, ts: 1, type: "progress", progress: 0.1, message: "live-start" });
  completed = true;
  await waitFor(() => api.state.run?.id === "A" && api.state.run.status === "succeeded" && !api.state.detailLoading);
  await api.selectRun(runB);
  await api.selectRun(runA);
  assert.deepEqual(api.state.events.map((event) => event.message), ["live-start"]);
  api.dispose();
});

test("keeps a live buffer when the terminal snapshot misses one live sequence", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const runA = run("running", "A");
  const runB = run("succeeded", "B");
  let emitA: ((event: { seq: number; ts: number | null; type: string; progress: number | null; message: string | null }) => void) | null = null;
  let completed = false;
  const stored = [{ seq: 0, ts: 1, type: "progress", progress: 0.1, message: "stored-start" }];
  const start = deferred<ExperimentRun>();
  const adapter = fakeAdapter({
    listRuns: async () => [runB],
    startRun: ({ onEvent }) => { emitA = onEvent; return start.promise; },
    getRun: async () => run(completed ? "succeeded" : "running", "A"),
    getEvents: async (_runId, from) => stored.filter((event) => event.seq >= from),
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });
  api.start();
  await settle();
  const submitting = api.submit();
  await settle();
  start.resolve(runA);
  await submitting;
  emitA?.({ seq: 1, ts: 2, type: "progress", progress: 1, message: "live-one" });
  emitA?.({ seq: 2, ts: 3, type: "progress", progress: 1, message: "live-two" });
  completed = true;
  await waitFor(() => api.state.run?.id === "A" && api.state.run.status === "succeeded" && !api.state.detailLoading);
  await api.selectRun(runB);
  await api.selectRun(runA);
  assert.deepEqual(api.state.events.map((event) => event.seq), [0, 1, 2]);
  assert.equal(api.state.events.find((event) => event.seq === 0)?.message, "stored-start");
  api.dispose();
});

test("a synthetic-only buffer difference still permits pruning", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const runA = run("running", "A");
  const runB = run("succeeded", "B");
  let emitA: ((event: { seq: number; ts: number | null; type: string; progress: number | null; message: string | null; synthetic?: boolean }) => void) | null = null;
  let completed = false;
  const stored = [{ seq: 0, ts: 1, type: "progress", progress: 0.1, message: "stored-start" }];
  const start = deferred<ExperimentRun>();
  const adapter = fakeAdapter({
    listRuns: async () => [runB],
    startRun: ({ onEvent }) => { emitA = onEvent as typeof emitA; return start.promise; },
    getRun: async () => run(completed ? "succeeded" : "running", "A"),
    getEvents: async (_runId, from) => stored.filter((event) => event.seq >= from),
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });
  api.start();
  await settle();
  const submitting = api.submit();
  await settle();
  start.resolve(runA);
  await submitting;
  emitA?.({ seq: 0, ts: 1, type: "progress", progress: 0.1, message: "live-start" });
  emitA?.({ seq: 99, ts: 2, type: "error", progress: null, message: "tail_error_event", synthetic: true });
  completed = true;
  await waitFor(() => api.state.run?.id === "A" && api.state.run.status === "succeeded" && !api.state.detailLoading);
  await api.selectRun(runB);
  await api.selectRun(runA);
  assert.deepEqual(api.state.events.map((event) => event.seq), [0]);
  api.dispose();
});
test("a terminal start loads details before any poll can prune the live buffer", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const detailEvents = deferred<Array<{ seq: number; ts: number; type: string; progress: number | null; message: string | null }>>();
  let eventReads = 0;
  const adapter = fakeAdapter({
    startRun: async ({ onEvent }) => {
      onEvent({ seq: 0, ts: 1, type: "progress", progress: 0, message: "live-start" });
      return run("succeeded", "A");
    },
    getEvents: () => {
      eventReads += 1;
      return detailEvents.promise;
    },
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });
  api.start();
  await settle();
  const submitting = api.submit();
  await delay(30);
  assert.equal(eventReads, 1, "no poll reads the snapshot before the detail merge");
  detailEvents.resolve([
    { seq: 0, ts: 1, type: "progress", progress: 0, message: "stored-start" },
    { seq: 1, ts: 2, type: "progress", progress: 1, message: "stored-done" },
  ]);
  await submitting;
  assert.deepEqual(api.state.events.map((event) => event.seq), [0, 1]);
  assert.equal(api.state.events[0].message, "live-start");
  api.dispose();
});

test("names an unselected run when its status poll fails", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const runB = run("succeeded", "B");
  let failPoll = false;
  const adapter = fakeAdapter({
    listRuns: async () => [runB],
    startRun: async () => run("running", "A"),
    getRun: async (runId) => {
      if (runId === "A" && failPoll) throw new Error("status unavailable");
      return run("running", "A");
    },
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });
  api.start();
  await settle();
  await api.submit();
  await settle();
  await api.selectRun(runB);
  failPoll = true;
  await waitFor(() => (api.state.error ?? "").includes("status unavailable"), 2000);
  assert.match(api.state.error ?? "", /运行 A 状态读取失败/);
  api.dispose();
});

test("keeps an unselected terminal live buffer when the stored read fulfills empty", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const runA = run("running", "A");
  const runB = run("succeeded", "B");
  let emitA: ((event: { seq: number; ts: number | null; type: string; progress: number | null; message: string | null }) => void) | null = null;
  let completed = false;
  const start = deferred<ExperimentRun>();
  const adapter = fakeAdapter({
    listRuns: async () => [runB],
    startRun: ({ onEvent }) => { emitA = onEvent; return start.promise; },
    getRun: async () => run(completed ? "succeeded" : "running", "A"),
    getEvents: async () => [],
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });
  api.start();
  await settle();
  const submitting = api.submit();
  await settle();
  emitA?.({ seq: 0, ts: 1, type: "progress", progress: 0.1, message: "unselected-live-start" });
  start.resolve(runA);
  await submitting;
  await api.selectRun(runB);
  completed = true;
  await waitFor(() => api.state.runs.find((item) => item.id === "A")?.status === "succeeded");
  await api.selectRun(run("succeeded", "A"));
  assert.deepEqual(api.state.events.map((event) => event.message), ["unselected-live-start"]);
  api.dispose();
});

test("run controls follow the active run while a historical run is selected", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const runB = run("succeeded", "B");
  let canceled = false;
  const cancelCalls: string[] = [];
  const adapter = fakeAdapter({
    listRuns: async () => [runB],
    startRun: async () => run("running", "A"),
    getRun: async (runId) => run(runId === "A" && canceled ? "canceled" : "running", runId),
    cancelRun: async (runId) => {
      cancelCalls.push(runId);
      canceled = true;
    },
    getEvents: async (runId) => runId === "B"
      ? [{ seq: 0, ts: 1, type: "progress", progress: 1, message: "B-detail" }]
      : [],
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });
  api.start();
  await settle();
  await api.submit();
  await settle();
  await api.selectRun(runB);
  await settle();

  assert.equal(api.state.run?.id, "B");
  assert.equal(api.runningRun.value?.id, "A");
  assert.equal(api.activeRun.value, true);
  assert.equal(api.canRun.value, false);
  assert.match(api.runDisabledReason.value ?? "", /A/);
  assert.deepEqual(api.state.events.map((event) => event.message), ["B-detail"]);

  await api.cancel();
  assert.deepEqual(cancelCalls, ["A"]);
  await waitFor(() => api.state.runs.find((item) => item.id === "A")?.status === "canceled");
  assert.equal(api.state.run?.id, "B");
  assert.equal(api.runningRun.value, null);
  assert.equal(api.canRun.value, true);
  assert.deepEqual(api.state.events.map((event) => event.message), ["B-detail"]);
  api.dispose();
});

test("a cancel rejection keeps the active run and clears the busy flag", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const runB = run("succeeded", "B");
  const adapter = fakeAdapter({
    listRuns: async () => [runB],
    startRun: async () => run("running", "A"),
    getRun: async (runId) => run("running", runId),
    cancelRun: async () => { throw new Error("cancel denied"); },
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 100 });
  api.start();
  await settle();
  await api.submit();
  await settle();
  await api.selectRun(runB);
  await api.cancel();

  assert.equal(api.state.run?.id, "B");
  assert.equal(api.state.canceling, false);
  assert.match(api.state.error ?? "", /cancel denied/);
  assert.equal(api.runningRun.value?.id, "A");
  assert.equal(api.canRun.value, false);
  api.dispose();
});

test("a missing dependency blocks submit before startRun", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  let starts = 0;
  const adapter = fakeAdapter({
    startRun: async () => { starts += 1; return run("running"); },
    checkEnvironment: async () => ({
      experimentId: "demo", runnerKind: "python", state: "dependencies_missing" as const,
      interpreter: { path: "C:/python.exe", source: "stored" as const, version: "3.12.0", implementation: "CPython" },
      requiredDependencies: [{ name: "matplotlib", present: false }], missingDependencies: ["matplotlib"],
      minimumPython: "3.9", checkedAt: 1, fingerprint: "x", failure: null,
    }),
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 1000 });
  api.start();
  await settle();
  assert.equal(api.state.environment?.state, "dependencies_missing");
  assert.equal(api.canRun.value, false);
  assert.match(api.runDisabledReason.value ?? "", /matplotlib/);
  await api.submit();
  assert.equal(starts, 0);
  api.dispose();
});

test("clearing the interpreter persists null and re-checks", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  let setCalls = 0;
  let setArg: string | null | undefined;
  const setInterpreter = async (value: string | null) => { setCalls += 1; setArg = value; };
  let cleared = false;
  const adapter = fakeAdapter({
    setInterpreter,
    checkEnvironment: async () => ({
      experimentId: "demo", runnerKind: "python",
      state: cleared ? "not_configured" as const : "ready" as const,
      interpreter: cleared ? null : { path: "C:/python.exe", source: "stored" as const, version: "3.12.0", implementation: "CPython" },
      requiredDependencies: [], missingDependencies: [], minimumPython: "3.9", checkedAt: 1, fingerprint: "x", failure: null,
    }),
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 1000 });
  api.start();
  await settle();
  cleared = true;
  await api.configureInterpreter("");
  assert.equal(setCalls, 1);
  assert.equal(setArg, null);
  assert.equal(api.state.environment?.state, "not_configured");
  api.dispose();
});

test("checks a Python runner once and never checks an executable runner", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  let checks = 0;
  const adapter = fakeAdapter({
    checkEnvironment: async () => { checks += 1; return readyView(); },
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 1000 });
  api.start(); await settle();
  assert.equal(checks, 1);
  api.dispose();

  const executable = fakeWorkspace("C:/project-b");
  let executableChecks = 0;
  const exAdapter = fakeAdapter({
    getConfig: async () => ({ ...config("demo"), runnerKind: "executable" }),
    checkEnvironment: async () => { executableChecks += 1; return readyView(); },
  });
  const ex = useExperiments(executable, exAdapter, { pollIntervalMs: 1000 });
  ex.start(); await settle();
  assert.equal(executableChecks, 0);
  ex.dispose();
});

test("checking disables run and editing the path marks it dirty", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const deferredCheck = deferred<ReturnType<typeof readyView>>();
  const adapter = fakeAdapter({ checkEnvironment: async () => deferredCheck.promise });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 1000 });
  api.start(); await settle();
  assert.equal(api.state.environmentPhase, "checking");
  assert.equal(api.canRun.value, false);
  assert.match(api.runDisabledReason.value ?? "", /正在检查/);
  deferredCheck.resolve(readyView("dependencies_missing"));
  await settle();
  api.markInterpreterDraft("C:/other.exe");
  assert.equal(api.state.environmentDirty, true);
  assert.equal(api.canRun.value, false);
  assert.match(api.runDisabledReason.value ?? "", /验证并保存/);
  api.dispose();
});

test("candidate save rules and save-failure retention", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  let setCalls = 0;
  let candidateState: "path_invalid" | "dependencies_missing" = "path_invalid";
  const adapter = fakeAdapter({
    setInterpreter: async () => { setCalls += 1; throw new Error("save failed"); },
    checkEnvironment: async (candidate) => candidate
      ? readyView(candidateState)
      : readyView("ready"),
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 1000 });
  api.start(); await settle();
  const previous = api.state.environment;
  await api.configureInterpreter("C:/bad.exe");
  assert.equal(setCalls, 0);
  assert.equal(api.state.environment, previous);
  candidateState = "dependencies_missing";
  await api.configureInterpreter("C:/python.exe");
  assert.equal(setCalls, 1);
  assert.match(api.state.environmentError ?? "", /save failed/);
  assert.equal(api.state.environment, previous);
  api.dispose();
});

test("applies typed environment details from submit refusal and resets submitting", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const adapter = fakeAdapter({
    startRun: async () => { throw { code: "experiment_environment_not_ready", message: "not ready", details: { environment: { experiment_id: "demo", runner_kind: "python", state: "dependencies_missing", interpreter: { path: "C:/python.exe", source: "stored", version: "3.12.0", implementation: "CPython" }, required_dependencies: [], missing_dependencies: ["matplotlib"], minimum_python: "3.9", checked_at: 1, fingerprint: "x", failure: null } } }; },
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 1000 });
  api.start(); await settle();
  await api.submit();
  assert.equal(api.state.environment?.state, "dependencies_missing");
  assert.equal(api.state.submitting, false);
  api.dispose();
});

function readyView(state: "ready" | "dependencies_missing" | "path_invalid" = "ready") {
  return {
    experimentId: "demo", runnerKind: "python", state,
    interpreter: { path: "C:/python.exe", source: "stored" as const, version: "3.12.0", implementation: "CPython" },
    requiredDependencies: [], missingDependencies: state === "dependencies_missing" ? ["matplotlib"] : [],
    minimumPython: "3.9", checkedAt: 1, fingerprint: "x", failure: null,
  };
}

test("a stale project check does not apply to the new project", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const first = deferred<ReturnType<typeof readyView>>();
  const second = deferred<ReturnType<typeof readyView>>();
  let calls = 0;
  const adapter = fakeAdapter({
    getConfig: async () => ({ ...config("demo"), experimentName: `demo-${calls}` }),
    checkEnvironment: async () => (++calls === 1 ? first.promise : second.promise),
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 1000 });
  api.start(); await settle();
  (workspace.state as unknown as { project: { root: string } }).project = { root: "C:/project-b" };
  await nextTick(); await settle();
  first.resolve(readyView());
  await settle();
  assert.notEqual(api.state.environment?.state, "ready");
  second.resolve(readyView());
  await settle();
  api.dispose();
});

test("a stale candidate check cannot overwrite the newer candidate", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const first = deferred<ReturnType<typeof readyView>>();
  const second = deferred<ReturnType<typeof readyView>>();
  let calls = 0;
  const adapter = fakeAdapter({
    checkEnvironment: async (path) => {
      calls += 1;
      return path === "C:/first.exe" ? first.promise : second.promise;
    },
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 1000 });
  api.start(); await settle();
  const configureFirst = api.configureInterpreter("C:/first.exe");
  await settle();
  const configureSecond = api.configureInterpreter("C:/second.exe");
  second.resolve(readyView());
  await configureSecond;
  first.resolve(readyView("path_invalid"));
  await configureFirst;
  assert.notEqual(api.state.environment?.state, "path_invalid");
  api.dispose();
});

test("poll retry delays grow with consecutive failures and keep retrying past the old cap", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const delays: number[] = [];
  const originalSetTimeout = globalThis.setTimeout;
  globalThis.setTimeout = ((handler: () => void, timeout?: number) => {
    if (timeout !== undefined && timeout > 0) delays.push(timeout);
    return originalSetTimeout(handler, timeout);
  }) as typeof setTimeout;
  try {
    let getRunCalls = 0;
    const failures = 8;
    const adapter = fakeAdapter({
      listRuns: async () => [run("running", "stale")],
      getRun: async () => {
        getRunCalls += 1;
        if (getRunCalls <= failures) throw new Error("transient read failure");
        return run("succeeded", "stale");
      },
    });
    const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });
    api.start();
    await settle();
    api.state.run = run("running", "stale");
    api.state.runs = [run("running", "stale")];
    api.refresh();
    await settle();
    await waitFor(() => getRunCalls > failures && api.state.runs[0]?.status === "succeeded", 5000);
    const retryDelays = delays.filter((delay) => delay !== 5).slice(0, failures);
    assert.ok(retryDelays.length >= 4, `retry delays ${JSON.stringify(delays)}`);
    for (let index = 1; index < retryDelays.length; index += 1) {
      assert.ok(retryDelays[index] >= retryDelays[index - 1], `delays did not grow: ${JSON.stringify(retryDelays)}`);
    }
    assert.ok(retryDelays.at(-1) > retryDelays[0], `delays did not grow: ${JSON.stringify(retryDelays)}`);
    assert.ok(retryDelays.every((delay) => delay <= 5 * 16), `delay exceeded the cap: ${JSON.stringify(retryDelays)}`);
    assert.equal(getRunCalls, failures + 1);
    assert.equal(api.state.error, null);
    assert.equal(api.canRun.value, true);
    api.dispose();
  } finally {
    globalThis.setTimeout = originalSetTimeout;
  }
});

test("refresh re-reads listRuns and clears a stale active row", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  const adapter = fakeAdapter({
    listRuns: async () => [run("running", "stale")],
    getRun: async () => { throw new Error("backend read failure"); },
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });
  api.start();
  await settle();
  api.state.run = run("running", "stale");
  api.state.runs = [run("running", "stale")];
  api.refresh();
  await settle();
  await waitFor(() => api.state.error !== null);
  assert.equal(api.canRun.value, false);
  (adapter as unknown as { listRuns: () => Promise<unknown[]> }).listRuns = async () => [run("succeeded", "stale")];
  await api.refresh();
  await settle();
  assert.equal(api.state.runs[0]?.status, "succeeded");
  assert.equal(api.canRun.value, true);
  api.dispose();
});

test("a failed status poll retries and recovers a terminal run", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  let getRunCalls = 0;
  const adapter = fakeAdapter({
    listRuns: async () => [run("running", "stale")],
    getRun: async () => {
      getRunCalls += 1;
      if (getRunCalls === 1) throw new Error("transient read failure");
      return run("succeeded", "stale");
    },
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });
  api.start();
  await settle();
  api.state.run = run("running", "stale");
  api.state.runs = [run("running", "stale")];
  api.refresh();
  await settle();
  await waitFor(() => getRunCalls >= 2 && api.state.runs[0]?.status === "succeeded");
  assert.equal(api.state.run?.status, "succeeded");
  api.dispose();
});

test("bounds the live event buffer and surfaces truncation while the run settles", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  let emit: ((event: { seq: number; ts: number | null; type: string; progress: number | null; message: string | null }) => void) | null = null;
  const start = deferred<ExperimentRun>();
  let terminal = false;
  const adapter = fakeAdapter({
    listRuns: async () => [],
    startRun: ({ onEvent }) => { emit = onEvent; return start.promise; },
    getRun: async () => run(terminal ? "succeeded" : "running", "huge"),
    getEvents: async () => [],
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });
  api.start();
  await settle();
  const submitting = api.submit();
  await settle();
  start.resolve(run("running", "huge"));
  await submitting;
  await settle();
  const message = "x".repeat(60_000);
  for (let seq = 0; seq < 800; seq += 1) {
    emit?.({ seq, ts: 1000 + seq, type: "message", progress: null, message: `${seq}:${message}` });
  }
  await settle();
  assert.ok(api.state.events.length <= 256, `live events unbounded: ${api.state.events.length}`);
  assert.equal(api.state.eventsTruncated, true);
  assert.ok(api.state.events[0]?.seq > 0, "oldest events were not dropped visibly");
  terminal = true;
  await waitFor(() => api.state.run?.status === "succeeded" && !api.state.detailLoading);
  api.dispose();
});

test("a background run's overflow does not set the selected run's notice", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  let emit: ((event: { seq: number; ts: number | null; type: string; progress: number | null; message: string | null }) => void) | null = null;
  const start = deferred<ExperimentRun>();
  const adapter = fakeAdapter({
    listRuns: async () => [run("succeeded", "B")],
    startRun: ({ onEvent }) => { emit = onEvent; return start.promise; },
    getRun: async () => run("running", "A"),
    getEvents: async () => [],
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 10000 });
  api.start();
  await settle();
  const submitting = api.submit();
  await settle();
  start.resolve(run("running", "A"));
  await submitting;
  await settle();
  const message = "x".repeat(60_000);
  for (let seq = 0; seq < 260; seq += 1) {
    emit?.({ seq, ts: 1000 + seq, type: "message", progress: null, message: seq + ":" + message });
  }
  await settle();
  assert.equal(api.state.eventsTruncated, true);
  await api.selectRun(run("succeeded", "B"));
  await settle();
  assert.equal(api.state.eventsTruncated, false);
  for (let seq = 260; seq < 320; seq += 1) {
    emit?.({ seq, ts: 1000 + seq, type: "message", progress: null, message: seq + ":" + message });
  }
  await settle();
  assert.equal(api.state.eventsTruncated, false, "background run set the selected notice");
  assert.equal(api.state.eventsDropped, 0);
  api.dispose();
});

test("the selected run's count includes buffer and visible-list drops", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  let emit: ((event: { seq: number; ts: number | null; type: string; progress: number | null; message: string | null }) => void) | null = null;
  const start = deferred<ExperimentRun>();
  const adapter = fakeAdapter({
    listRuns: async () => [],
    startRun: ({ onEvent }) => { emit = onEvent; return start.promise; },
    getRun: async () => run("running", "A"),
    getEvents: async () => [],
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 10000 });
  api.start();
  await settle();
  const submitting = api.submit();
  await settle();
  start.resolve(run("running", "A"));
  await submitting;
  await settle();
  const message = "x".repeat(60_000);
  for (let seq = 0; seq < 300; seq += 1) {
    emit?.({ seq, ts: 1000 + seq, type: "message", progress: null, message: seq + ":" + message });
  }
  await settle();
  assert.equal(api.state.events.length, 256);
  assert.equal(api.state.eventsDropped, 2 * (300 - 256));
  api.dispose();
});
test("truncation notice resets when a later run or project starts", async () => {
  const workspace = fakeWorkspace("C:/project-a");
  let emit: ((event: { seq: number; ts: number | null; type: string; progress: number | null; message: string | null }) => void) | null = null;
  const start = deferred<ExperimentRun>();
  const adapter = fakeAdapter({
    listRuns: async () => [run("succeeded", "B")],
    startRun: ({ onEvent }) => { emit = onEvent; return start.promise; },
    getRun: async () => run("running", "A"),
    getEvents: async () => [],
  });
  const api = useExperiments(workspace, adapter, { pollIntervalMs: 5 });
  api.start();
  await settle();
  const submitting = api.submit();
  await settle();
  start.resolve(run("running", "A"));
  await submitting;
  await settle();
  const message = "x".repeat(60_000);
  for (let seq = 0; seq < 300; seq += 1) {
    emit?.({ seq, ts: 1000 + seq, type: "message", progress: null, message: `${seq}:${message}` });
  }
  await waitFor(() => api.state.eventsTruncated === true);
  assert.ok(api.state.eventsDropped > 0);
  // Selecting another run resets the notice.
  await api.selectRun(run("succeeded", "B"));
  await settle();
  assert.equal(api.state.eventsTruncated, false);
  assert.equal(api.state.eventsDropped, 0);
  api.dispose();
});
