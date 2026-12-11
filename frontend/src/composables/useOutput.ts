import { computed, reactive, type ComputedRef, type InjectionKey } from "vue";

// The output panel keeps the newest entries only. Rendering is capped separately
// so a long build log cannot create an unbounded DOM.
export const MAX_OUTPUT_LOGS = 5000;
export const MAX_RENDERED_LOGS = 1500;
export const MIN_OUTPUT_HEIGHT = 120;
export const MAX_OUTPUT_HEIGHT = 520;
export const DEFAULT_OUTPUT_HEIGHT = 180;

const PREF_KEY_PREFIX = "heron.output.v1:";
const FLUSH_BATCH_SIZE = 120;
const FLUSH_DELAY_MS = 16;

export type OutputLevel = "info" | "warn" | "error";
export type OutputStream = "stdout" | "stderr";
export type OutputTab = "output" | "problems" | "artifacts";
export type ExecutorStatus = "unknown" | "ready" | "unavailable";
export type RunStatus =
  | "queued"
  | "running"
  | "succeeded"
  | "failed"
  | "cancelled"
  | "interrupted";
export type OutputTone = "idle" | "active" | "ok" | "warn" | "error";

export interface OutputLogEntry {
  seq: number;
  // Epoch milliseconds.
  time: number;
  level: OutputLevel;
  source: string;
  text: string;
}

export interface OutputArtifact {
  name: string;
  path: string;
  size: number | null;
  sha256: string | null;
  runId: string;
  projectRoot: string;
}

export interface OutputRun {
  id: string;
  projectRoot: string;
  projectName: string;
  label: string | null;
  status: RunStatus;
  exitCode: number | null;
  error: string | null;
  // Epoch milliseconds.
  startedAt: number;
  finishedAt: number | null;
}

export interface OutputExecutor {
  status: ExecutorStatus;
  detail: string;
}

export interface OutputState {
  projectRoot: string;
  projectName: string;
  collapsed: boolean;
  height: number;
  tab: OutputTab;
  executor: OutputExecutor;
  run: OutputRun | null;
  logs: OutputLogEntry[];
  droppedLogs: number;
  artifacts: OutputArtifact[];
}

export interface OutputStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

export interface OutputStoreOptions {
  storage?: OutputStorage | null;
  now?: () => number;
}

export interface BeginRunInput {
  id: string;
  label?: string | null;
  projectName?: string;
  startedAt?: number;
}

export interface FinishRunInput {
  status: Exclude<RunStatus, "queued" | "running">;
  exitCode?: number | null;
  error?: string | null;
  finishedAt?: number;
}

export interface ArtifactInput {
  name: string;
  path: string;
  size?: number | null;
  sha256?: string | null;
  runId?: string;
  projectRoot?: string;
}

export interface OutputStore {
  state: OutputState;
  problems: ComputedRef<OutputLogEntry[]>;
  executionLabel: ComputedRef<string>;
  headerStatus: ComputedRef<string>;
  statusTone: ComputedRef<OutputTone>;
  setExecutor(status: ExecutorStatus, detail?: string): void;
  beginRun(input: BeginRunInput): OutputRun;
  setRunStatus(status: Extract<RunStatus, "queued" | "running">): void;
  append(entry: {
    level: OutputLevel;
    source: string;
    text: string;
    time?: number;
  }): void;
  appendStream(stream: OutputStream, chunk: string, time?: number): void;
  appendSystem(text: string, level?: OutputLevel, source?: string): void;
  removeLogs(predicate: (entry: OutputLogEntry) => boolean): void;
  flushNow(): void;
  finishRun(input: FinishRunInput): void;
  setArtifacts(items: readonly ArtifactInput[]): void;
  clear(): void;
  setCollapsed(collapsed: boolean): void;
  toggleCollapsed(): void;
  setHeight(height: number): void;
  setTab(tab: OutputTab): void;
  saveUiState(): void;
  toText(entries?: readonly OutputLogEntry[]): string;
}

const DEFAULT_EXECUTOR_DETAIL =
  "项目运行入口尚未接入：当前版本没有可用的实验执行器。接入后，运行日志、标准错误与产物会显示在这里。";

