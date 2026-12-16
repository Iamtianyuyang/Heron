<script setup lang="ts">
import { computed, inject, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import {
  AGENT_RUNTIMES,
  AgentSessionKey,
} from "../composables/useAgentSession";
import { BridgeKey } from "../lib/bridge";
import { errorMessage } from "../lib/errors";
import type {
  AgentCapability,
  AgentConfigOption,
  AgentConfigSelection,
  LocalAgent,
  MemoryObservation,
  MemoryStatus,
} from "../lib/types";

const agent = inject(AgentSessionKey)!;
const bridge = inject(BridgeKey)!;
const { state } = agent;
const dialog = ref<HTMLElement | null>(null);
let previousFocus: HTMLElement | null = null;
let bodyOverflow = "";
let rootOverflow = "";

function handleDialogKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    event.preventDefault();
    agent.closeSettings();
    return;
  }
  if (event.key !== "Tab" || !dialog.value) return;
  const focusable = [...dialog.value.querySelectorAll<HTMLElement>(
    'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])',
  )].filter((element) => !element.hidden && getComputedStyle(element).display !== "none");
  const first = focusable[0];
  const last = focusable[focusable.length - 1];
  if (!first || !last) {
    event.preventDefault();
    dialog.value.focus();
  } else if (event.shiftKey && (document.activeElement === first || !dialog.value.contains(document.activeElement))) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && (document.activeElement === last || !dialog.value.contains(document.activeElement))) {
    event.preventDefault();
    first.focus();
  }
}

onMounted(() => {
  previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  bodyOverflow = document.body.style.overflow;
  rootOverflow = document.documentElement.style.overflow;
  document.body.style.overflow = "hidden";
  document.documentElement.style.overflow = "hidden";
  window.addEventListener("keydown", handleDialogKeydown);
  void nextTick(() => dialog.value?.querySelector<HTMLElement>("button")?.focus());
});

onUnmounted(() => {
  window.removeEventListener("keydown", handleDialogKeydown);
  document.body.style.overflow = bodyOverflow;
  document.documentElement.style.overflow = rootOverflow;
  if (previousFocus?.isConnected) previousFocus.focus();
});

type Section = "connection" | "model" | "reasoning" | "advanced";

const section = ref<Section>("connection");
const program = ref("");
const args = ref("");
const runtime = ref(AGENT_RUNTIMES[0]?.id ?? "codex");
const model = ref("");
const modelQuery = ref("");
const reasoning = ref("");
const reasoningMessage = ref("");
const configValues = ref<Record<string, string>>({});
const configTouched = ref<Record<string, boolean>>({});
const runtimeSettingsLoading = ref(false);
let runtimeSettingsRequest = 0;
let catalogRequest = 0;
let pendingSavedConfig: AgentConfigSelection[] | null = null;
const savedConfig = ref<AgentConfigSelection[]>([]);
const runtimeSettingsError = ref("");
const acceptedCatalogInputs = ref<string | null>(null);
const scanning = ref(false);
const probing = ref(false);
const probeResult = ref<{ ok: boolean; text: string } | null>(null);
const memory = ref<MemoryStatus | null>(null);
const memoryBusy = ref(false);
const memoryMessage = ref("");
const memoryError = ref("");
const memoryItems = ref<MemoryObservation[]>([]);
const memoryQuery = ref("");
const memoryLoading = ref(false);
const memorySelected = ref<number | null>(null);
const memoryResultQuery = ref("");
const memoryListError = ref("");
let memoryRequest = 0;

const RUNTIME_BY_AGENT: Record<string, string> = {
  codex: "codex",
  claude: "claude",
  opencode: "opencode",
  kimi: "kimi",
  pi: "pi",
  gemini: "gemini",
  qwen: "qwen",
  copilot: "copilot",
  goose: "goose",
  droid: "droid",
  cline: "cline",
  cursor: "cursor",
};

const SECTIONS: { id: Section; label: string }[] = [
  { id: "connection", label: "连接" },
  { id: "model", label: "模型" },
  { id: "reasoning", label: "思考强度" },
  { id: "advanced", label: "高级参数" },
];

const argsList = () =>
  args.value
    .split("\n")
    .map((value) => value.trim())
    .filter(Boolean);

const capabilities = computed(
  () =>
    state.runtimeCapabilities.find((item) => item.runtime === runtime.value) ??
    null,
);
const reasoningCapability = computed(() => capabilities.value?.reasoning ?? null);
const runtimeFlags = computed(() => capabilities.value?.flags.join(" ") ?? "");
const REASONING_OPTION_IDS = [
  "thought_level",
  "reasoning",
  "reasoning_effort",
] as const;

// Mirrors heron-agent::reasoning_option_in: preferred category first, then the
// well-known ids that older or custom ACP agents use.
function isReasoningOption(option: AgentConfigOption): boolean {
  return (
    option.category === "thought_level" ||
    (REASONING_OPTION_IDS as readonly string[]).includes(option.id)
  );
}

