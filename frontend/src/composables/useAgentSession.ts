import { computed, reactive, watch, type ComputedRef, type InjectionKey } from "vue";
import { errorMessage } from "../lib/errors";
import { basename } from "../lib/files";
import type {
  AgentChange,
  AgentEvent,
  AgentResult,
  AppSettings,
  Bridge,
  LocalAgent,
  PermissionRequest,
} from "../lib/types";
import type { WorkspaceApi } from "./useWorkspace";

export interface AgentMessage {
  id: number;
  role: "user" | "agent";
  text: string;
  notices: string[];
  changes: AgentChange[];
}

export interface AgentSessionState {
  messages: AgentMessage[];
  prompt: string;
  running: boolean;
  streaming: string;
  permission: PermissionRequest | null;
  permissionBusy: boolean;
  error: string | null;
  settings: AppSettings | null;
  settingsOpen: boolean;
  settingsLoading: boolean;
  settingsSaving: boolean;
  localAgents: LocalAgent[];
}

export interface AgentContext {
  filePath: string | null;
  fileLabel: string;
  startLine: number | null;
  endLine: number | null;
  selectionText: string;
  theoryPath: string | null;
}

export interface AgentSessionApi {
  state: AgentSessionState;
  configured: ComputedRef<boolean>;
  label: ComputedRef<string>;
  context: ComputedRef<AgentContext>;
  send(): Promise<void>;
  stop(): Promise<void>;
  respond(optionId: string): Promise<void>;
  clear(): void;
  openSettings(): void;
  closeSettings(): void;
  saveSettings(program: string, args: string[]): Promise<void>;
  refreshAgents(): Promise<void>;
  dispose(): void;
}

export const AgentSessionKey: InjectionKey<AgentSessionApi> = Symbol("agent-session");

function parsePermission(value: string): PermissionRequest | null {
  try {
    const data = JSON.parse(value) as {
      id?: unknown;
      title?: unknown;
      options?: unknown;
    };
    if (typeof data.id !== "string") {
      return null;
    }
    const options = Array.isArray(data.options)
      ? data.options.flatMap((option) => {
          if (
            option &&
            typeof option === "object" &&
            typeof (option as Record<string, unknown>).id === "string" &&
            typeof (option as Record<string, unknown>).name === "string"
          ) {
            const record = option as Record<string, unknown>;
            return [
              {
                optionId: record.id as string,
                name: record.name as string,
                kind: typeof record.kind === "string" ? record.kind : "",
              },
            ];
          }
          return [];
        })
      : [];
    return {
      id: data.id,
      title: typeof data.title === "string" ? data.title : "Coding Agent 请求权限",
      options,
    };
  } catch {
    return null;
  }
}

function validMessages(value: unknown): AgentMessage[] {
  if (!Array.isArray(value)) {
    return [];
  }
  return value.flatMap((item) => {
    if (
      !item ||
      typeof item !== "object" ||
      typeof (item as AgentMessage).id !== "number" ||
      ((item as AgentMessage).role !== "user" &&
        (item as AgentMessage).role !== "agent") ||
      typeof (item as AgentMessage).text !== "string"
    ) {
      return [];
    }
    const message = item as AgentMessage;
    return [
      {
        id: message.id,
        role: message.role,
        text: message.text,
        notices: Array.isArray(message.notices) ? message.notices : [],
        changes: Array.isArray(message.changes) ? message.changes : [],
      },
    ];
  });
}

