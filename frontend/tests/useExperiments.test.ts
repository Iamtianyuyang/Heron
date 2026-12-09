import { test } from "node:test";
import assert from "node:assert/strict";
import { nextTick, reactive } from "vue";
import type { WorkspaceApi } from "../src/composables/useWorkspace.ts";
import { useExperiments } from "../src/composables/useExperiments.ts";
import { experimentFeed } from "../src/composables/experimentFeed.ts";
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
    getEvents: async () => [
      { seq: 0, ts: 2, type: "progress", progress: 1, message: "done" },
    ],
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
