import { Channel } from "@tauri-apps/api/core";
import {
  commands,
  type ArtifactView,
  type EventView_Serialize,
  type MetricView,
  type ParameterView_Serialize,
  type ParamValue,
  type RunView_Serialize,
  type ExperimentEnvironmentView_Serialize,
} from "./bindings";
import {
  toExperimentParameter,
  type ExperimentParameter,
} from "./experimentParameters";

export type RunStatus =
  | "queued"
  | "running"
  | "succeeded"
  | "failed"
  | "canceled"
  | "interrupted"
  | "unknown";

export type EnvironmentState = "not_configured" | "path_invalid" | "not_runnable" | "version_unsupported" | "dependencies_missing" | "ready" | "check_failed" | "not_applicable";
export interface ExperimentEnvironment {
  experimentId: string;
  runnerKind: string;
  state: EnvironmentState;
  interpreter: { path: string; source: "stored" | "environment" | "candidate"; version: string | null; implementation: string | null } | null;
  requiredDependencies: { name: string; present: boolean | null }[];
  missingDependencies: string[];
  minimumPython: string;
  checkedAt: number;
  fingerprint: string;
  failure: { code: string; message: string; hint: string | null } | null;
}

export interface RunFailure { code: string; message: string; missingDependencies: string[]; artifact: string | null; exitCode: number | null; hint: string | null; }

export interface ExperimentRun {
  id: string;
  status: RunStatus;
  validationStatus: string;
  parametersJson: string;
  environmentJson: string;
  runDir: string;
  revision: string;
  revisionKind: string;
  dirty: boolean;
  exitCode: number | null;
  error: string | null;
  createdAt: number | null;
  startedAt: number | null;
  finishedAt: number | null;
  failure?: RunFailure | null;
}

export interface ExperimentArtifact {
  name: string;
  path: string;
  size: number;
  sha256: string;
}

export interface ExperimentEvent {
  seq: number;
  // Protocol epoch seconds (EventView.ts / events.jsonl), not milliseconds.
  ts: number | null;
  type: string;
  progress: number | null;
  message: string | null;
  synthetic?: boolean;
}

export interface ExperimentMetric {
  name: string;
  value: string;
}

export interface ProjectRunOutput {
  name: string;
  format: string;
}

export interface ProjectRunConfig {
  experimentId: string;
  experimentName: string;
  runnerKind: string;
  entry: string;
  timeoutSeconds: number | null;
  parameters: ExperimentParameter[];
  outputs: ProjectRunOutput[];
}

export interface ProjectRunInput {
  value: string;
  fileName: string;
  sha256: string;
  size: number;
}

interface ProjectRunInputView {
  value: string;
  file_name: string;
  sha256: string;
  size: number | null;
}

interface ProjectRunConfigView {
  experiment_id: string;
  experiment_name: string;
  runner_kind: string;
  entry: string;
  timeout_seconds: number | null;
  parameters: ParameterView_Serialize[];
  outputs: ProjectRunOutput[];
}

export interface StartRunInput {
  parameters: Record<string, ParamValue>;
  onEvent: (event: ExperimentEvent) => void;
}

export interface ProjectRunAdapter {
  kind: "tauri" | "unavailable";
  missing: string[];
  reason: string | null;
  getConfig(): Promise<ProjectRunConfig | null>;
  selectInput(parameter: string): Promise<ProjectRunInput | null>;
  startRun(input: StartRunInput): Promise<ExperimentRun>;
  getRun(runId: string): Promise<ExperimentRun>;
  listRuns(): Promise<ExperimentRun[]>;
  cancelRun(runId: string): Promise<void>;
  getEvents(runId: string, from: number): Promise<ExperimentEvent[]>;
  listArtifacts(runId: string): Promise<ExperimentArtifact[]>;
  getMetrics(runId: string): Promise<ExperimentMetric[]>;
  readLog(runId: string, stream: "stdout" | "stderr"): Promise<string>;
  readArtifact(runId: string, name: string): Promise<string>;
  exportArtifact(runId: string, name: string): Promise<string | null>;
  checkEnvironment(candidate?: string | null): Promise<ExperimentEnvironment>;
  setInterpreter(path: string | null): Promise<void>;
  pickInterpreter(): Promise<string | null>;
}

export type CommandRegistry = Record<string, unknown>;

export const PROJECT_RUN_COMMANDS = [
  "getProjectRunConfig",
  "selectProjectRunInput",
  "startProjectRun",
  "getProjectRun",
  "listProjectRuns",
  "cancelProjectRun",
  "getProjectRunEvents",
  "listProjectRunArtifacts",
  "getProjectRunMetrics",
  "readProjectRunLog",
  "readProjectRunArtifact",
  "exportProjectRunArtifact",
  "checkExperimentEnvironment",
  "setPythonInterpreter",
  "selectPythonInterpreter",
] as const;