const catalogOptions = computed<AgentConfigOption[]>(
  () => state.agentCatalog?.configOptions ?? [],
);
const acpReasoningOption = computed(
  () => catalogOptions.value.find(isReasoningOption) ?? null,
);
const advancedOptions = computed(() =>
  catalogOptions.value.filter(
    (option) => option.category !== "model" && !isReasoningOption(option),
  ),
);
const unverifiedSavedConfig = computed(() => {
  if (runtimeSettingsError.value) return true;
  if (reasoningCapability.value?.source !== "acp_session" || savedConfig.value.length === 0) return false;
  if (state.agentCatalogLoading || state.agentCatalogError || state.agentModelsError || !state.agentCatalog || state.agentCatalog.discoveryError || acceptedCatalogInputs.value !== catalogInputs()) return true;
  return savedConfig.value.some((saved) => !catalogOptions.value.some((option) => option.id === saved.optionId));
});
const selectedModel = computed(
  () => state.agentModels.find((item) => item.id === model.value) ?? null,
);
const defaultModel = computed(
  () => state.agentModels.find((item) => item.current) ?? null,
);
const effectiveModel = computed(() => selectedModel.value ?? defaultModel.value);
const filteredModels = computed(() => {
  const query = modelQuery.value.trim().toLowerCase();
  if (!query) {
    return state.agentModels;
  }
  return state.agentModels.filter(
    (item) =>
      item.id.toLowerCase().includes(query) ||
      item.name.toLowerCase().includes(query),
  );
});

const reasoningState = computed<
  "loading" | "unsupported" | "failed" | "empty" | "needs-model" | "ready"
>(() => {
  const capability = reasoningCapability.value;
  if (state.agentCatalogLoading) {
    return "loading";
  }
  if (!capability || capability.state === "unsupported") {
    return "unsupported";
  }
  if ((capability.source === "acp_session" && (state.agentCatalogError || state.agentModelsError || state.agentCatalog?.discoveryError)) || capability.state === "discovery_failed") {
    return "failed";
  }
  if (capability.source === "acp_session" && state.agentCatalog && catalogOptions.value.length === 0) {
    return "empty";
  }
  if (acpReasoningOption.value) {
    return "ready";
  }
  if (capability.source === "static") {
    return capability.values.length ? "ready" : "unsupported";
  }
  if (effectiveModel.value) {
    return effectiveModel.value.reasoningLevels.length ? "ready" : "unsupported";
  }
  if (capability.modelDependent) {
    return "needs-model";
  }
  return capability.values.length ? "ready" : "unsupported";
});

const reasoningValues = computed(() => {
  if (acpReasoningOption.value) {
    return acpReasoningOption.value.values;
  }
  if (reasoningCapability.value?.source === "static") {
    return reasoningCapability.value.values;
  }
  if (effectiveModel.value?.reasoningLevels.length) {
    return effectiveModel.value.reasoningLevels;
  }
  if (reasoningCapability.value?.modelDependent) {
    return [];
  }
  return reasoningCapability.value?.values ?? [];
});

const modelListState = computed(() => {
  if (state.agentModelsLoading) {
    return "loading";
  }
  if (state.agentCatalogError) {
    return "error";
  }
  if (state.agentModelsError) {
    return "discovery-failed";
  }
  if (capabilities.value?.model.state === "unsupported") {
    return "unsupported";
  }
  if (state.agentModelsFetched) {
    return state.agentModels.length ? "ready" : "empty";
  }
  return "idle";
});

function capabilityLabel(capability: AgentCapability | undefined): string {
  if (!capability) {
    return "未知";
  }
  const labels: Record<string, string> = {
    static: "固定内置",
    discovered: "运行时发现",
    session_events: "仅会话事件",
    runtime_managed: "运行时自行管理",
    not_integrated: "Heron 未接入",
    unsupported: "不支持",
    discovery_failed: "发现失败",
  };
  return labels[capability.state] ?? capability.state;
}

function reconcileReasoning() {
  if (state.agentCatalogLoading || reasoningState.value === "needs-model" || reasoningState.value === "failed" || reasoningState.value === "empty") {
    return;
  }
  if (reasoningState.value !== "ready") {
    reasoning.value = "";
    return;
  }
  const allowed = reasoningValues.value.map((item) => item.id);
  if (reasoning.value && !allowed.includes(reasoning.value)) {
    reasoning.value = "";
    reasoningMessage.value = "已清除不适用于当前模型的思考强度。";
  }
  if (!reasoning.value) {
    reasoning.value =
      acpReasoningOption.value?.current ??
      effectiveModel.value?.defaultReasoning ??
      reasoningCapability.value?.default ??
      "";
  }
}

function catalogInputs(): string {
  return JSON.stringify([runtime.value, program.value, argsList(), model.value.trim() || null]);
}

async function loadModels() {
  if (runtimeSettingsLoading.value) return;
  const request = ++catalogRequest;
  const target = [runtime.value, program.value, argsList(), model.value.trim() || null] as const;
  await agent.refreshCatalog(...target);
  const current = [runtime.value, program.value, argsList(), model.value.trim() || null] as const;
  if (request !== catalogRequest || JSON.stringify(target) !== JSON.stringify(current)) return;
  if (state.agentCatalogLoading || state.agentCatalogError || state.agentModelsError || !state.agentCatalog || state.agentCatalog.discoveryError) return;
  acceptedCatalogInputs.value = JSON.stringify(target);
  for (const option of advancedOptions.value) {
    if (configValues.value[option.id] === undefined) {
      configValues.value[option.id] = option.current ?? "";
    }
  }
  for (const selection of savedConfig.value) {
    const option = advancedOptions.value.find((item) => item.id === selection.optionId);
    if (option && option.values.some((item) => item.id === selection.value)) {
      configValues.value[option.id] = selection.value;
      configTouched.value[option.id] = true;
    }
  }
  const option = acpReasoningOption.value;
  if (pendingSavedConfig && option) {
    const saved = pendingSavedConfig.find((item) => item.optionId === option.id);
    if (saved) reasoning.value = saved.value;
    pendingSavedConfig = null;
  }
  reconcileReasoning();
}