const RUN_STATUS_LABELS: Record<RunStatus, string> = {
  queued: "排队中",
  running: "运行中",
  succeeded: "成功",
  failed: "失败",
  cancelled: "已取消",
  interrupted: "已中断",
};

export function runStatusLabel(status: RunStatus): string {
  return RUN_STATUS_LABELS[status];
}

export function clampOutputHeight(height: number): number {
  if (!Number.isFinite(height)) {
    return DEFAULT_OUTPUT_HEIGHT;
  }
  return Math.min(
    MAX_OUTPUT_HEIGHT,
    Math.max(MIN_OUTPUT_HEIGHT, Math.round(height)),
  );
}

function pad(value: number, size = 2): string {
  return String(value).padStart(size, "0");
}

export function formatLogTime(time: number): string {
  const date = new Date(time);
  return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}.${pad(date.getMilliseconds(), 3)}`;
}

export function formatRunDuration(run: OutputRun): string {
  if (run.finishedAt === null || run.startedAt === 0) {
    return "—";
  }
  const seconds = Math.max(0, (run.finishedAt - run.startedAt) / 1000);
  if (seconds < 1) {
    return "<1 秒";
  }
  if (seconds < 60) {
    return `${seconds.toFixed(1)} 秒`;
  }
  const minutes = Math.floor(seconds / 60);
  return `${minutes} 分 ${Math.round(seconds % 60)} 秒`;
}

function defaultStorage(): OutputStorage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

function isOutputTab(value: unknown): value is OutputTab {
  return value === "output" || value === "problems" || value === "artifacts";
}

function loadPreferences(
  storage: OutputStorage | null,
  projectRoot: string,
): Pick<OutputState, "collapsed" | "height" | "tab"> {
  const fallback = {
    collapsed: true,
    height: DEFAULT_OUTPUT_HEIGHT,
    tab: "output" as OutputTab,
  };
  if (!storage) {
    return fallback;
  }
  try {
    const raw = storage.getItem(`${PREF_KEY_PREFIX}${projectRoot}`);
    if (!raw) {
      return fallback;
    }
    const parsed = JSON.parse(raw) as Partial<{
      collapsed: unknown;
      height: unknown;
      tab: unknown;
    }>;
    return {
      collapsed:
        typeof parsed.collapsed === "boolean"
          ? parsed.collapsed
          : fallback.collapsed,
      height:
        typeof parsed.height === "number"
          ? clampOutputHeight(parsed.height)
          : fallback.height,
      tab: isOutputTab(parsed.tab) ? parsed.tab : fallback.tab,
    };
  } catch {
    return fallback;
  }
}

export function createOutputStore(
  projectRoot: string,
  projectName = "",
  options: OutputStoreOptions = {},
): OutputStore {
  const storage =
    options.storage === undefined ? defaultStorage() : options.storage;
  const now = options.now ?? (() => Date.now());
  const preferences = loadPreferences(storage, projectRoot);

  const state = reactive<OutputState>({
    projectRoot,
    projectName,
    collapsed: preferences.collapsed,
    height: preferences.height,
    tab: preferences.tab,
    executor: {
      status: "unavailable",
      detail: DEFAULT_EXECUTOR_DETAIL,
    },
    run: null,
    logs: [],
    droppedLogs: 0,
    artifacts: [],
  });

  const buffers = new Map<OutputStream, string>();
  let queued: OutputLogEntry[] = [];
  let nextSeq = 1;
  let flushScheduled = false;

  function trimLogs() {
    const overflow = state.logs.length - MAX_OUTPUT_LOGS;
    if (overflow > 0) {
      state.logs.splice(0, overflow);
      state.droppedLogs += overflow;
    }
  }

  function pushEntries(entries: OutputLogEntry[]) {
    for (const entry of entries) {
      state.logs.push(entry);
    }
    trimLogs();
  }

  function drain(limit: number) {
    const batch = queued.slice(0, limit);
    queued = queued.slice(limit);
    pushEntries(batch);
  }

  function scheduleFlush() {
    if (flushScheduled || queued.length === 0) {
      return;
    }
    flushScheduled = true;
    setTimeout(() => {
      flushScheduled = false;
      drain(FLUSH_BATCH_SIZE);
      if (queued.length > 0) {
        scheduleFlush();
      }
    }, FLUSH_DELAY_MS);
  }

  function enqueue(level: OutputLevel, source: string, text: string, time: number) {
    queued.push({ seq: nextSeq, time, level, source, text });
    nextSeq += 1;
    // A producer can hand us a very large chunk at once. Bound the queue as
    // well as the retained log so memory stays predictable while rendering
    // catches up in batches.
    if (queued.length > MAX_OUTPUT_LOGS * 2) {
      const overflow = queued.length - MAX_OUTPUT_LOGS;
      queued.splice(0, overflow);
      state.droppedLogs += overflow;
    }
    scheduleFlush();
  }

  function enqueueText(
    level: OutputLevel,
    source: string,
    text: string,
    time: number,
  ) {
    const lines = text.replace(/\r\n/g, "\n").split("\n");
    if (lines.length > 1 && lines[lines.length - 1] === "") {
      lines.pop();
    }
    for (const line of lines) {
      enqueue(level, source, line, time);
    }
  }

  function flushNow() {
    drain(queued.length);
  }

  function finalizeBuffers(time: number) {
    for (const [stream, text] of buffers) {
      if (text.length > 0) {
        enqueue(stream === "stderr" ? "error" : "info", stream, text, time);
      }
    }
    buffers.clear();
  }

  function resetLogs() {
    state.logs.splice(0);
    state.droppedLogs = 0;
    queued = [];
    buffers.clear();
    nextSeq = 1;
  }

  const problems = computed<OutputLogEntry[]>(() => {
    const entries = state.logs.filter(
      (entry) => entry.level === "warn" || entry.level === "error",
    );
    const run = state.run;
    if (
      run?.status === "failed" &&
      run.error &&
      !entries.some((entry) => entry.text === run.error)
    ) {
      return [
        {
          seq: -1,
          time: run.finishedAt ?? run.startedAt,
          level: "error",
          source: "执行器",
          text: run.error,
        },
        ...entries,
      ];
    }
    return entries;
  });

  const statusTone = computed<OutputTone>(() => {
    const run = state.run;
    if (!run) {
      return "idle";
    }
    switch (run.status) {
      case "running":
      case "queued":
        return "active";
      case "succeeded":
        return "ok";
      case "failed":
        return "error";
      case "cancelled":
      case "interrupted":
        return "warn";
    }
  });

  const executionLabel = computed(() => {
    const run = state.run;
    if (!run) {
      return "未检测";
    }
    const label = runStatusLabel(run.status);
    if (
      (run.status === "failed" ||
        run.status === "cancelled" ||
        run.status === "interrupted") &&
      run.exitCode !== null
    ) {
      return `${label} · 退出 ${run.exitCode}`;
    }
    return label;
  });

  const headerStatus = computed(() => {
    const run = state.run;
    if (run) {
      return runStatusLabel(run.status);
    }
    if (state.executor.status === "unavailable") {
      return "未接入";
    }
    if (state.executor.status === "ready") {
      return "就绪";
    }
    return "未检测";
  });

  function saveUiState() {
    if (!storage) {
      return;
    }
    try {
      storage.setItem(
        `${PREF_KEY_PREFIX}${state.projectRoot}`,
        JSON.stringify({
          collapsed: state.collapsed,
          height: state.height,
          tab: state.tab,
        }),
      );
    } catch {
      // Preferences are optional; the panel still works without persistence.
    }
  }

  return {
    state,
    problems,
    executionLabel,
    headerStatus,
    statusTone,
    setExecutor(status, detail) {
      state.executor.status = status;
      state.executor.detail = detail ?? "";
    },
    beginRun(input) {
      resetLogs();
      state.artifacts = [];
      state.run = {
        id: input.id,
        projectRoot: state.projectRoot,
        projectName: input.projectName ?? state.projectName,
        label: input.label ?? null,
        status: "queued",
        exitCode: null,
        error: null,
        startedAt: input.startedAt ?? 0,
        finishedAt: null,
      };
      return state.run;
    },
    setRunStatus(status) {
      if (!state.run) {
        return;
      }
      state.run.status = status;
      if (status === "running" || status === "queued") {
        state.run.finishedAt = null;
      }
    },
    append(entry) {
      enqueueText(entry.level, entry.source, entry.text, entry.time ?? now());
    },
    appendStream(stream, chunk, time) {
      const stamp = time ?? now();
      const combined = `${buffers.get(stream) ?? ""}${chunk}`;
      const lines = combined.replace(/\r\n/g, "\n").split("\n");
      const remainder = lines.pop() ?? "";
      if (remainder.length > 0) {
        buffers.set(stream, remainder);
      } else {
        buffers.delete(stream);
      }
      const level: OutputLevel = stream === "stderr" ? "error" : "info";
      for (const line of lines) {
        enqueue(level, stream, line, stamp);
      }
    },
    appendSystem(text, level = "info", source = "执行器") {
      enqueueText(level, source, text, now());
    },
    // Drops rendered and still-queued entries that match; stream buffers keep
    // any partial line they have not turned into an entry yet.
    removeLogs(predicate) {
      state.logs = state.logs.filter((entry) => !predicate(entry));
      queued = queued.filter((entry) => !predicate(entry));
    },
    flushNow,
    finishRun(input) {
      const stamp = input.finishedAt ?? now();
      finalizeBuffers(stamp);
      flushNow();
      const run = state.run;
      if (!run) {
        return;
      }
      run.status = input.status;
      run.exitCode = input.exitCode ?? null;
      run.error = input.error ?? null;
      run.finishedAt = stamp;
      if (
        run.error &&
        !state.logs.some(
          (entry) => entry.level === "error" && entry.text === run.error,
        )
      ) {
        pushEntries([
          {
            seq: nextSeq,
            time: stamp,
            level: "error",
            source: "执行器",
            text: run.error,
          },
        ]);
        nextSeq += 1;
      }
    },
    setArtifacts(items) {
      const run = state.run;
      state.artifacts = items.map((item) => ({
        name: item.name,
        path: item.path,
        size: item.size ?? null,
        sha256: item.sha256 ?? null,
        runId: item.runId ?? run?.id ?? "",
        projectRoot: item.projectRoot ?? state.projectRoot,
      }));
    },
    clear() {
      resetLogs();
    },
    setCollapsed(collapsed) {
      state.collapsed = collapsed;
      saveUiState();
    },
    toggleCollapsed() {
      state.collapsed = !state.collapsed;
      saveUiState();
    },
    setHeight(height) {
      state.height = clampOutputHeight(height);
    },
    setTab(tab) {
      state.tab = tab;
      saveUiState();
    },
    saveUiState,
    toText(entries = state.logs) {
      return entries
        .map(
          (entry) =>
            `[${formatLogTime(entry.time)}] ${entry.level.toUpperCase()} ${entry.source}: ${entry.text}`,
        )
        .join("\n");
    },
  };
}

const stores = new Map<string, OutputStore>();

function outputStoreKey(projectRoot: string): string {
  const normalized = (projectRoot || ":unbound").replace(/\\/g, "/");
  // Windows paths are case-insensitive, so two case variants of the same
  // directory must reach one store. A drive-letter path identifies Windows;
  // POSIX paths stay case-sensitive.
  return /^[a-z]:\//i.test(normalized) ? normalized.toLowerCase() : normalized;
}

export function getOutputStore(projectRoot: string, projectName = ""): OutputStore {
  // Producers may pass a native Windows path while the workspace uses another
  // form; normalize the registry key so both reach the same project store.
  const key = outputStoreKey(projectRoot);
  let store = stores.get(key);
  if (!store) {
    store = createOutputStore(projectRoot, projectName);
    stores.set(key, store);
  } else if (projectName && store.state.projectName !== projectName) {
    store.state.projectName = projectName;
  }
  return store;
}

export function resetOutputStoreRegistry(): void {
  stores.clear();
}

export const OutputKey: InjectionKey<OutputStore> = Symbol("output");
