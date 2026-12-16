import { computed, reactive, watch, type ComputedRef } from "vue";
import type { WorkspaceApi } from "./useWorkspace";
import {
  appendFeedEvent,
  clearFeedEvents,
  publishFeedArtifacts,
  publishFeedEvents,
  publishFeedLogs,
  publishFeedMessage,
  publishFeedRun,
  resetExperimentFeed,
} from "./experimentFeed";
import { errorMessage } from "../lib/errors";
import { formatBytes } from "../lib/files";
import {
  initialDraft,
  validateDraft,
  type DraftValidation,
  type ExperimentParameter,
  type ParameterDraft,
  type ParameterDraftValue,
} from "../lib/experimentParameters";
import { toExperimentEnvironment } from "../lib/projectRun";
import { environmentReason } from "../lib/experimentEnvironment";
import type {
  ExperimentArtifact,
  ExperimentEvent,
  ExperimentMetric,
  ExperimentEnvironment,
  ExperimentRun,
  ProjectRunAdapter,
  ProjectRunConfig,
} from "../lib/projectRun";
import { formatRunDuration, isActiveStatus, isPreviewableArtifact } from "../lib/projectRun";

export type DetailResource = "events" | "artifacts" | "metrics" | "stdout" | "stderr";

export type ExperimentDetailErrors = Record<DetailResource, string | null>;

export type ConfigState =
  | "idle"
  | "loading"
  | "ready"
  | "missing"
  | "unavailable"
  | "error";

export type ExperimentTab = "run" | string;

export interface ExperimentsState {
  projectRoot: string | null;
  tab: ExperimentTab;
  configState: ConfigState;
  config: ProjectRunConfig | null;
  configError: string | null;
  draft: ParameterDraft;
  inputLabels: Record<string, string>;
  selectingInput: string | null;
  validation: DraftValidation;
  submitting: boolean;
  canceling: boolean;
  run: ExperimentRun | null;
  runs: ExperimentRun[];
  historyLoading: boolean;
  detailLoading: boolean;
  detailErrors: ExperimentDetailErrors;
  events: ExperimentEvent[];
  artifacts: ExperimentArtifact[];
  metrics: ExperimentMetric[];
  stdout: string;
  stderr: string;
  preview: { name: string; dataUrl: string } | null;
  previewLoading: boolean;
  exportedPath: string | null;
  error: string | null;
  environment: ExperimentEnvironment | null;
  candidateEnvironment: ExperimentEnvironment | null;
  environmentPhase: "idle" | "checking" | "checked";
  environmentError: string | null;
  environmentDirty: boolean;
  eventsTruncated: boolean;
  eventsDropped: number;
}

export interface ExperimentsApi {
  state: ExperimentsState;
  parameters: ComputedRef<ExperimentParameter[]>;
  activeRun: ComputedRef<boolean>;
  runningRun: ComputedRef<ExperimentRun | null>;
  checkEnvironment(candidate?: string | null): Promise<void>;
  configureInterpreter(path: string): Promise<void>;
  markInterpreterDraft(path: string): void;
  pickInterpreter(): Promise<string | null>;
  runDisabledReason: ComputedRef<string | null>;
  canRun: ComputedRef<boolean>;
  interfaceMissing: ComputedRef<string[]>;
  start(): void;
  setTab(tab: ExperimentTab): void;
  updateDraft(name: string, value: ParameterDraftValue): void;
  selectInput(name: string): Promise<void>;
  submit(): Promise<void>;
  cancel(): Promise<void>;
  selectRun(run: ExperimentRun): Promise<void>;
  retryDetails(): Promise<void>;
  refresh(): Promise<void>;
  previewArtifact(artifact: ExperimentArtifact): Promise<void>;
  closePreview(): void;
  exportArtifact(artifact: ExperimentArtifact): Promise<void>;
  clearError(): void;
  dispose(): void;
}

export interface ExperimentOptions {
  pollIntervalMs?: number;
}

export function snapshotCoversBuffer(
  snapshot: ExperimentEvent[],
  buffer: ExperimentEvent[],
): boolean {
  const persisted = new Set(snapshot.map((event) => event.seq));
  return buffer.every((event) => event.synthetic === true || persisted.has(event.seq));
}