async function loadRuntimeSettings(target: string, detectedProgram?: string) {
  const request = ++runtimeSettingsRequest;
  runtimeSettingsLoading.value = true;
  try {
    const saved = await agent.loadRuntimeSettings(target);
    if (request !== runtimeSettingsRequest || runtime.value !== target) return;
    if (!saved) {
      runtimeSettingsError.value = "无法读取该运行时的已保存设置；重试成功前不会覆盖现有配置。";
      return;
    }
    runtimeSettingsError.value = "";
    program.value = detectedProgram ?? saved.program ?? "";
    args.value = detectedProgram ? "" : saved.args.join("\n");
    model.value = detectedProgram ? "" : saved.model ?? "";
    reasoning.value = saved?.reasoning ?? "";
    configValues.value = {};
    configTouched.value = {};
    savedConfig.value = saved?.config ?? [];
    pendingSavedConfig = saved?.config ?? [];
    for (const selection of saved?.config ?? []) {
      const option = catalogOptions.value.find((item) => item.id === selection.optionId);
      const values = option?.values.map((item) => item.id) ?? [];
      if (option && values.length === 0) continue;
      configValues.value[selection.optionId] = selection.value;
      configTouched.value[selection.optionId] = !!option && values.includes(selection.value);
    }
  } finally {
    if (request === runtimeSettingsRequest) runtimeSettingsLoading.value = false;
  }
  if (request === runtimeSettingsRequest && runtime.value === target) void loadModels();
}

function switchRuntime(target: string, detectedProgram?: string) {
  userEdited.value = true;
  runtime.value = target;
  probeResult.value = null;
  modelQuery.value = "";
  reasoningMessage.value = "";
  catalogRequest++;
  agent.clearModels();
  void loadRuntimeSettings(target, detectedProgram);
}

function onRuntimeChange(event: Event) {
  switchRuntime((event.target as HTMLSelectElement).value);
}

function fillAgent(item: LocalAgent) {
  const detected = RUNTIME_BY_AGENT[item.id];
  if (detected && runtime.value !== detected) {
    switchRuntime(detected, item.path);
    return;
  }
  userEdited.value = true;
  program.value = item.path;
  args.value = "";
  model.value = "";
  probeResult.value = null;
  void nextTick(() => loadModels());
}

async function chooseModel(id: string, isDefault: boolean) {
  userEdited.value = true;
  model.value = isDefault ? "" : id;
  reasoningMessage.value = "";
  await loadModels();
}

async function scan() {
  scanning.value = true;
  try {
    await agent.refreshAgents(true);
  } finally {
    scanning.value = false;
  }
}

async function probe() {
  probing.value = true;
  probeResult.value = null;
  try {
    const result = await bridge.probeAgent(
      runtime.value,
      program.value,
      argsList(),
      model.value.trim(),
    );
    probeResult.value = {
      ok: result.ok,
      text: result.ok ? result.text.trim() : (result.error ?? "连接失败"),
    };
  } catch (cause) {
    probeResult.value = { ok: false, text: errorMessage(cause) };
  } finally {
    probing.value = false;
  }
}

async function refreshMemory() {
  try {
    const status = await bridge.memoryStatus?.();
    if (status) {
      memory.value = status;
      memorySelected.value = null;
      if (status.daemon) {
        await loadRecent();
      } else {
        memoryRequest++;
        memoryLoading.value = false;
        memoryListError.value = "";
        memoryResultQuery.value = "";
        memorySelected.value = null;
        memoryItems.value = [];
      }
    }
  } catch (cause) {
    memoryError.value = errorMessage(cause);
  }
}

async function loadMemory(query: string) {
  const load = query ? bridge.memorySearch : bridge.memoryRecent;
  if (!load) return;
  const request = ++memoryRequest;
  memoryLoading.value = true;
  memoryListError.value = "";
  memoryItems.value = [];
  memorySelected.value = null;
  memoryResultQuery.value = query;
  try {
    const items = query
      ? await bridge.memorySearch!(query, 20)
      : await bridge.memoryRecent!(20);
    if (request === memoryRequest) memoryItems.value = items;
  } catch (cause) {
    if (request === memoryRequest) memoryListError.value = errorMessage(cause);
  } finally {
    if (request === memoryRequest) memoryLoading.value = false;
  }
}

async function loadRecent() {
  memoryQuery.value = "";
  await loadMemory("");
}

async function searchMemory() {
  await loadMemory(memoryQuery.value.trim());
}

function toggleMemory(id: number) {
  memorySelected.value = memorySelected.value === id ? null : id;
}

async function startMemory() {
  memoryBusy.value = true;
  memoryError.value = "";
  memoryMessage.value = "";
  try {
    const status = await bridge.memoryStart?.();
    if (status) {
      memory.value = status;
      memoryMessage.value = "记忆服务已启动。";
    }
  } catch (cause) {
    memoryError.value = errorMessage(cause);
  } finally {
    memoryBusy.value = false;
  }
}

