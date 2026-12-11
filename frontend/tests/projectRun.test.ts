import { test } from "node:test";
import assert from "node:assert/strict";
import {
  createProjectRunAdapter,
  createUnavailableProjectRunAdapter,
  formatRunDuration,
  isPreviewableArtifact,
  probeProjectRunInterface,
  PROJECT_RUN_COMMANDS,
  type CommandRegistry,
  type ExperimentArtifact,
  type ExperimentRun,
} from "../src/lib/projectRun.ts";
import { commands } from "../src/lib/bindings.ts";

const CONFIG_VIEW = {
  experiment_id: "ddpm-demo",
  experiment_name: "DDPM demo",
  runner_kind: "python",
  entry: "experiments/run_demo.py",
  timeout_seconds: 600,
  parameters: [
    {
      name: "samples",
      kind: "integer",
      required: true,
      unit: null,
      default: "800",
      minimum: 1,
      maximum: 5000,
      exclusive_minimum: null,
      exclusive_maximum: null,
      options: [],
    },
  ],
  outputs: [{ name: "samples", format: "png" }],
};

const RUN_VIEW = {
  id: "run-1",
  plugin_id: "project.experiment",
  plugin_version: "0.1.0",
  revision: "abcdef0123456789",
  revision_kind: "content_hash",
  dirty: false,
  parameters: "{\"samples\":800}",
  input_hash: "hash",
  environment: "{\"os\":\"windows\"}",
  status: "succeeded",
  validation_status: "passed",
  exit_code: 0,
  error: null,
  run_dir: "C:/data/runs/run-1",
  created_at: 1,
  started_at: 2,
  finished_at: 4,
};

const ARTIFACT: ExperimentArtifact = {
  name: "samples.png",
  path: "artifacts/samples.png",
  size: 1024,
  sha256: "b".repeat(64),
};

function fullRegistry(overrides: Partial<CommandRegistry> = {}): CommandRegistry {
  const registry: CommandRegistry = {
    getProjectRunConfig: async () => CONFIG_VIEW,
    selectProjectRunInput: async () => null,
    startProjectRun: async () => RUN_VIEW,
    getProjectRun: async () => RUN_VIEW,
    listProjectRuns: async () => [RUN_VIEW],
    cancelProjectRun: async () => undefined,
    getProjectRunEvents: async () => [
      { seq: 0, ts: 2, event_type: "progress", progress: 1, message: "done" },
    ],
    listProjectRunArtifacts: async () => [
      { name: ARTIFACT.name, path: ARTIFACT.path, size: ARTIFACT.size, sha256: ARTIFACT.sha256 },
    ],
    getProjectRunMetrics: async () => [{ name: "loss", value: "0.1" }],
    readProjectRunLog: async (_runId: string, stream: string) => `${stream} log`,
    readProjectRunArtifact: async () => "data:image/png;base64,AAAA",
    exportProjectRunArtifact: async () => "C:/exports/samples.png",
    checkExperimentEnvironment: async () => ({
      experiment_id: "demo", runner_kind: "python", state: "ready",
      interpreter: { path: "C:/python.exe", source: "stored", version: "3.12.0", implementation: "CPython" },
      required_dependencies: [], missing_dependencies: [], minimum_python: "3.9", checked_at: 1, fingerprint: "x", failure: null,
    }),
    setPythonInterpreter: async () => undefined,
    selectPythonInterpreter: async () => null,
  };
  return { ...registry, ...overrides };
}

test("probe reports every missing project run command", () => {
  const probe = probeProjectRunInterface({});
  assert.equal(probe.available, false);
  assert.deepEqual(probe.missing, [...PROJECT_RUN_COMMANDS]);

  const complete = probeProjectRunInterface(fullRegistry());
  assert.equal(complete.available, true);
  assert.deepEqual(complete.missing, []);
});

test("unavailable adapter keeps the real blocker and rejects calls", async () => {
  const adapter = createUnavailableProjectRunAdapter(["startProjectRun"]);
  assert.equal(adapter.kind, "unavailable");
  assert.deepEqual(adapter.missing, ["startProjectRun"]);
  assert.match(adapter.reason ?? "", /插件运行协议/);
  await assert.rejects(adapter.getConfig(), /插件运行协议/);
  await assert.rejects(adapter.startRun({ parameters: {}, onEvent: () => undefined }));
});

test("generated bindings activate every project run command", () => {
  const probe = probeProjectRunInterface(commands as unknown as CommandRegistry);
  assert.equal(probe.available, true);
  assert.deepEqual(probe.missing, []);
});

test("full command registry maps backend DTOs to UI models", async () => {
  const adapter = createProjectRunAdapter(fullRegistry());
  assert.equal(adapter.kind, "tauri");

  const config = await adapter.getConfig();
  assert.ok(config);
  assert.equal(config.experimentId, "ddpm-demo");
  assert.equal(config.runnerKind, "python");
  assert.equal(config.parameters[0].name, "samples");
  assert.equal(config.parameters[0].defaultValue, "800");
  assert.equal(config.parameters[0].minimum, 1);

  const runs = await adapter.listRuns();
  assert.equal(runs.length, 1);
  assert.equal(runs[0].id, "run-1");
  assert.equal(runs[0].status, "succeeded");
  assert.equal(runs[0].startedAt, 2);
  assert.equal(runs[0].finishedAt, 4);

  const events = await adapter.getEvents("run-1", 0);
  assert.equal(events[0].seq, 0);
  assert.equal(events[0].progress, 1);

  const artifacts = await adapter.listArtifacts("run-1");
  assert.equal(artifacts[0].name, "samples.png");
  assert.equal(artifacts[0].size, 1024);

  const metrics = await adapter.getMetrics("run-1");
  assert.deepEqual(metrics, [{ name: "loss", value: "0.1" }]);

  assert.equal(await adapter.readLog("run-1", "stderr"), "stderr log");
  assert.equal(await adapter.exportArtifact("run-1", "samples.png"), "C:/exports/samples.png");
});

test("artifact preview and duration only use real data", () => {
  assert.equal(isPreviewableArtifact(ARTIFACT), true);
  assert.equal(isPreviewableArtifact({ ...ARTIFACT, name: "samples", path: "artifacts/samples.png" }), true);
  assert.equal(isPreviewableArtifact({ ...ARTIFACT, name: "loss", path: "artifacts/loss.png" }), true);
  assert.equal(isPreviewableArtifact({ ...ARTIFACT, name: "metrics", path: "artifacts/metrics.json" }), false);
  assert.equal(isPreviewableArtifact({ ...ARTIFACT, name: "samples_data", path: "artifacts/samples.npz" }), false);
  assert.equal(
    isPreviewableArtifact({ ...ARTIFACT, name: "data.json", path: "data.json" }),
    false,
  );

  const run: ExperimentRun = {
    id: "run-1",
    status: "succeeded",
    validationStatus: "passed",
    parametersJson: "{}",
    environmentJson: "{}",
    runDir: "C:/runs/run-1",
    revision: "abc",
    revisionKind: "git",
    dirty: false,
    exitCode: 0,
    error: null,
    createdAt: 1_000,
    startedAt: 10_000,
    finishedAt: 12_500,
  };
  assert.equal(formatRunDuration(run), "2.5 秒");
  assert.equal(formatRunDuration({ ...run, finishedAt: null }), null);
});