const EMPTY_DETAIL_ERRORS = (): ExperimentDetailErrors => ({
  events: null,
  artifacts: null,
  metrics: null,
  stdout: null,
  stderr: null,
});

const EMPTY_VALIDATION: DraftValidation = {
  valid: false,
  errors: {},
  payload: {},
};

export function useExperiments(
  workspace: WorkspaceApi,
  adapter: ProjectRunAdapter,
  options: ExperimentOptions = {},
): ExperimentsApi {
  const pollIntervalMs = options.pollIntervalMs ?? 800;
  const state = reactive<ExperimentsState>({
    projectRoot: workspace.state.project?.root ?? null,
    tab: "run",
    configState: "idle",
    config: null,
    configError: null,
    draft: {},
    inputLabels: {},
    selectingInput: null,
    validation: EMPTY_VALIDATION,
    submitting: false,
    canceling: false,
    run: null,
    runs: [],
    historyLoading: false,
    detailLoading: false,
    detailErrors: EMPTY_DETAIL_ERRORS(),
    events: [],
    artifacts: [],
    metrics: [],
    stdout: "",
    stderr: "",
    preview: null,
    previewLoading: false,
    exportedPath: null,
    error: null,
    environment: null,
    candidateEnvironment: null,
    environmentPhase: "idle",
    environmentError: null,
    environmentDirty: false,
    eventsTruncated: false,
    eventsDropped: 0,
  });

  let loadToken = 0;
  let detailToken = 0;
  let previewToken = 0;
  let exportToken = 0;
  let environmentToken = 0;
  let liveStartToken = 0;
  let pollRunId: string | null = null;
  const liveEventBuffers = new Map<string, ExperimentEvent[]>();
  const snapshotComplete = new Set<string>();
  const LIVE_EVENT_LIMIT = 256;
  const liveTruncation = new Map<string, { dropped: number; truncated: boolean }>();

  function recordDropped(runId: string, count: number): void {
    if (count <= 0) {
      return;
    }
    const entry = liveTruncation.get(runId) ?? { dropped: 0, truncated: false };
    entry.dropped += count;
    entry.truncated = true;
    liveTruncation.set(runId, entry);
    syncTruncation();
  }

  function syncTruncation(): void {
    const entry = state.run ? liveTruncation.get(state.run.id) : undefined;
    state.eventsDropped = entry?.dropped ?? 0;
    state.eventsTruncated = entry?.truncated ?? false;
  }
  let pollTimer: ReturnType<typeof setTimeout> | undefined;
  let pollFailures = 0;
  let pollError: string | null = null;
  let disposed = false;

  const parameters = computed<ExperimentParameter[]>(
    () => state.config?.parameters ?? [],
  );
  const runningRun = computed<ExperimentRun | null>(() => {
    const listed = state.runs.find((item) => isActiveStatus(item.status));
    if (listed) return listed;
    return state.run !== null && isActiveStatus(state.run.status) ? state.run : null;
  });
  const activeRun = computed(() => runningRun.value !== null);
  const runDisabledReason = computed<string | null>(() => {
    if (adapter.kind === "unavailable") {
      return adapter.reason ?? "项目实验执行器未接入";
    }
    if (state.configState === "loading") {
      return "正在读取项目运行配置";
    }
    if (state.configState === "missing") {
      return "项目没有注册运行配置，无法生成参数或运行入口";
    }
    if (state.configState === "error") {
      return state.configError ?? "项目运行配置读取失败";
    }
    if (state.configState !== "ready") {
      return "项目运行配置尚未就绪";
    }
    if (state.submitting) {
      return "正在提交运行";
    }
    if (runningRun.value) {
      return `已有运行正在进行（${runningRun.value.id}），请等待结束或取消`;
    }
    if (state.environmentDirty) {
      return "请先验证并保存解释器路径";
    }
    if (state.environmentPhase === "checking") {
      return "正在检查 Python 与依赖…";
    }
    if (state.config?.runnerKind === "python" && state.environment && state.environment.state !== "ready") {
      return environmentReason(state.environment);
    }
    if (!state.validation.valid) {
      return "请修正参数校验错误";
    }
    return null;
  });
  const canRun = computed(() => runDisabledReason.value === null);
  const interfaceMissing = computed(() => adapter.missing);

  watch(
    () => workspace.state.project?.root ?? null,
    (root) => {
      if (root === state.projectRoot) {
        return;
      }
      void switchProject(root);
    },
  );

  function start(): void {
    void load();
  }

  async function load(): Promise<void> {
    const token = ++loadToken;
    const root = state.projectRoot;
    state.error = null;
    state.environment = null;
    state.candidateEnvironment = null;
    state.environmentPhase = "idle";
    state.environmentError = null;
    state.environmentDirty = false;
    state.configError = null;
    state.config = null;
    state.configState = "loading";
    state.draft = {};
    state.inputLabels = {};
    state.selectingInput = null;
    state.validation = EMPTY_VALIDATION;
    state.historyLoading = true;
    state.detailLoading = false;
    state.detailErrors = EMPTY_DETAIL_ERRORS();
    state.run = null;
    state.events = [];
    liveTruncation.clear();
    state.eventsTruncated = false;
    state.eventsDropped = 0;
    state.artifacts = [];
    state.metrics = [];
    state.stdout = "";
    state.stderr = "";
    resetArtifactView();
    stopPolling();

    if (adapter.kind === "unavailable") {
      state.configState = "unavailable";
      state.historyLoading = false;
      state.run = null;
      state.runs = [];
      resetExperimentFeed(root, "unavailable", adapter.reason);
      return;
    }

    const [configResult, runsResult] = await Promise.allSettled([
      adapter.getConfig(),
      adapter.listRuns(),
    ]);
    if (disposed || token !== loadToken || root !== state.projectRoot) {
      return;
    }

    if (configResult.status === "rejected") {
      state.configState = "error";
      state.configError = errorMessage(configResult.reason);
    } else if (configResult.value === null) {
      state.configState = "missing";
    } else {
      state.config = configResult.value;
      state.configState = "ready";
      state.draft = initialDraft(configResult.value.parameters);
      state.validation = validateDraft(configResult.value.parameters, state.draft);
    }

    if (runsResult.status === "fulfilled") {
      state.runs = runsResult.value;
    } else {
      state.error = errorMessage(runsResult.reason);
      state.runs = [];
    }
    state.historyLoading = false;
    if (state.config?.runnerKind === "python") {
      void checkEnvironment();
    }

    const latest = state.runs[0] ?? null;
    if (latest) {
      state.run = latest;
      resetExperimentFeed(root, latest.status, latest.error);
      publishFeedRun(latest);
      await loadDetails(latest);
      if (isActiveStatus(latest.status)) {
        schedulePoll();
      }
    } else {
      state.run = null;
      resetExperimentFeed(root, "idle", null);
    }
  }

  async function switchProject(root: string | null): Promise<void> {
    loadToken += 1;
    detailToken += 1;
    environmentToken += 1;
    stopPolling();
    liveEventBuffers.clear();
    snapshotComplete.clear();
    liveStartToken += 1;
    state.projectRoot = root;
    state.tab = "run";
    state.configState = "idle";
    state.config = null;
    state.configError = null;
    state.draft = {};
    state.inputLabels = {};
    state.selectingInput = null;
    state.validation = EMPTY_VALIDATION;
    state.submitting = false;
    state.canceling = false;
    state.run = null;
    state.runs = [];
    state.historyLoading = false;
    state.detailLoading = false;
    state.detailErrors = EMPTY_DETAIL_ERRORS();
    state.events = [];
    liveTruncation.clear();
    state.eventsTruncated = false;
    state.eventsDropped = 0;
    state.artifacts = [];
    state.metrics = [];
    state.stdout = "";
    state.stderr = "";
    resetArtifactView();
    state.error = null;
    state.environment = null;
    state.candidateEnvironment = null;
    state.environmentPhase = "idle";
    state.environmentError = null;
    state.environmentDirty = false;
    resetExperimentFeed(root, root ? "idle" : "unavailable", root ? null : "请先打开一个项目");
    if (root) {
      await load();
    }
  }

  function setTab(tab: ExperimentTab): void {
    state.tab = tab;
  }

  function updateDraft(name: string, value: ParameterDraftValue): void {
    state.draft = { ...state.draft, [name]: value };
    state.validation = validateDraft(parameters.value, state.draft);
    state.error = null;
  }

  async function selectInput(name: string): Promise<void> {
    if (adapter.kind === "unavailable") {
      state.error = adapter.reason ?? "项目实验执行器未接入";
      return;
    }
    state.selectingInput = name;
    state.error = null;
    try {
      const selection = await adapter.selectInput(name);
      if (!selection) {
        return;
      }
      updateDraft(name, selection.value);
      state.inputLabels = {
        ...state.inputLabels,
        [name]: `${selection.fileName} · ${formatBytes(selection.size)}`,
      };
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      state.selectingInput = null;
    }
  }

  async function submit(): Promise<void> {
    if (state.submitting) {
      state.error = "正在提交运行，请勿重复提交";
      return;
    }
    if (activeRun.value) {
      state.error = "已有运行正在进行，请等待结束或取消";
      return;
    }
    if (adapter.kind === "unavailable") {
      state.error = adapter.reason ?? "项目实验执行器未接入";
      return;
    }
    if (state.configState !== "ready") {
      state.error = runDisabledReason.value ?? "项目运行配置尚未就绪";
      return;
    }
    if (state.config?.runnerKind === "python" && (state.environmentDirty || state.environmentPhase === "checking" || (state.environment && state.environment.state !== "ready"))) {
      state.error = runDisabledReason.value ?? "运行环境未就绪";
      return;
    }

    const validation = validateDraft(parameters.value, state.draft);
    state.validation = validation;
    if (!validation.valid) {
      state.error = "请修正参数校验错误后再运行";
      return;
    }

    const root = state.projectRoot;
    state.submitting = true;
    state.error = null;
    state.run = null;
    state.detailLoading = false;
    state.detailErrors = EMPTY_DETAIL_ERRORS();
    state.events = [];
    liveTruncation.clear();
    state.eventsTruncated = false;
    state.eventsDropped = 0;
    state.artifacts = [];
    state.metrics = [];
    state.stdout = "";
    state.stderr = "";
    resetArtifactView();
    resetExperimentFeed(root, "idle", "正在提交运行…");

    const startToken = ++liveStartToken;
    let liveRunId: string | null = null;
    const pendingLive: ExperimentEvent[] = [];
    try {
      const run = await adapter.startRun({
        parameters: validation.payload,
        onEvent: (event) => {
          if (root !== state.projectRoot || startToken !== liveStartToken) {
            return;
          }
          if (liveRunId === null) {
            pendingLive.push(event);
          } else {
            appendLiveEvent(liveRunId, event);
          }
        },
      });
      if (disposed || root !== state.projectRoot || startToken !== liveStartToken) {
        return;
      }
      liveRunId = run.id;
      state.run = run;
      state.runs = [run, ...state.runs.filter((item) => item.id !== run.id)];
      publishFeedRun(run);
      for (const event of pendingLive) {
        appendLiveEvent(run.id, event);
      }
      if (isActiveStatus(run.status)) {
        schedulePoll(run.id);
      } else {
        await loadDetails(run);
      }
    } catch (cause) {
      if (root === state.projectRoot) {
        const failure = cause as { code?: unknown; message?: unknown; details?: { environment?: unknown } };
        if (failure?.code === "experiment_environment_not_ready" && failure.details?.environment) {
          state.environment = toExperimentEnvironment(failure.details.environment as never);
          state.environmentPhase = "checked";
        }
        state.error = errorMessage(cause);
        publishFeedMessage(state.error);
      }
    } finally {
      if (root === state.projectRoot) {
        state.submitting = false;
      }
    }
  }

  async function cancel(): Promise<void> {
    const run = runningRun.value;
    if (!run) {
      return;
    }
    state.canceling = true;
    state.error = null;
    try {
      await adapter.cancelRun(run.id);
      schedulePoll(run.id);
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      state.canceling = false;
    }
  }

  async function selectRun(run: ExperimentRun): Promise<void> {
    if (state.run?.id === run.id && state.events.length > 0) {
      if (isActiveStatus(run.status)) {
        schedulePoll();
      }
      return;
    }
    state.run = run;
    state.detailErrors = EMPTY_DETAIL_ERRORS();
    state.events = [];
    liveTruncation.clear();
    state.eventsTruncated = false;
    state.eventsDropped = 0;
    state.artifacts = [];
    state.metrics = [];
    state.stdout = "";
    state.stderr = "";
    resetArtifactView();
    state.error = null;
    resetExperimentFeed(state.projectRoot, run.status, run.error);
    publishFeedRun(run);
    await loadDetails(run);
    if (isActiveStatus(run.status)) {
      schedulePoll(run.id);
    }
  }

  async function refresh(): Promise<void> {
    stopPolling();
    pollError = null;
    await load();
    const active = state.runs.find((item) => isActiveStatus(item.status));
    if (active) {
      schedulePoll(active.id);
    }
  }

  async function loadDetails(run: ExperimentRun): Promise<void> {
    const token = ++detailToken;
    const root = state.projectRoot;
    const runId = run.id;
    state.detailLoading = true;
    state.detailErrors = EMPTY_DETAIL_ERRORS();
    const [eventsResult, artifactsResult, metricsResult, stdoutResult, stderrResult] =
      await Promise.allSettled([
        adapter.getEvents(runId, 0),
        adapter.listArtifacts(runId),
        adapter.getMetrics(runId),
        adapter.readLog(runId, "stdout"),
        adapter.readLog(runId, "stderr"),
      ]);
    if (
      disposed ||
      token !== detailToken ||
      root !== state.projectRoot ||
      state.run?.id !== runId
    ) {
      return;
    }

    state.detailLoading = false;
    const errors = EMPTY_DETAIL_ERRORS();
    if (eventsResult.status === "fulfilled") {
      const buffer = liveEventBuffers.get(runId) ?? [];
      const eventsBySequence = new Map(
        eventsResult.value.map((event) => [event.seq, event]),
      );
      for (const event of buffer) {
        eventsBySequence.set(event.seq, event);
      }
      state.events = [...eventsBySequence.values()].sort(
        (left, right) => left.seq - right.seq,
      );
      publishFeedEvents(state.events);
      if (!isActiveStatus(run.status) && snapshotCoversBuffer(eventsResult.value, buffer)) {
        snapshotComplete.add(runId);
        liveEventBuffers.delete(runId);
      }
    } else {
      errors.events = errorMessage(eventsResult.reason);
      state.events = [];
      clearFeedEvents();
    }
    if (artifactsResult.status === "fulfilled") {
      state.artifacts = artifactsResult.value;
      publishFeedArtifacts(artifactsResult.value);
    } else {
      errors.artifacts = errorMessage(artifactsResult.reason);
      state.artifacts = [];
    }
    if (metricsResult.status === "fulfilled") {
      state.metrics = metricsResult.value;
    } else {
      errors.metrics = errorMessage(metricsResult.reason);
      state.metrics = [];
    }
    state.stdout = stdoutResult.status === "fulfilled" ? stdoutResult.value : "";
    state.stderr = stderrResult.status === "fulfilled" ? stderrResult.value : "";
    errors.stdout = stdoutResult.status === "rejected" ? errorMessage(stdoutResult.reason) : null;
    errors.stderr = stderrResult.status === "rejected" ? errorMessage(stderrResult.reason) : null;
    state.detailErrors = errors;
    publishFeedLogs(state.stdout, state.stderr, {
      stdout: errors.stdout,
      stderr: errors.stderr,
    });
  }

  async function checkEnvironment(candidate: string | null = null): Promise<void> {
    if (adapter.kind === "unavailable" || state.config?.runnerKind !== "python") {
      return;
    }
    const token = ++environmentToken;
    const root = state.projectRoot;
    const experiment = state.config.experimentId;
    state.environmentPhase = "checking";
    state.environmentError = null;
    try {
      const view = await adapter.checkEnvironment(candidate);
      if (disposed || token !== environmentToken || root !== state.projectRoot || experiment !== state.config?.experimentId) return;
      if (candidate === null) state.environment = view;
      else state.candidateEnvironment = view;
      state.environmentPhase = "checked";
    } catch (cause) {
      if (disposed || token !== environmentToken || root !== state.projectRoot) return;
      state.environmentError = errorMessage(cause);
      state.environmentPhase = "checked";
    }
  }

  async function configureInterpreter(path: string): Promise<void> {
    if (adapter.kind === "unavailable" || !state.config) return;
    const token = ++environmentToken;
    const root = state.projectRoot;
    state.environmentPhase = "checking";
    state.environmentError = null;
    try {
      if (!path.trim()) {
        await adapter.setInterpreter(null);
        if (disposed || token !== environmentToken || root !== state.projectRoot) return;
        state.environment = await adapter.checkEnvironment(null);
        if (disposed || token !== environmentToken || root !== state.projectRoot) return;
        state.candidateEnvironment = null;
        state.environmentDirty = false;
        state.environmentPhase = "checked";
        return;
      }
      const candidate = await adapter.checkEnvironment(path);
      if (disposed || token !== environmentToken || root !== state.projectRoot) return;
      state.candidateEnvironment = candidate;
      if (["path_invalid", "not_runnable", "check_failed"].includes(candidate.state)) {
        state.environmentPhase = "checked";
        return;
      }
      await adapter.setInterpreter(path);
      if (disposed || token !== environmentToken || root !== state.projectRoot) return;
      state.environment = candidate;
      state.candidateEnvironment = null;
      state.environmentDirty = false;
      state.environmentPhase = "checked";
    } catch (cause) {
      if (disposed || token !== environmentToken || root !== state.projectRoot) return;
      state.environmentError = errorMessage(cause);
      state.environmentPhase = "checked";
    }
  }

  async function pickInterpreter(): Promise<string | null> {
    if (adapter.kind === "unavailable") return null;
    try {
      return await adapter.pickInterpreter();
    } catch (cause) {
      state.environmentError = errorMessage(cause);
      return null;
    }
  }

  function markInterpreterDraft(path: string): void {
    const saved = state.environment?.interpreter?.path ?? "";
    state.environmentDirty = path.trim() !== saved;
  }

  async function retryDetails(): Promise<void> {
    const run = state.run;
    if (!run || state.detailLoading) {
      return;
    }
    await loadDetails(run);
  }

  function clearPollTimer(): void {
    if (pollTimer !== undefined) {
      clearTimeout(pollTimer);
      pollTimer = undefined;
    }
  }

  function schedulePoll(runId: string | null = state.run?.id ?? null): void {
    clearPollTimer();
    if (!runId) {
      pollRunId = null;
      return;
    }
    // A different run starts a fresh backoff; the same run keeps growing it.
    if (pollRunId !== runId) {
      pollFailures = 0;
    }
    pollRunId = runId;
    const multiplier = pollFailures > 0 ? Math.min(2 ** pollFailures, 16) : 1;
    pollTimer = setTimeout(() => {
      void poll();
    }, pollIntervalMs * multiplier);
  }

  function stopPolling(): void {
    clearPollTimer();
    pollRunId = null;
    pollFailures = 0;
  }

  async function settleTerminalSnapshot(runId: string): Promise<void> {
    if (!liveEventBuffers.has(runId) || snapshotComplete.has(runId)) {
      return;
    }
    const root = state.projectRoot;
    try {
      const snapshot = await adapter.getEvents(runId, 0);
      if (disposed || root !== state.projectRoot || pollRunId !== runId) {
        return;
      }
      const buffer = liveEventBuffers.get(runId) ?? [];
      if (!snapshotCoversBuffer(snapshot, buffer)) {
        return;
      }
      snapshotComplete.add(runId);
      liveEventBuffers.delete(runId);
    } catch {
      // The live buffer is the only complete copy; keep it for a later retry.
    }
  }

  async function poll(): Promise<void> {
    const runId = pollRunId;
    if (!runId) {
      return;
    }
    const tracked =
      state.run?.id === runId
        ? state.run
        : state.runs.find((item) => item.id === runId) ?? null;
    if (!tracked) {
      stopPolling();
      return;
    }
    if (!isActiveStatus(tracked.status)) {
      await settleTerminalSnapshot(runId);
      if (pollRunId === runId) stopPolling();
      return;
    }
    const root = state.projectRoot;
    try {
      const updated = await adapter.getRun(runId);
      if (disposed || root !== state.projectRoot || pollRunId !== runId) {
        return;
      }
      pollFailures = 0;
      if (pollError !== null && state.error === pollError) {
        state.error = null;
      }
      pollError = null;
      state.runs = state.runs.map((item) =>
        item.id === updated.id ? updated : item,
      );
      if (isActiveStatus(updated.status)) {
        if (state.run?.id === runId) {
          state.run = updated;
          publishFeedRun(updated);
        }
        schedulePoll(runId);
      } else if (state.run?.id === runId) {
        stopPolling();
        state.run = updated;
        publishFeedRun(updated);
        await loadDetails(updated);
      } else {
        await settleTerminalSnapshot(runId);
        if (pollRunId === runId) stopPolling();
      }
    } catch (cause) {
      if (disposed || root !== state.projectRoot || pollRunId !== runId) {
        return;
      }
      const reason = errorMessage(cause);
      pollError =
        state.run?.id === runId ? reason : `运行 ${runId} 状态读取失败：${reason}`;
      state.error = pollError;
      pollFailures += 1;
      // Keep retrying with a capped exponential delay while the run is
      // active: a transient failure must never leave the run stuck active
      // forever, and there is no retry cap to give up at. Refresh() also
      // re-reads listRuns and resets the backoff.
      schedulePoll(runId);
    }
  }

  async function previewArtifact(artifact: ExperimentArtifact): Promise<void> {
    if (!isPreviewableArtifact(artifact) || !state.run) {
      return;
    }
    const token = ++previewToken;
    const runId = state.run.id;
    const root = state.projectRoot;
    const current = () => !disposed && previewToken === token && state.projectRoot === root && state.run?.id === runId;
    state.preview = null;
    state.previewLoading = true;
    state.error = null;
    try {
      const dataUrl = await adapter.readArtifact(runId, artifact.name);
      if (current()) state.preview = { name: artifact.name, dataUrl };
    } catch (cause) {
      if (current()) state.error = errorMessage(cause);
    } finally {
      if (current()) state.previewLoading = false;
    }
  }

  function closePreview(): void {
    previewToken++;
    state.preview = null;
    state.previewLoading = false;
  }

  function resetArtifactView(): void {
    closePreview();
    exportToken++;
    state.exportedPath = null;
  }

  async function exportArtifact(artifact: ExperimentArtifact): Promise<void> {
    if (!state.run) {
      return;
    }
    const runId = state.run.id;
    const token = ++exportToken;
    const current = () => !disposed && token === exportToken && state.run?.id === runId;
    state.error = null;
    state.exportedPath = null;
    try {
      const destination = await adapter.exportArtifact(runId, artifact.name);
      if (destination && current()) state.exportedPath = destination;
    } catch (cause) {
      if (current()) state.error = errorMessage(cause);
    }
  }

  function appendLiveEvent(runId: string, event: ExperimentEvent): void {
    if (!snapshotComplete.has(runId)) {
      const buffer = liveEventBuffers.get(runId) ?? [];
      if (buffer.some((existing) => existing.seq === event.seq)) {
        return;
      }
      let next = [...buffer, event].sort((left, right) => left.seq - right.seq);
      if (next.length > LIVE_EVENT_LIMIT) {
        const dropped = next.length - LIVE_EVENT_LIMIT;
        next = next.slice(dropped);
        recordDropped(runId, dropped);
      }
      liveEventBuffers.set(runId, next);
    }
    if (state.run?.id !== runId) {
      return;
    }
    if (!state.events.some((existing) => existing.seq === event.seq)) {
      state.events = [...state.events, event].sort(
        (left, right) => left.seq - right.seq,
      );
      if (state.events.length > LIVE_EVENT_LIMIT) {
        const dropped = state.events.length - LIVE_EVENT_LIMIT;
        state.events = state.events.slice(-LIVE_EVENT_LIMIT);
        recordDropped(runId, dropped);
      }
    }
    appendFeedEvent(event);
  }

  function clearError(): void {
    state.error = null;
  }

  function dispose(): void {
    disposed = true;
    resetArtifactView();
    loadToken += 1;
    detailToken += 1;
    stopPolling();
    liveEventBuffers.clear();
    snapshotComplete.clear();
    liveStartToken += 1;
  }

  return {
    state,
    parameters,
    activeRun,
    runningRun,
    checkEnvironment,
    configureInterpreter,
    markInterpreterDraft,
    pickInterpreter,
    runDisabledReason,
    canRun,
    interfaceMissing,
    start,
    setTab,
    updateDraft,
    selectInput,
    submit,
    cancel,
    selectRun,
    retryDetails,
    refresh,
    previewArtifact,
    closePreview,
    exportArtifact,
    clearError,
    dispose,
  };
}

export function experimentDurationLabel(run: ExperimentRun): string | null {
  return formatRunDuration(run);
}