async function stopMemory() {
  memoryBusy.value = true;
  memoryError.value = "";
  memoryMessage.value = "";
  try {
    const status = await bridge.memoryStop?.();
    if (status) {
      memory.value = status;
      memoryMessage.value = "记忆服务已停止；Pi 仍可使用，但不会读写记忆。";
    }
  } catch (cause) {
    memoryError.value = errorMessage(cause);
  } finally {
    memoryBusy.value = false;
  }
}

async function installMemory() {
  memoryBusy.value = true;
  memoryError.value = "";
  memoryMessage.value = "";
  try {
    const output = await bridge.memoryInstallPi?.();
    memoryMessage.value = output?.trim() || "Pi 记忆扩展已安装。";
    await refreshMemory();
  } catch (cause) {
    memoryError.value = errorMessage(cause);
  } finally {
    memoryBusy.value = false;
  }
}

async function save() {
  if (state.agentCatalogLoading || runtimeSettingsLoading.value || unverifiedSavedConfig.value || runtimeSettingsError.value) return;
  const selections: AgentConfigSelection[] = [];
  if (acpReasoningOption.value && reasoning.value) {
    selections.push({
      optionId: acpReasoningOption.value.id,
      value: reasoning.value,
    });
  }
  for (const option of advancedOptions.value) {
    const value = configValues.value[option.id];
    if (value && configTouched.value[option.id]) {
      selections.push({ optionId: option.id, value });
    }
  }
  for (const saved of savedConfig.value) {
    const option = advancedOptions.value.find((item) => item.id === saved.optionId);
    if (option?.values.some((item) => item.id === saved.value) && !configTouched.value[saved.optionId] && !selections.some((item) => item.optionId === saved.optionId)) {
      selections.push(saved);
    }
  }
  const nativeReasoning =
    reasoningCapability.value?.source === "model_catalog" ||
    reasoningCapability.value?.source === "static"
      ? reasoning.value || null
      : null;
  await agent.saveSettings(
    program.value,
    argsList(),
    runtime.value,
    model.value.trim(),
    nativeReasoning,
    selections,
  );
}

// Apply saved settings once per open. A settings reload while the dialog is
// open (for example the initial load finishing after the user opened it) must
// not move the user back to the connection tab or overwrite edited fields.
let settingsApplied = false;
const userEdited = ref(false);
watch(
  () => [state.settingsOpen, state.settings, state.settingsSection] as const,
  ([open, settings, requestedSection], previous) => {
    if (!open) {
      settingsApplied = false;
      userEdited.value = false;
      return;
    }
    const opened = !previous?.[0];
    const sectionChanged = requestedSection !== previous?.[2];
    const firstSettings = settings !== null && !settingsApplied;
    if (opened || sectionChanged) section.value = requestedSection;
    if (!opened && !firstSettings) return;
    if (firstSettings) {
      settingsApplied = true;
      if (userEdited.value) return;
    }
    probeResult.value = null;
    memoryMessage.value = "";
    memoryError.value = "";
    runtime.value =
      settings?.agentRuntime ?? AGENT_RUNTIMES[0]?.id ?? "codex";
    void loadRuntimeSettings(runtime.value);
    refreshMemory();
  },
  { immediate: true },
);

</script>