export function useAgentSession(
  bridge: Bridge,
  workspace: WorkspaceApi,
): AgentSessionApi {
  const state = reactive<AgentSessionState>({
    messages: [],
    prompt: "",
    running: false,
    streaming: "",
    permission: null,
    permissionBusy: false,
    error: null,
    settings: null,
    settingsOpen: false,
    settingsLoading: false,
    settingsSaving: false,
    localAgents: [],
  });

  let nextId = 1;
  // Capture the project at session creation: a project switch swaps workspace
  // state before the old view unmounts, and history must stay with its project.
  const storageKey = `heron.agent.history.v1:${workspace.state.project?.root ?? "project"}`;

  const configured = computed(() => Boolean(state.settings?.agentProgram));
  const label = computed(() =>
    state.settings?.agentProgram
      ? basename(state.settings.agentProgram)
      : "未配置",
  );

  const context = computed(() => {
    const filePath = workspace.state.file?.path ?? workspace.state.selectedPath;
    const selection = workspace.state.codeSelection;
    return {
      filePath,
      fileLabel: filePath ? basename(filePath) : "未选择文件",
      startLine: selection?.startLine ?? null,
      endLine: selection?.endLine ?? null,
      selectionText: selection?.text ?? "",
      theoryPath: workspace.state.theoryPath,
    };
  });

  function loadHistory() {
    try {
      const raw = window.localStorage.getItem(storageKey);
      if (!raw) {
        return;
      }
      const messages = validMessages(JSON.parse(raw));
      state.messages = messages;
      nextId = messages.reduce((max, message) => Math.max(max, message.id), 0) + 1;
    } catch {
      state.messages = [];
    }
  }

  function saveHistory() {
    try {
      window.localStorage.setItem(storageKey, JSON.stringify(state.messages));
    } catch {
      // A full local-storage quota must not break the conversation.
    }
  }

  async function loadSettings() {
    state.settingsLoading = true;
    try {
      state.settings = await bridge.getSettings();
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      state.settingsLoading = false;
    }
  }

  async function refreshAgents() {
    try {
      state.localAgents = await bridge.listLocalAgents();
    } catch {
      state.localAgents = [];
    }
  }

  function buildPrompt(question: string): string {
    const lines = [
      `当前项目：${workspace.state.project?.name ?? "未命名项目"}`,
    ];
    const filePath = context.value.filePath;
    if (filePath) {
      lines.push(`当前文件：${filePath}`);
    }
    const selection = workspace.state.codeSelection;
    if (selection && selection.text.trim()) {
      lines.push(`选中范围：L${selection.startLine}–L${selection.endLine}`);
      lines.push("选中代码：");
      lines.push("```");
      const limit = 6000;
      lines.push(
        selection.text.length > limit
          ? `${selection.text.slice(0, limit)}\n…（已截断）`
          : selection.text,
      );
      lines.push("```");
    } else if (selection) {
      lines.push(`当前行：L${selection.startLine}`);
    }
    if (context.value.theoryPath) {
      lines.push(
        `当前理论文档：${context.value.theoryPath}（当前只是打开文档，未建立形式关联）`,
      );
    }
    lines.push("");
    lines.push(
      "回答要求：区分源码可以直接证明的行为与尚未验证的理论推断；不要把解释当作验证结论，也不要声称执行过未运行的内容。",
    );
    lines.push("");
    lines.push(`问题：${question}`);
    return lines.join("\n");
  }

  async function send() {
    const question = state.prompt.trim();
    if (!question || state.running) {
      return;
    }
    if (!configured.value) {
      state.error = "请先配置一个本地 ACP Agent。";
      state.settingsOpen = true;
      return;
    }
    state.messages.push({
      id: nextId++,
      role: "user",
      text: question,
      notices: [],
      changes: [],
    });
    state.prompt = "";
    state.running = true;
    state.streaming = "";
    state.permission = null;
    state.error = null;
    let accumulated = "";
    try {
      const result: AgentResult = await bridge.runProjectAgent(
        buildPrompt(question),
        (event: AgentEvent) => {
          if (event.kind === "text") {
            accumulated += event.value;
            state.streaming = accumulated;
          } else if (event.kind === "permission") {
            const request = parsePermission(event.value);
            if (request) {
              state.permission = request;
            } else {
              state.error = "Agent 发来了一个无法解析的权限请求。";
            }
          }
        },
      );
      state.messages.push({
        id: nextId++,
        role: "agent",
        text: result.text || accumulated || "Agent 结束了会话，但没有返回文本。",
        notices: result.notices,
        changes: result.changes,
      });
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      state.running = false;
      state.streaming = "";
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
    if (!state.permission) {
      return;
    }
    state.permissionBusy = true;
    try {
      await bridge.respondPermission(state.permission.id, optionId);
      state.permission = null;
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      state.permissionBusy = false;
    }
  }

  function clear() {
    state.messages = [];
    state.error = null;
    saveHistory();
  }

  function openSettings() {
    state.settingsOpen = true;
    void refreshAgents();
  }

  function closeSettings() {
    state.settingsOpen = false;
  }

  async function saveSettings(program: string, args: string[]) {
    state.settingsSaving = true;
    state.error = null;
    try {
      state.settings = await bridge.updateSettings({
        python: state.settings?.python ?? "",
        agentProgram: program,
        agentArgs: args,
      });
      state.settingsOpen = false;
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      state.settingsSaving = false;
    }
  }

  loadHistory();
  void loadSettings();
  watch(() => state.messages, saveHistory, { deep: true });

  return {
    state,
    configured,
    label,
    context,
    send,
    stop,
    respond,
    clear,
    openSettings,
    closeSettings,
    saveSettings,
    refreshAgents,
    dispose() {
      saveHistory();
      if (state.running) {
        void bridge.cancelAgent().catch(() => undefined);
      }
    },
  };
}