export interface ProjectRunInterfaceProbe {
  available: boolean;
  missing: string[];
}

export const RUN_STATUS_LABELS: Record<string, string> = {
  queued: "排队中",
  running: "运行中",
  succeeded: "已成功",
  failed: "失败",
  canceled: "已取消",
  interrupted: "已中断",
  unknown: "未知",
};

export const VALIDATION_STATUS_LABELS: Record<string, string> = {
  not_run: "未验证",
  passed: "验证通过",
  failed: "验证未通过",
};

export function isActiveStatus(status: string): boolean {
  return status === "queued" || status === "running";
}

export function isPreviewableArtifact(artifact: ExperimentArtifact): boolean {
  const candidate = artifact.path.trim() || artifact.name;
  const fileName = candidate.replaceAll("\\", "/").split("/").pop() ?? "";
  if (!fileName.includes(".")) {
    return false;
  }
  const extension = fileName.split(".").pop()?.toLowerCase();
  return extension === "png" || extension === "gif";
}

export function formatRunDuration(run: ExperimentRun): string | null {
  if (run.startedAt === null || run.finishedAt === null) {
    return null;
  }
  const seconds = Math.max(0, (run.finishedAt - run.startedAt) / 1000);
  if (seconds < 1) {
    return "<1 秒";
  }
  if (seconds < 60) {
    return `${seconds.toFixed(1)} 秒`;
  }
  const minutes = Math.floor(seconds / 60);
  const rest = Math.round(seconds % 60);
  return `${minutes} 分 ${rest} 秒`;
}

export function probeProjectRunInterface(
  registry: CommandRegistry = commands as unknown as CommandRegistry,
): ProjectRunInterfaceProbe {
  const missing = PROJECT_RUN_COMMANDS.filter(
    (name) => typeof registry[name] !== "function",
  );
  return { available: missing.length === 0, missing: [...missing] };
}

export function projectRunCommandName(functionName: string): string {
  return functionName.replace(/[A-Z]/g, (letter) => `_${letter.toLowerCase()}`);
}

export function createProjectRunAdapter(
  registry: CommandRegistry = commands as unknown as CommandRegistry,
): ProjectRunAdapter {
  const probe = probeProjectRunInterface(registry);
  if (!probe.available) {
    return createUnavailableProjectRunAdapter(probe.missing);
  }

  const getConfig = registry.getProjectRunConfig as () => Promise<ProjectRunConfigView | null>;
  const selectInput = registry.selectProjectRunInput as (
    parameter: string,
  ) => Promise<ProjectRunInputView | null>;
  const startRun = registry.startProjectRun as (
    parameters: Record<string, ParamValue>,
    onEvent: Channel<EventView_Serialize>,
  ) => Promise<RunView_Serialize>;
  const getRun = registry.getProjectRun as (runId: string) => Promise<RunView_Serialize>;
  const listRuns = registry.listProjectRuns as () => Promise<RunView_Serialize[]>;
  const cancelRun = registry.cancelProjectRun as (runId: string) => Promise<unknown>;
  const getEvents = registry.getProjectRunEvents as (
    runId: string,
    from: number,
  ) => Promise<EventView_Serialize[]>;
  const listArtifacts = registry.listProjectRunArtifacts as (
    runId: string,
  ) => Promise<ArtifactView[]>;
  const getMetrics = registry.getProjectRunMetrics as (
    runId: string,
  ) => Promise<MetricView[]>;
  const readLog = registry.readProjectRunLog as (
    runId: string,
    stream: string,
  ) => Promise<string>;
  const readArtifact = registry.readProjectRunArtifact as (
    runId: string,
    name: string,
  ) => Promise<string>;
  const exportArtifact = registry.exportProjectRunArtifact as (
    runId: string,
    name: string,
  ) => Promise<string | null>;
  const checkEnvironment = registry.checkExperimentEnvironment as (
    candidate: string | null,
  ) => Promise<ExperimentEnvironmentView_Serialize>;
  const setInterpreter = registry.setPythonInterpreter as (
    python: string | null,
  ) => Promise<unknown>;
  const pickInterpreter = registry.selectPythonInterpreter as () => Promise<string | null>;

  return {
    kind: "tauri",
    missing: [],
    reason: null,
    async getConfig() {
      const view = await getConfig();
      return view ? toProjectRunConfig(view) : null;
    },
    async selectInput(parameter) {
      const view = await selectInput(parameter);
      return view
        ? {
            value: view.value,
            fileName: view.file_name,
            sha256: view.sha256,
            size: view.size ?? 0,
          }
        : null;
    },
    async startRun({ parameters, onEvent }) {
      const channel = new Channel<EventView_Serialize>();
      channel.onmessage = (event) => onEvent(toExperimentEvent(event));
      return toExperimentRun(await startRun(parameters, channel));
    },
    async getRun(runId) {
      return toExperimentRun(await getRun(runId));
    },
    async listRuns() {
      return (await listRuns()).map(toExperimentRun);
    },
    async cancelRun(runId) {
      await cancelRun(runId);
    },
    async getEvents(runId, from) {
      return (await getEvents(runId, from)).map(toExperimentEvent);
    },
    async listArtifacts(runId) {
      return (await listArtifacts(runId)).map(toExperimentArtifact);
    },
    async getMetrics(runId) {
      return (await getMetrics(runId)).map((metric) => ({
        name: metric.name,
        value: metric.value,
      }));
    },
    readLog(runId, stream) {
      return readLog(runId, stream);
    },
    readArtifact(runId, name) {
      return readArtifact(runId, name);
    },
    exportArtifact(runId, name) {
      return exportArtifact(runId, name);
    },
    async checkEnvironment(candidate) {
      return toExperimentEnvironment(await checkEnvironment(candidate ?? null));
    },
    async setInterpreter(path) {
      await setInterpreter(path);
    },
    pickInterpreter() {
      return pickInterpreter();
    },
  };
}

