import {
  computed,
  reactive,
  shallowRef,
  watch,
  type ComputedRef,
  type InjectionKey,
} from "vue";
import { ApplyRefreshError, errorMessage, WorkspaceRefreshError } from "../lib/errors";
import { basename } from "../lib/files";
import type {
  AgentCatalog,
  AgentChange,
  AgentConfigSelection,
  AgentModel,
  AgentRuntimeCapabilities,
  AgentRuntimeSettings,
  AppliedAgentChange,
  AppSettings,
  Bridge,
  LocalAgent,
  PermissionRequest,
} from "../lib/types";
import {
  appendNotice,
  appendText,
  applyChange,
  applyToolEvent,
  applyPermission,
  buildAgentPrompt,
  emptyTurn,
  finishTurn,
  messageFromTurn,
  parseChange,
  parsePermission,
  parseToolEvent,
  resolvePermission,
  restoreMessages,
  userMessage,
  type AgentContext,
  type AgentMessage,
  type AgentPromptContext,
  type AgentTurn,
} from "./agentTranscript";
import type { WorkspaceApi } from "./useWorkspace";

export type { AgentContext, AgentMessage } from "./agentTranscript";

export type AgentSettingsSection =
  | "connection"
  | "model"
  | "reasoning"
  | "advanced";

export interface AgentSessionState {
  messages: AgentMessage[];
  live: AgentTurn | null;
  prompt: string;
  running: boolean;
  permission: PermissionRequest | null;
  permissionBusy: boolean;
  error: string | null;
  historyWarning: string | null;
  historyWarningDetail: string | null;
  connected: boolean;
  sendFailed: boolean;
  settings: AppSettings | null;
  settingsOpen: boolean;
  settingsSection: AgentSettingsSection;
  settingsLoading: boolean;
  settingsSaving: boolean;
  permissionSaving: boolean;
  localAgents: LocalAgent[];
  agentModels: AgentModel[];
  agentModelsLoading: boolean;
  agentModelsError: string | null;
  agentModelsFetched: boolean;
  runtimeCapabilities: AgentRuntimeCapabilities[];
  runtimeSettings: AgentRuntimeSettings | null;
  agentCatalog: AgentCatalog | null;
  agentCatalogLoading: boolean;
  agentCatalogError: string | null;
}

export interface AgentSessionApi {
  state: AgentSessionState;
  configured: ComputedRef<boolean>;
  label: ComputedRef<string>;
  runtimeLabel: ComputedRef<string>;
  context: ComputedRef<AgentContext>;
  send(options?: { partition: (text: string) => number }): Promise<void>;
  stop(): Promise<void>;
  respond(optionId: string): Promise<void>;
  clear(): void;
  dismissError(): void;
  dismissHistoryWarning(): void;
  canCopyHistoryRaw: ComputedRef<boolean>;
  historyReplacementRequired: ComputedRef<boolean>;
  copyHistoryRaw(): Promise<boolean>;
  openSettings(section?: AgentSettingsSection | Event): void;
  closeSettings(): void;
  saveSettings(
    program: string,
    args: string[],
    runtime: string,
    model: string,
    reasoning?: string | null,
    config?: AgentConfigSelection[],
  ): Promise<void>;
  setPermission(permission: string): Promise<void>;
  applyAgentFileChange(
    change: AgentChange,
    options?: { refreshOnly?: boolean },
  ): Promise<AppliedAgentChange>;
  sessionRoot: string;
  refreshAgents(scan?: boolean): Promise<void>;
  refreshModels(runtime: string, program: string, args: string[]): Promise<void>;
  refreshCatalog(
    runtime: string,
    program: string,
    args: string[],
    model: string | null,
  ): Promise<void>;
  loadRuntimeSettings(runtime: string): Promise<AgentRuntimeSettings | null>;
  loadCapabilities(): Promise<void>;
  clearModels(): void;
  dispose(): void;
}

export const AgentSessionKey: InjectionKey<AgentSessionApi> = Symbol("agent-session");