<template>
  <Teleport to="body">
    <div class="agent-settings-backdrop" @click.self="agent.closeSettings">
      <section ref="dialog" class="agent-settings" role="dialog" aria-modal="true" aria-labelledby="agent-settings-title" tabindex="-1">
        <header class="agent-settings-head">
          <h2 id="agent-settings-title">Coding Agent 设置</h2>
          <button class="icon-button" type="button" aria-label="关闭 Agent 设置" title="关闭" @click="agent.closeSettings">
            <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
              <path d="m6.5 6.5 11 11M17.5 6.5l-11 11" />
            </svg>
          </button>
        </header>
        <nav class="agent-settings-nav" role="tablist" aria-label="设置分区">
          <button
            v-for="item in SECTIONS"
            :key="item.id"
            class="agent-settings-tab"
            type="button"
            role="tab"
            :aria-selected="section === item.id"
            :data-active="section === item.id ? 'true' : null"
            @click="section = item.id"
          >
            {{ item.label }}
          </button>
        </nav>
        <div class="agent-settings-body">
          <section v-if="section === 'connection'" class="settings-section" role="tabpanel" aria-label="连接">
            <p class="agent-settings-help">
              Agent 通过本地运行时在打开的项目目录内运行。先选择运行时，再填写
              可执行文件和参数；参数每行一个。解释是协助，不是验证结论。
            </p>
            <label class="settings-field">
              <span>运行时</span>
              <select v-model="runtime" data-runtime-select @change="onRuntimeChange">
                <option
                  v-for="item in AGENT_RUNTIMES"
                  :key="item.id"
                  :value="item.id"
                >
                  {{ item.label }}
                </option>
              </select>
            </label>
            <p v-if="capabilities" class="capability-line">
              模型：{{ capabilityLabel(capabilities.model) }} · 思考强度：{{
                capabilityLabel(capabilities.reasoning)
              }}
            </p>
            <label class="settings-field">
              <span>Agent 程序</span>
              <input
                v-model="program"
                type="text"
                spellcheck="false"
                placeholder="可执行文件或解释器路径"
                :disabled="runtimeSettingsLoading"
                @input="userEdited = true"
                @change="loadModels()"
              />
            </label>
            <label class="settings-field">
              <span>参数</span>
              <textarea
                v-model="args"
                rows="3"
                spellcheck="false"
                placeholder="每行一个参数"
                :disabled="runtimeSettingsLoading"
                @input="userEdited = true"
                @change="loadModels()"
              />
              <p v-if="runtimeFlags" class="agent-settings-help">
                运行时自动附加 {{ runtimeFlags }}；参数里无需重复，重复时以手动参数为准。
              </p>
              <p v-else-if="runtime === 'acp'" class="agent-settings-help">
                自定义 ACP 需要自己填写适配器的 ACP 启动参数。
              </p>
            </label>
            <div class="detected-agents">
              <div class="detected-head">
                <p class="detected-title">检测到的本机命令</p>
                <button
                  class="secondary-button is-small"
                  type="button"
                  :disabled="scanning"
                  @click="scan"
                >
                  {{ scanning ? "扫描中…" : "扫描本机" }}
                </button>
              </div>
              <p class="agent-settings-help">
                只作路径参考；这里只检测可执行命令，不验证它是否支持当前运行时。
              </p>
              <p v-if="!state.localAgents.length" class="agent-settings-help">
                没有找到已知命令；填写程序路径，或点“扫描本机”再试。
              </p>
              <button
                v-for="item in state.localAgents"
                :key="item.id"
                class="detected-agent"
                type="button"
                :title="item.path"
                :disabled="runtimeSettingsLoading"
                @click="fillAgent(item)"
              >
                <span class="detected-name">{{ item.name }}</span>
                <span class="detected-command">{{ item.command }}</span>
                <span class="detected-path">{{ item.path }}</span>
              </button>
            </div>
          </section>

          <section v-else-if="section === 'model'" class="settings-section" role="tabpanel" aria-label="模型">
            <div class="detected-head">
              <p class="detected-title">模型</p>
              <button
                class="secondary-button is-small"
                type="button"
                :disabled="runtimeSettingsLoading || state.agentModelsLoading || !program.trim()"
                data-refresh-models
                @click="loadModels()"
              >
                {{ state.agentModelsLoading ? "读取中…" : "刷新" }}
              </button>
            </div>
            <p class="agent-settings-help">
              打开设置或切换运行时后自动读取；可搜索并按模型切换思考强度。
            </p>
            <label class="settings-field model-search">
              <span>搜索模型</span>
              <input
                v-model="modelQuery"
                type="search"
                spellcheck="false"
                placeholder="按名称或 ID 过滤"
              />
            </label>
            <div class="model-list" :data-model-state="modelListState" role="listbox" aria-label="可用模型">
              <p v-if="modelListState === 'loading'" class="agent-settings-help">
                正在读取可用模型…
              </p>
              <div v-else-if="modelListState === 'error'" class="model-state is-error" role="alert">
                <p>{{ state.agentCatalogError }}</p>
                <button class="secondary-button is-small" type="button" @click="loadModels()">
                  重试
                </button>
              </div>
              <div v-else-if="modelListState === 'discovery-failed'" class="model-state is-error" role="alert">
                <p>模型发现失败：{{ state.agentModelsError }}</p>
                <button class="secondary-button is-small" type="button" @click="loadModels()">
                  重试
                </button>
              </div>
              <p v-else-if="modelListState === 'unsupported'" class="agent-settings-help">
                该运行时不提供模型发现；可在“高级参数”中手动填写模型 ID。
              </p>
              <p v-else-if="modelListState === 'empty'" class="agent-settings-help">
                运行时没有返回模型列表；可刷新后重试，或在“高级参数”中手动填写模型 ID。
              </p>
              <p v-else-if="modelListState === 'idle'" class="agent-settings-help">
                {{ program.trim() ? "尚未读取模型，点“刷新”加载。" : "先填写 Agent 程序，再读取模型。" }}
              </p>
              <p v-else-if="filteredModels.length === 0" class="agent-settings-help">
                没有匹配“{{ modelQuery.trim() }}”的模型。
              </p>
              <button
                v-for="item in filteredModels"
                :key="item.id"
                class="model-option"
                type="button"
                role="option"
                :disabled="runtimeSettingsLoading"
                :aria-selected="model ? item.id === model : item.current"
                :data-selected="(model ? item.id === model : item.current) ? 'true' : null"
                @click="chooseModel(item.id, item.current)"
              >
                <span class="model-option-main">
                  <span class="model-option-name">{{ item.name }}</span>
                  <code class="model-option-id">{{ item.id }}</code>
                </span>
                <span v-if="item.current" class="model-tag">默认</span>
                <span v-if="item.reasoningLevels.length" class="model-tag is-reasoning">
                  {{ item.reasoningLevels.length }} 档思考
                </span>
              </button>
            </div>
            <p v-if="model" class="agent-settings-help">
              已选择 {{ model }}；留空表示使用运行时默认模型。
            </p>
            <p v-else-if="defaultModel" class="agent-settings-help">
              当前使用运行时默认：{{ defaultModel.name }}。
            </p>
          </section>

          <section v-else-if="section === 'reasoning'" class="settings-section" role="tabpanel" aria-label="思考强度">
            <p class="agent-settings-help">
              只显示当前运行时和所选模型实际支持的取值；模型变化后会重新计算。
            </p>
            <template v-if="!reasoningCapability">
              <p class="agent-settings-help">
                尚未获取到该运行时的能力描述；重新打开设置或刷新模型后重试。
              </p>
            </template>
            <template v-else>
              <p class="capability-line">
                状态：{{ capabilityLabel(reasoningCapability) }}
                <template v-if="reasoningCapability.source === 'model_catalog'">
                  · 来源：模型目录
                </template>
                <template v-else-if="reasoningCapability.source === 'acp_session'">
                  · 来源：ACP 会话配置
                </template>
              </p>
              <p v-if="reasoningState === 'loading'" class="agent-settings-help" data-reasoning-state="loading">
                正在读取该运行时的思考强度…
              </p>
              <p v-else-if="reasoningState === 'unsupported'" class="agent-settings-help" data-reasoning-state="unsupported">
                {{ reasoningCapability.detail || "该运行时或模型不支持思考强度。" }}
                已隐藏不可用的开关。
              </p>
              <div v-else-if="reasoningState === 'failed'" class="model-state is-error" data-reasoning-state="failed">
                <p>{{ state.agentModelsError || state.agentCatalogError || state.agentCatalog?.discoveryError || reasoningCapability.detail || "思考强度发现失败。" }}</p>
                <button class="secondary-button is-small" type="button" @click="loadModels()">
                  重试
                </button>
              </div>
              <p v-else-if="reasoningState === 'empty'" class="agent-settings-help" data-reasoning-state="empty">
                发现结果没有 ACP 配置项；可刷新重试。
              </p>
              <p v-else-if="reasoningState === 'needs-model'" class="agent-settings-help" data-reasoning-state="needs-model">
                思考强度取决于模型；请先在“模型”分区选择模型，或等待模型列表加载完成。
              </p>
              <label v-else class="settings-field" data-reasoning-state="ready">
                <span>思考强度</span>
                <select v-model="reasoning" :disabled="runtimeSettingsLoading || state.agentCatalogLoading" @change="userEdited = true; reasoningMessage = ''">
                  <option value="">运行时默认</option>
                  <option
                    v-for="item in reasoningValues"
                    :key="item.id"
                    :value="item.id"
                  >
                    {{ item.name }}
                  </option>
                </select>
              </label>
              <p v-if="reasoningMessage" class="agent-settings-help" role="status">
                {{ reasoningMessage }}
              </p>
              <p v-if="acpReasoningOption" class="agent-settings-help">
                该取值来自 ACP 配置项 {{ acpReasoningOption.id }}，保存后通过会话配置请求应用。
              </p>
              <p v-else-if="effectiveModel" class="agent-settings-help">
                当前模型：{{ effectiveModel.name }}；默认取值：{{
                  effectiveModel.defaultReasoning || "由运行时决定"
                }}。
              </p>
            </template>
          </section>

          <section v-else class="settings-section" role="tabpanel" aria-label="高级参数">
            <p class="agent-settings-help">
              手动模型 ID 仅作为模型发现不可用时的兜底；非模型、非思考强度的协议配置也在这里。
            </p>
            <label class="settings-field">
              <span>手动模型 ID</span>
              <input
                v-model="model"
                type="text"
                spellcheck="false"
                placeholder="留空使用 Agent 默认模型"
                :disabled="runtimeSettingsLoading"
                @input="userEdited = true"
                @change="loadModels()"
              />
            </label>
            <div v-if="advancedOptions.length" class="advanced-config">
              <p class="detected-title">协议配置</p>
              <label
                v-for="option in advancedOptions"
                :key="option.id"
                class="settings-field"
              >
                <span>{{ option.name }} <code>{{ option.id }}</code></span>
                <select
                  v-model="configValues[option.id]"
                  :disabled="runtimeSettingsLoading"
                  @change="userEdited = true; configTouched[option.id] = true"
                >
                  <option
                    v-for="value in option.values"
                    :key="value.id"
                    :value="value.id"
                  >
                    {{ value.name }}
                  </option>
                </select>
                <p v-if="option.description" class="agent-settings-help">
                  {{ option.description }}
                </p>
              </label>
            </div>
            <div v-if="capabilities" class="capability-notes">
              <p class="detected-title">工具、插件与 MCP（只读）</p>
              <p class="agent-settings-help">
                工具：{{ capabilityLabel(capabilities.tools) }}。{{ capabilities.tools.detail }}
              </p>
              <p class="agent-settings-help">
                插件：{{ capabilityLabel(capabilities.plugins) }}。{{ capabilities.plugins.detail }}
              </p>
              <p class="agent-settings-help">
                MCP：{{ capabilityLabel(capabilities.mcp) }}。{{ capabilities.mcp.detail }}
              </p>
              <p class="agent-settings-help">
                以上不是完整清单；Heron 不提供工具、插件或 MCP 的启停开关。
              </p>
            </div>
            <div class="memory-section">
              <div class="detected-head">
                <p class="detected-title">项目记忆（Engram）</p>
                <button
                  class="secondary-button is-small"
                  type="button"
                  :disabled="memoryBusy"
                  @click="refreshMemory"
                >
                  刷新
                </button>
              </div>
              <p class="agent-settings-help">
                Engram 提供跨会话、跨 agent 的项目记忆。这里只管理本机服务和 Pi
                扩展；安装与启停都需要你明确操作。
              </p>
              <div class="memory-status">
                <div class="memory-row">
                  <span class="memory-label">Engram</span>
                  <span class="memory-value">{{ memory?.version || "未检测到" }}</span>
                </div>
                <div class="memory-row">
                  <span class="memory-label">记忆服务</span>
                  <span class="memory-value">
                    {{ memory?.daemon ? `已运行 · 端口 ${memory?.port ?? "?"}` : "未运行" }}
                  </span>
                </div>
                <div class="memory-row">
                  <span class="memory-label">Pi 扩展</span>
                  <span class="memory-value">{{ memory?.piPackage || "未安装" }}</span>
                </div>
              </div>
              <p v-if="memory?.binary" class="agent-settings-help memory-path" :title="memory.binary">
                {{ memory.binary }}
              </p>
              <div class="memory-actions">
                <button
                  v-if="!memory?.daemon"
                  class="secondary-button is-small"
                  type="button"
                  :disabled="memoryBusy || !memory?.binary"
                  @click="startMemory"
                >
                  启动记忆服务
                </button>
                <button
                  v-else
                  class="secondary-button is-small"
                  type="button"
                  :disabled="memoryBusy"
                  @click="stopMemory"
                >
                  停止记忆服务
                </button>
                <button
                  v-if="!memory?.piPackage"
                  class="secondary-button is-small"
                  type="button"
                  :disabled="memoryBusy || !memory?.binary"
                  @click="installMemory"
                >
                  安装 Pi 记忆扩展
                </button>
              </div>
              <div v-if="memory?.daemon" class="memory-browser">
                <div class="memory-search">
                  <input
                    v-model="memoryQuery"
                    type="search"
                    placeholder="搜索项目记忆"
                    spellcheck="false"
                    @keyup.enter="searchMemory"
                  />
                  <button class="secondary-button is-small" type="button" :disabled="memoryLoading" @click="searchMemory">
                    搜索
                  </button>
                  <button class="secondary-button is-small" type="button" :disabled="memoryLoading" @click="loadRecent">
                    最近
                  </button>
                </div>
                <p v-if="memory?.project" class="agent-settings-help memory-project">
                  项目：{{ memory.project }}
                </p>
                <p v-else class="agent-settings-help">
                  Engram 还没有识别当前项目；先让 Pi 在这个项目里跑一轮。
                </p>
                <p v-if="memoryLoading" class="agent-settings-help" role="status">读取记忆…</p>
                <p v-else-if="memoryListError" class="inline-error" role="alert">读取记忆失败：{{ memoryListError }}</p>
                <p v-else-if="!memoryItems.length && memoryResultQuery" class="agent-settings-help">没有匹配“{{ memoryResultQuery }}”的项目记忆。</p>
                <p v-else-if="!memoryItems.length" class="agent-settings-help">还没有项目记忆。</p>
                <ul v-else class="memory-list">
                  <li v-for="item in memoryItems" :key="item.id">
                    <button
                      class="memory-item"
                      type="button"
                      :aria-expanded="memorySelected === item.id"
                      @click="toggleMemory(item.id)"
                    >
                      <span class="memory-item-title">{{ item.title }}</span>
                      <span class="memory-item-meta">{{ item.type }} · {{ item.createdAt }}</span>
                      <span class="memory-item-preview">{{ item.content }}</span>
                    </button>
                    <pre v-if="memorySelected === item.id" class="memory-item-body">{{ item.content }}</pre>
                  </li>
                </ul>
              </div>
              <p v-if="memory?.error" class="inline-error" role="alert">{{ memory.error }}</p>
              <p v-if="memoryError" class="inline-error" role="alert">{{ memoryError }}</p>
              <p v-if="memoryMessage" class="agent-settings-help" role="status">{{ memoryMessage }}</p>
            </div>
          </section>
          <p v-if="state.error" class="inline-error" role="alert">{{ state.error }}</p>
          <p v-if="probeResult" class="probe-result" :data-ok="probeResult.ok ? 'true' : null" role="status">
            {{ probeResult.ok ? `连接成功：${probeResult.text}` : `连接失败：${probeResult.text}` }}
          </p>
        </div>
        <footer class="agent-settings-foot">
          <span class="agent-small-note">按运行时保存；不安装或登录 Agent。</span>
          <button class="secondary-button" type="button" :disabled="probing || !program.trim()" @click="probe">
            {{ probing ? "连接中…" : "测试连接" }}
          </button>
          <button class="secondary-button" type="button" :disabled="state.settingsSaving" @click="agent.closeSettings">
            取消
          </button>
          <p v-if="runtimeSettingsError" class="agent-settings-help foot-alert" role="alert">
            {{ runtimeSettingsError }}
            <button class="secondary-button is-small" type="button" :disabled="runtimeSettingsLoading" @click="loadRuntimeSettings(runtime)">重试读取</button>
          </p>
          <p v-else-if="unverifiedSavedConfig && !state.agentCatalogLoading && !runtimeSettingsLoading" class="agent-settings-help foot-alert" role="alert">
            无法验证已保存的 ACP 配置，请刷新模型后重试；现有配置不会被覆盖。
          </p>
          <button class="primary-button" type="button" :disabled="state.settingsSaving || state.agentCatalogLoading || runtimeSettingsLoading || unverifiedSavedConfig || !!runtimeSettingsError" @click="save">
            {{ state.settingsSaving ? "保存中…" : "保存" }}
          </button>
        </footer>
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.agent-settings-foot { flex-wrap: wrap; }
.foot-alert { flex: 1 0 100%; order: -1; margin: 0; }
.agent-settings-nav {
  display: flex;
  flex-wrap: wrap;
  gap: 2px;
  padding: 0 16px;
  border-bottom: 1px solid var(--line);
}