export function createUnavailableProjectRunAdapter(
  missing: string[] = [...PROJECT_RUN_COMMANDS],
): ProjectRunAdapter {
  const reason =
    "当前后端只提供插件运行协议，没有项目 experiments/ 的运行配置、参数 schema、运行记录和产物接口。";
  const reject = () => Promise.reject(new Error(reason));
  return {
    kind: "unavailable",
    missing: [...missing],
    reason,
    getConfig: reject,
    selectInput: reject,
    startRun: reject,
    getRun: reject,
    listRuns: reject,
    cancelRun: reject,
    getEvents: reject,
    listArtifacts: reject,
    getMetrics: reject,
    readLog: reject,
    readArtifact: reject,
    exportArtifact: reject,
    checkEnvironment: reject,
    setInterpreter: reject,
    pickInterpreter: reject,
  };
}

function toProjectRunConfig(view: ProjectRunConfigView): ProjectRunConfig {
  return {
    experimentId: view.experiment_id,
    experimentName: view.experiment_name,
    runnerKind: view.runner_kind,
    entry: view.entry,
    timeoutSeconds: view.timeout_seconds,
    parameters: view.parameters.map(toExperimentParameter),
    outputs: view.outputs.map((output) => ({
      name: output.name,
      format: output.format,
    })),
  };
}

function toExperimentRun(view: RunView_Serialize): ExperimentRun {
  return {
    id: view.id,
    status: normalizeStatus(view.status),
    validationStatus: view.validation_status,
    parametersJson: view.parameters,
    environmentJson: view.environment,
    runDir: view.run_dir,
    revision: view.revision,
    revisionKind: view.revision_kind,
    dirty: view.dirty,
    exitCode: view.exit_code,
    error: view.error,
    createdAt: view.created_at,
    startedAt: view.started_at,
    finishedAt: view.finished_at,
    failure: view.failure ? { code: view.failure.code, message: view.failure.message, missingDependencies: view.failure.missing_dependencies, artifact: view.failure.artifact ?? null, exitCode: view.failure.exit_code ?? null, hint: view.failure.hint ?? null } : null,
  };
}

function normalizeStatus(status: string): RunStatus {
  switch (status) {
    case "queued":
    case "running":
    case "succeeded":
    case "failed":
    case "canceled":
    case "interrupted":
      return status;
    default:
      return "unknown";
  }
}

function toExperimentEvent(view: EventView_Serialize): ExperimentEvent {
  return {
    seq: view.seq,
    ts: view.ts,
    type: view.event_type,
    progress: view.progress,
    message: view.message,
    synthetic: view.synthetic,
  };
}

export function toExperimentEnvironment(view: ExperimentEnvironmentView_Serialize): ExperimentEnvironment {
  return {
    experimentId: view.experiment_id,
    runnerKind: view.runner_kind,
    state: view.state as EnvironmentState,
    interpreter: view.interpreter ? { path: view.interpreter.path, source: view.interpreter.source, version: view.interpreter.version ?? null, implementation: view.interpreter.implementation ?? null } : null,
    requiredDependencies: view.required_dependencies.map((item) => ({ name: item.name, present: item.present ?? null })),
    missingDependencies: view.missing_dependencies,
    minimumPython: view.minimum_python,
    checkedAt: view.checked_at ?? 0,
    fingerprint: view.fingerprint,
    failure: view.failure ? { code: view.failure.code, message: view.failure.message, hint: view.failure.hint ?? null } : null,
  };
}

function toExperimentArtifact(view: ArtifactView): ExperimentArtifact {
  return {
    name: view.name,
    path: view.path,
    size: view.size ?? 0,
    sha256: view.sha256,
  };
}