const RUNTIME_LABELS: Record<string, string> = {
  acp: "自定义 ACP",
  codex: "Codex CLI",
  "codex-app-server": "Codex app-server",
  claude: "Claude CLI",
  opencode: "OpenCode",
  kimi: "Kimi",
  gemini: "Gemini CLI",
  qwen: "Qwen Code",
  copilot: "GitHub Copilot",
  goose: "Goose",
  droid: "Factory Droid",
  cline: "Cline",
  cursor: "Cursor CLI",
  pi: "Pi CLI",
};

export const AGENT_RUNTIMES = Object.entries(RUNTIME_LABELS).map(
  ([id, label]) => ({ id, label }),
);

// Keep the newest contiguous messages that fit in the JSON budget (UTF-16
// code units). If the newest alone does not fit, leave the prior save intact.
export const AGENT_HISTORY_CHAR_BUDGET = 200_000;

export function useAgentSession(
  bridge: Bridge,
  workspace: WorkspaceApi,
): AgentSessionApi {
  const state = reactive<AgentSessionState>({
    messages: [],
    live: null,
    prompt: "",
    running: false,
    permission: null,
    permissionBusy: false,
    error: null,
    historyWarning: null,
    historyWarningDetail: null,
    connected: false,
    sendFailed: false,
    settings: null,
    settingsOpen: false,
    settingsSection: "connection",
    settingsLoading: false,
    settingsSaving: false,
    permissionSaving: false,
    localAgents: [],
    agentModels: [],
    agentModelsLoading: false,
    agentModelsError: null,
    agentModelsFetched: false,
    runtimeCapabilities: [],
    runtimeSettings: null,
    agentCatalog: null,
    agentCatalogLoading: false,
    agentCatalogError: null,
  });
  let modelRequest = 0;
  let activeRuntimeSettingsRequest = 0;
  // The read that currently owns settingsLoading. A save can advance
  // activeRuntimeSettingsRequest without starting another settings read, so
  // the loading flag follows its own owner instead of the error token.
  let settingsLoadingRequest = 0;
  // Set by dispose(). A reply can settle after the owning view unmounted and
  // its history watcher stopped, so the continuation persists explicitly.
  let disposed = false;

  let nextId = 1;
  // Capture the project at session creation: a project switch swaps workspace
  // state before the old view unmounts, and history must stay with its project.
  const sessionRoot = workspace.state.project?.root ?? "";
  const storageKey = `heron.agent.history.v1:${sessionRoot || "project"}`;
  const backupKey = `heron.agent.history.backup.v1:${sessionRoot || "project"}`;
  let historyWarningKind: "load" | "save" | "trim" | null = null;
  let historyWriteBlocked = false;
  let historyBackedUp = false;
  let historyTrimWarned = false;
  let savedHistory = "[]";
  const historyRaw = shallowRef<string | null>(null);
  const historyRawCopied = shallowRef(false);
  const canCopyHistoryRaw = computed(() => historyRaw.value !== null);
  const historyReplacementRequired = computed(
    () => historyRaw.value !== null && !historyRawCopied.value,
  );
  const configured = computed(() => Boolean(state.settings?.agentProgram));
  const label = computed(() =>
    state.settings?.agentProgram
      ? basename(state.settings.agentProgram)
      : "未配置",
  );
  const runtimeLabel = computed(
    () =>
      RUNTIME_LABELS[state.settings?.agentRuntime ?? ""] ??
      state.settings?.agentRuntime ??
      "本地 Agent",
  );

  const context = computed<AgentContext>(() => {
    const project = workspace.state.project;
    const filePath = workspace.state.file?.path ?? workspace.state.selectedPath;
    const selection = workspace.state.codeSelection;
    const selectionText = selection?.text ?? "";
    return {
      projectName: project?.name ?? "未打开项目",
      projectRoot: project?.root ?? "",
      filePath,
      fileLabel: filePath ? basename(filePath) : "未选择文件",
      startLine: selection?.startLine ?? null,
      endLine: selection?.endLine ?? null,
      selectionText,
      selectionChars: selectionText.length,
      theoryPath: workspace.state.theoryPath,
    };
  });

  function setHistoryWarning(
    kind: "load" | "save" | "trim",
    text: string,
  ) {
    historyWarningKind = kind;
    state.historyWarning = text;
  }

  function backupUnreadableHistory(raw: string): boolean {
    try {
      const storage = window.localStorage;
      const existing = storage.getItem(backupKey);
      if (existing !== null) {
        return existing === raw;
      }
      storage.setItem(backupKey, raw);
      return true;
    } catch {
      return false;
    }
  }

  function reportUnreadableHistory(raw: string, reason: string) {
    const backedUp = backupUnreadableHistory(raw);
    historyWriteBlocked = !backedUp;
    historyBackedUp = backedUp;
    historyRaw.value = backedUp ? null : raw;
    state.historyWarningDetail = `${backupKey} · ${sessionRoot}`;
    setHistoryWarning(
      "load",
      backedUp
        ? `本地 Agent 历史记录损坏：${reason}。原始内容已备份。`
        : `本地 Agent 历史记录损坏：${reason}。无法备份原始内容，历史保存已暂停。复制成功后关闭提示，即可恢复保存。`,
    );
  }

  function restoreHistory(messages: AgentMessage[]) {
    state.messages = messages;
    nextId = messages.reduce((max, message) => Math.max(max, message.id), 0) + 1;
  }

  function loadHistory() {
    let raw: string | null = null;
    try {
      raw = window.localStorage.getItem(storageKey);
    } catch (cause) {
      historyWriteBlocked = true;
      setHistoryWarning(
        "load",
        `无法读取本地 Agent 历史记录：${errorMessage(cause)}。当前对话仍可使用，本次打开项目期间将暂停保存历史记录。`,
      );
      return;
    }
    if (raw === null) {
      return;
    }
    let parsed: unknown;
    try {
      parsed = JSON.parse(raw);
    } catch {
      reportUnreadableHistory(raw, "不是有效的 JSON");
      return;
    }
    if (!Array.isArray(parsed)) {
      reportUnreadableHistory(raw, "不是消息列表");
      return;
    }
    const messages = restoreMessages(parsed);
    if (parsed.length > 0 && messages.length === 0) {
      reportUnreadableHistory(raw, "没有可恢复的消息");
      return;
    }
    restoreHistory(messages);
    savedHistory = raw;
    if (messages.length < parsed.length) {
      reportUnreadableHistory(raw, `有 ${parsed.length - messages.length} 条无法恢复，已跳过`);
    }
  }

  function serializeHistory(messages: AgentMessage[]): { text: string; kept: number } | null {
    const parts: string[] = [];
    let chars = 2; // "[]"
    // Stop at the first message that does not fit, keeping the newest suffix.
    for (let index = messages.length - 1; index >= 0; index -= 1) {
      const json = JSON.stringify(messages[index]);
      const size = json.length + (parts.length > 0 ? 1 : 0); // comma
      if (chars + size > AGENT_HISTORY_CHAR_BUDGET) {
        if (parts.length === 0) {
          return null;
        }
        break;
      }
      chars += size;
      parts.push(json);
    }
    parts.reverse();
    return { text: `[${parts.join(",")}]`, kept: parts.length };
  }

  function historySaveFailure(cause: unknown): string {
    const text = errorMessage(cause);
    if (/quota/i.test(text)) {
      return "本地存储空间不足（quota exceeded）";
    }
    return text.split(storageKey).join("当前项目历史记录").split(sessionRoot || "\u0000").join("当前项目");
  }

  function saveHistory(force = false) {
    if (historyWriteBlocked) {
      return;
    }
    let serialized: ReturnType<typeof serializeHistory>;
    try {
      serialized = serializeHistory(state.messages);
    } catch (cause) {
      setHistoryWarning(
        "save",
        `Agent 历史记录无法保存：${errorMessage(cause)}。对话仍在当前窗口中继续，但重新打开项目后可能丢失。`,
      );
      return;
    }
    if (serialized === null) {
      setHistoryWarning(
        "save",
        `最新一条消息超过本地历史记录的 ${AGENT_HISTORY_CHAR_BUDGET.toLocaleString("zh-CN")} 字符上限，本次未更新历史。已保存的记录保持原样，最新消息仍可在当前窗口查看。`,
      );
      return;
    }
    if (force || serialized.text !== savedHistory) {
      try {
        window.localStorage.setItem(storageKey, serialized.text);
      } catch (cause) {
        state.historyWarningDetail = `存储键 ${storageKey} · 项目 ${sessionRoot}`;
        setHistoryWarning(
          "save",
          `Agent 历史记录保存失败：${historySaveFailure(cause)}。对话仍在当前窗口中继续，但重新打开项目后可能丢失。`,
        );
        return;
      }
      savedHistory = serialized.text;
    }
    if (historyWarningKind === "save" || historyWarningKind === "load") {
      historyWarningKind = null;
      state.historyWarning = null;
      state.historyWarningDetail = null;
    }
    const dropped = state.messages.length - serialized.kept;
    if (dropped > 0 && !historyTrimWarned) {
      historyTrimWarned = true;
      setHistoryWarning(
        "trim",
        `本地历史保存有大小上限，已只保留最近 ${serialized.kept} 条消息；更早的对话仍保留在当前窗口中，但重新打开项目后不再显示。`,
      );
    }
  }

  function dismissHistoryWarning() {
    if (historyReplacementRequired.value) {
      return;
    }
    const recovering = historyBackedUp || historyRawCopied.value;
    if (historyRawCopied.value) {
      historyWriteBlocked = false;
      historyRaw.value = null;
      historyRawCopied.value = false;
    }
    historyWarningKind = null;
    state.historyWarning = null;
    state.historyWarningDetail = null;
    if (recovering) {
      // The raw value is safe in the backup (or the clipboard), so replace the
      // malformed primary with a valid value. The backup key is never touched.
      saveHistory(true);
      if (historyWarningKind === null) {
        historyBackedUp = false;
      }
    }
  }

  async function copyHistoryRaw(): Promise<boolean> {
    if (historyRaw.value === null) {
      return false;
    }
    try {
      if (bridge.copyText) {
        await bridge.copyText(historyRaw.value);
      } else {
        await navigator.clipboard.writeText(historyRaw.value);
      }
      historyRawCopied.value = true;
      return true;
    } catch {
      historyRawCopied.value = false;
      return false;
    }
  }

  async function loadSettings() {
    const request = ++activeRuntimeSettingsRequest;
    settingsLoadingRequest = request;
    state.settingsLoading = true;
    try {
      const settings = await bridge.getSettings();
      if (request !== activeRuntimeSettingsRequest) return;
      state.settings = settings;
      if (settings.agentRuntime) {
        void loadRuntimeSettings(settings.agentRuntime).then((saved) => {
          if (request !== activeRuntimeSettingsRequest) return;
          if (saved) state.runtimeSettings = saved;
          else state.error = "无法读取当前运行时的已保存设置。";
        });
      }
    } catch (cause) {
      // A save or a newer load superseded this read; its failure must not
      // surface over the settings that replaced it.
      if (request !== activeRuntimeSettingsRequest) return;
      state.error = errorMessage(cause);
    } finally {
      if (settingsLoadingRequest === request) {
        state.settingsLoading = false;
      }
    }
  }

  async function refreshAgents(scan = false) {
    try {
      state.localAgents = await bridge.listLocalAgents(scan);
    } catch {
      state.localAgents = [];
    }
  }

  async function refreshCatalog(
    runtime: string,
    program: string,
    args: string[],
    model: string | null,
  ) {
    const request = ++modelRequest;
    state.agentModels = [];
    state.agentModelsError = null;
    state.agentModelsFetched = false;
    state.agentCatalog = null;
    state.agentCatalogError = null;
    if (!program.trim()) {
      state.agentModelsLoading = false;
      state.agentCatalogLoading = false;
      return;
    }
    state.agentModelsLoading = true;
    state.agentCatalogLoading = true;
    try {
      const catalog = await bridge.listAgentCatalog(
        runtime,
        program,
        args,
        model,
      );
      if (request !== modelRequest) {
        return;
      }
      state.agentCatalog = catalog;
      state.agentModels = catalog.models;
      state.agentModelsFetched = true;
      state.agentModelsError = catalog.discoveryError;
    } catch (cause) {
      if (request !== modelRequest) {
        return;
      }
      state.agentCatalogError = errorMessage(cause);
      state.agentModelsError = state.agentCatalogError;
    } finally {
      if (request === modelRequest) {
        state.agentModelsLoading = false;
        state.agentCatalogLoading = false;
      }
    }
  }

  async function refreshModels(
    runtime: string,
    program: string,
    args: string[],
  ) {
    await refreshCatalog(runtime, program, args, null);
  }

  async function loadCapabilities() {
    try {
      state.runtimeCapabilities = await bridge.listRuntimeCapabilities();
    } catch {
      state.runtimeCapabilities = [];
    }
  }

  async function loadRuntimeSettings(
    runtime: string,
  ): Promise<AgentRuntimeSettings | null> {
    try {
      return await bridge.getAgentSettings(runtime);
    } catch {
      return null;
    }
  }

  function clearModels() {
    modelRequest += 1;
    state.agentModels = [];
    state.agentModelsError = null;
    state.agentModelsLoading = false;
    state.agentModelsFetched = false;
    state.agentCatalog = null;
    state.agentCatalogError = null;
    state.agentCatalogLoading = false;
  }

  function dismissError() {
    state.error = null;
    state.sendFailed = false;
  }

  async function send(options?: { partition: (text: string) => number }) {
    const question = state.prompt.trim();
    if (!question || state.running) {
      return;
    }
    if (!configured.value) {
      state.error = "请先配置一个本地 Agent。";
      state.settingsOpen = true;
      return;
    }
    const snapshot: AgentPromptContext = { ...context.value };
    const message = userMessage(nextId++, question);
    if (options?.partition) message.task = { kind: "partition", status: "pending" };
    state.messages.push(message);
    state.prompt = "";
    state.running = true;
    state.live = emptyTurn();
    if (options?.partition) state.live.task = { kind: "partition", status: "pending" };
    state.permission = null;
    state.error = null;
    state.sendFailed = false;
    try {
      const result = await bridge.runProjectAgent(
        buildAgentPrompt(snapshot, question),
        (event) => {
          const live = state.live;
          if (!live) {
            return;
          }
          if (event.kind === "text") {
            appendText(live, event.value);
          } else if (event.kind === "notice") {
            appendNotice(live, event.value);
          } else if (event.kind === "tool") {
            const tool = parseToolEvent(event.value);
            if (tool) {
              applyToolEvent(live, tool);
            } else {
              appendNotice(live, "Agent 返回了无法解析的工具事件。", true);
            }
          } else if (event.kind === "diff") {
            const change = parseChange(event.value);
            if (change) {
              applyChange(live, change);
            } else {
              appendNotice(live, "Agent 返回了无法解析的修改内容。", true);
            }
          } else if (event.kind === "permission") {
            const request = parsePermission(event.value);
            if (request) {
              state.permission = request;
              applyPermission(live, request);
            } else {
              appendNotice(live, "Agent 发来了一个无法解析的权限请求。", true);
            }
          }
        },
      );
      const live = state.live;
      if (live) {
        finishTurn(live, result);
        const cancelled = result.stopReason === "Cancelled";
        if (cancelled) {
          appendNotice(live, "会话已停止。");
        } else if (live.blocks.length === 0) {
          appendNotice(live, "Agent 结束了会话，但没有返回文本。");
        }
        if (live.task && options?.partition) {
          const count = cancelled ? 0 : options.partition(live.text);
          live.task = count > 0
            ? { kind: "partition", status: "success", count }
            : { kind: "partition", status: "failed" };
        }
        state.messages.push(messageFromTurn(nextId++, live));
        state.live = null;
        state.connected = !cancelled;
        if (disposed) {
          saveHistory();
        }
      } else {
        state.connected = true;
      }
    } catch (cause) {
      const message = errorMessage(cause);
      state.error = message;
      state.connected = false;
      state.sendFailed = true;
      const live = state.live;
      if (live && (live.blocks.length > 0 || live.task)) {
        appendNotice(live, `会话失败：${message}`, true);
        if (live.task) live.task = { kind: "partition", status: "failed" };
        state.messages.push(messageFromTurn(nextId++, live));
        if (disposed) {
          saveHistory();
        }
      }
      state.live = null;
    } finally {
      state.running = false;
      state.permission = null;
    }
  }

  async function stop() {
    try {
      await bridge.cancelAgent();
    } catch (cause) {
      state.error = errorMessage(cause);
    }
  }

  async function respond(optionId: string) {
    const request = state.permission;
    if (!request) {
      return;
    }
    state.permissionBusy = true;
    try {
      await bridge.respondPermission(request.id, optionId);
      if (state.live) {
        resolvePermission(state.live, request, optionId);
      }
      state.permission = null;
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      state.permissionBusy = false;
    }
  }

  function applyRefreshFailure(
    cause: unknown,
    path: string,
    created: boolean,
    retryable = true,
  ): ApplyRefreshError {
    const phase = cause instanceof WorkspaceRefreshError ? cause.phase : "tree";
    return new ApplyRefreshError(
      errorMessage(cause),
      { path, created, phase, retryable, cause },
    );
  }

  async function refreshWrittenFile(path: string, created: boolean): Promise<void> {
    const root = sessionRoot;
    const selected = workspace.state.selectedPath === path;
    try {
      await workspace.refresh({ throwOnError: true });
    } catch (cause) {
      throw applyRefreshFailure(cause, path, created);
    }
    if (workspace.state.project?.root !== root) {
      throw new ApplyRefreshError(
        "已写入原项目，但项目已切换，未刷新当前工作区",
        { path, created, phase: "project", retryable: false },
      );
    }
    try {
      if (created) {
        workspace.selectCode(path);
        await workspace.reloadCode(path, { throwOnError: true });
      } else if (selected) {
        await workspace.reloadCode(path, { throwOnError: true });
      }
    } catch (cause) {
      throw applyRefreshFailure(cause, path, created);
    }
  }

  async function applyAgentFileChange(
    change: AgentChange,
    options?: { refreshOnly?: boolean },
  ): Promise<AppliedAgentChange> {
    const root = sessionRoot;
    if (!root || workspace.state.project?.root !== root) {
      throw new ApplyRefreshError("项目已切换，不能应用旧会话的修改", {
        path: change.path,
        created: change.created === true,
        phase: "project",
        retryable: false,
      });
    }
    if (options?.refreshOnly) {
      if (change.applied !== true) {
        throw new Error("这条修改尚未写入，不能只重试刷新");
      }
      const created = change.created === true;
      await refreshWrittenFile(change.path, created);
      return { path: change.path, created };
    }
    if (!bridge.applyAgentChange) throw new Error("当前环境不支持应用 Agent 修改");
    const result = await bridge.applyAgentChange(root, change.path, change.oldText, change.newText);
    change.applied = true;
    change.created = result.created;
    // The applied/created flags are the only message-content changes after a
    // turn is stored, so persist them explicitly; the history watcher follows
    // message count and ids.
    saveHistory();
    if (workspace.state.project?.root !== root) {
      throw new ApplyRefreshError(
        "已写入原项目，但项目已切换，未刷新当前工作区",
        { path: result.path, created: result.created, phase: "project", retryable: false },
      );
    }
    await refreshWrittenFile(result.path, result.created);
    return result;
  }

  async function setPermission(permission: string) {
    if (permission === state.settings?.agentPermission) {
      return;
    }
    state.permissionSaving = true;
    state.error = null;
    try {
      state.settings = await bridge.updateAgentPermission(permission);
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      state.permissionSaving = false;
    }
  }

  function clear() {
    if (state.running || state.live) {
      state.error = "请先停止当前回复，再清空对话。";
      return;
    }
    state.messages = [];
    state.live = null;
    state.permission = null;
    state.error = null;
    state.sendFailed = false;
    if (historyWarningKind === "trim") {
      historyWarningKind = null;
      state.historyWarning = null;
    }
    historyTrimWarned = false;
    saveHistory();
    void bridge.resetAgentSession?.().catch((cause) => {
      state.error = errorMessage(cause);
    });
  }

  function openSettings(section?: AgentSettingsSection | Event) {
    state.settingsSection =
      typeof section === "string" ? section : "connection";
    state.settingsOpen = true;
    void refreshAgents();
  }

  function closeSettings() {
    state.settingsOpen = false;
  }

  async function saveSettings(
    program: string,
    args: string[],
    runtime: string,
    model: string,
    reasoning: string | null = null,
    config: AgentConfigSelection[] = [],
  ) {
    state.settingsSaving = true;
    state.error = null;
    try {
      const previousRuntime = state.settings?.agentRuntime ?? "";
      const capability = state.runtimeCapabilities.find(
        (entry) => entry.runtime === runtime,
      );
      // Never send a value the selected runtime cannot understand. ACP reads
      // reasoning from the session config options, not the native field. Until
      // capabilities have loaded, send both and let the backend validate.
      const source = capability?.reasoning.source;
      const reasoningValue =
        !capability ||
        (capability.reasoning.state !== "unsupported" &&
          source !== "acp_session" &&
          source !== "none")
          ? reasoning?.trim() || null
          : null;
      const configValue =
        !capability || source === "acp_session" ? config : [];
      const saved = await bridge.updateAgentSettings(runtime, {
        runtime,
        program: program.trim() ? program.trim() : null,
        args,
        model: model.trim() ? model.trim() : null,
        reasoning: reasoningValue,
        config: configValue,
      });
      ++activeRuntimeSettingsRequest;
      state.runtimeSettings = saved;
      if (runtime !== previousRuntime) {
        state.settings = await bridge.updateAgentRuntime(runtime);
      } else {
        state.settings = await bridge.getSettings();
      }
      state.connected = false;
      state.sendFailed = false;
      state.settingsOpen = false;
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      state.settingsSaving = false;
    }
  }

  loadHistory();
  void loadSettings();
  void loadCapabilities();
  // Message content is immutable after it is appended, except for a change's
  // applied flag, which saves explicitly in applyAgentFileChange. Every other
  // persistence-relevant mutation appends, clears, or restores messages and
  // changes this key, so the transcript is not re-serialized per token.
  watch(
    () =>
      `${state.messages.length}:${state.messages[0]?.id ?? 0}:${
        state.messages[state.messages.length - 1]?.id ?? 0
      }`,
    () => saveHistory(),
  );

  return {
    state,
    configured,
    label,
    runtimeLabel,
    context,
    send,
    stop,
    respond,
    clear,
    dismissError,
    dismissHistoryWarning,
    canCopyHistoryRaw,
    historyReplacementRequired,
    copyHistoryRaw,
    openSettings,
    closeSettings,
    saveSettings,
    setPermission,
    applyAgentFileChange,
    sessionRoot,
    refreshAgents,
    refreshModels,
    refreshCatalog,
    loadRuntimeSettings,
    loadCapabilities,
    clearModels,
    dispose() {
      disposed = true;
      if (state.running) {
        void bridge.cancelAgent().catch(() => undefined);
        const live = state.live;
        if (live && live.blocks.length > 0) {
          appendNotice(live, "项目已关闭，会话被取消。");
          state.messages.push(messageFromTurn(nextId++, live));
          state.live = null;
        }
        // With no visible blocks yet, leave the turn to the send continuation:
        // it merges the final result and persists it below, because the
        // component's history watcher stops when the view unmounts.
      }
      saveHistory();
    },
  };
}