.agent-settings-tab {
  padding: 8px 10px;
  border: 0;
  border-bottom: 2px solid transparent;
  background: transparent;
  color: var(--muted);
  font-size: var(--type-meta);
  cursor: pointer;
}

.agent-settings-tab[data-active="true"] {
  border-bottom-color: var(--accent);
  color: var(--ink);
}

.agent-settings-tab:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: -2px;
}

.settings-section {
  width: 100%;
  max-width: 100%;
}

.capability-line {
  margin: 4px 0 8px;
  color: var(--muted);
  font-size: var(--type-meta);
}

.model-search {
  margin-top: 4px;
}

.model-list {
  display: grid;
  gap: 4px;
  width: 100%;
  max-height: 280px;
  overflow-y: auto;
  padding: 2px;
}

.model-state {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 8px;
  border: 1px solid #e2dbe6;
  border-radius: 5px;
  background: var(--shell);
}

.model-state p {
  flex: 1;
  min-width: 0;
  margin: 0;
  overflow-wrap: anywhere;
  font-size: var(--type-meta);
}

.model-state.is-error {
  border-color: #e5c9c4;
  background: #fbf2f0;
}

.model-option {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  min-width: 0;
  padding: 7px 8px;
  border: 1px solid var(--line);
  border-radius: 5px;
  background: var(--canvas);
  text-align: left;
  cursor: pointer;
}

.model-option:hover {
  border-color: var(--line-strong);
}

.model-option[data-selected="true"] {
  border-color: var(--accent);
  background: var(--accent-soft);
}

.model-option-main {
  display: grid;
  flex: 1;
  min-width: 0;
  gap: 1px;
}

.model-option-name {
  overflow: hidden;
  color: var(--ink);
  font-size: var(--type-meta);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.model-option-id {
  overflow: hidden;
  color: var(--muted);
  font-family: var(--mono);
  font-size: var(--type-meta);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.model-tag {
  flex: none;
  padding: 1px 5px;
  border-radius: 999px;
  background: var(--shell);
  color: var(--muted);
  font-size: var(--type-meta);
  white-space: nowrap;
}

.model-tag.is-reasoning {
  color: var(--body);
}

.advanced-config,
.capability-notes {
  display: grid;
  gap: 6px;
  width: 100%;
  padding-top: 10px;
  margin-top: 4px;
  border-top: 1px solid var(--line);
}

.memory-section {
  width: 100%;
  max-width: 100%;
  padding: 12px 0 4px;
  border-top: 1px solid var(--line);
}

.memory-status {
  width: 100%;
  max-width: 100%;
  display: grid;
  gap: 4px;
  margin: 8px 0;
}

.memory-status div {
  width: 100%;
  display: flex;
  align-items: baseline;
  gap: 12px;
}

.memory-label {
  flex: 0 0 88px;
  color: var(--muted);
}

.memory-value {
  flex: 1 1 auto;
  margin: 0;
  min-width: 0;
  text-align: right;
  overflow-wrap: anywhere;
}

.memory-path {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.memory-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.memory-browser {
  margin: 10px 0 4px;
  padding-top: 10px;
  border-top: 1px solid var(--line);
}

.memory-search {
  display: flex;
  gap: 6px;
  align-items: center;
}

.memory-search input {
  min-width: 0;
  flex: 1;
  padding: 6px 7px;
  border: 1px solid var(--line-strong);
  border-radius: 4px;
  outline: none;
}

.memory-project {
  margin-top: 6px;
}

.memory-list {
  display: grid;
  gap: 6px;
  margin: 8px 0 0;
  padding: 0;
  list-style: none;
}

.memory-item {
  width: 100%;
  display: grid;
  gap: 2px;
  padding: 8px;
  border: 1px solid var(--line);
  border-radius: 5px;
  background: var(--canvas);
  text-align: left;
}

.memory-item-title {
  font-weight: 600;
  color: var(--ink);
}

.memory-item-meta {
  color: var(--muted);
  font-size: var(--type-meta);
}

.memory-item-preview {
  display: -webkit-box;
  overflow: hidden;
  color: var(--body);
  font-size: var(--type-meta);
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}

.memory-item-body {
  margin: 0;
  padding: 8px;
  border: 1px solid var(--line);
  border-top: 0;
  border-radius: 0 0 5px 5px;
  background: var(--canvas);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.model-field {
  display: flex;
  align-items: center;
  gap: 6px;
}

.model-field input {
  min-width: 0;
  flex: 1;
}

.model-field .secondary-button {
  flex: none;
}

.detected-head {
  display: flex;
  align-items: center;
  gap: 8px;
}

.detected-head .detected-title {
  flex: 1;
}

.probe-result {
  margin: 10px 0 0;
  padding: 6px 8px;
  border: 1px solid #e2dbe6;
  border-radius: 4px;
  background: var(--shell);
  color: var(--ink);
  font-size: var(--type-meta);
  line-height: 1.5;
  white-space: pre-wrap;
}

.probe-result[data-ok="true"] {
  border-color: #cfe0d4;
  background: #f1f7f2;
}
</style>
