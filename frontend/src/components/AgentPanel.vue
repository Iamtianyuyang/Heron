<script setup lang="ts">
import { computed, inject, nextTick, ref, watch } from "vue";
import { AgentSessionKey } from "../composables/useAgentSession";
import { WorkspaceKey } from "../composables/useWorkspace";
import AgentConfirmation from "./agent/AgentConfirmation.vue";
import AgentContextBar from "./agent/AgentContextBar.vue";
import AgentConversation from "./agent/AgentConversation.vue";
import AgentMessage from "./agent/AgentMessage.vue";
import AgentPromptInput from "./agent/AgentPromptInput.vue";

const emit = defineEmits<{ hide: [] }>();

const agent = inject(AgentSessionKey)!;
const workspace = inject(WorkspaceKey)!;
const sessionRootMatches = computed(
  () => Boolean(agent.sessionRoot) && workspace.state.project?.root === agent.sessionRoot,
);
const applyChange = computed(() =>
  sessionRootMatches.value ? agent.applyAgentFileChange : undefined,
);
const openAgentFile = computed(() =>
  sessionRootMatches.value ? workspace.selectCode : undefined,
);
const { state, configured, runtimeLabel, context, canCopyHistoryRaw, historyReplacementRequired } = agent;

const clearConfirm = ref(false);
let clearConfirmTimer: ReturnType<typeof setTimeout> | undefined;
const clearBlocked = computed(() => state.running || Boolean(state.live));
const canClear = computed(() => !clearBlocked.value && state.messages.length > 0);

function cancelClear() {
  clearConfirm.value = false;
  if (clearConfirmTimer !== undefined) {
    clearTimeout(clearConfirmTimer);
    clearConfirmTimer = undefined;
  }
}

function requestClear() {
  if (!canClear.value) {
    return;
  }
  clearConfirm.value = true;
  if (clearConfirmTimer !== undefined) clearTimeout(clearConfirmTimer);
  clearConfirmTimer = setTimeout(cancelClear, 6000);
}

function confirmClear() {
  cancelClear();
  agent.clear();
}

watch(clearBlocked, (blocked) => {
  if (blocked) cancelClear();
});

const reasoningLabel = computed(() => {
  const settings = state.settings;
  if (!settings) {
    return "";
  }
  const capability = state.runtimeCapabilities.find(
    (item) => item.runtime === settings.agentRuntime,
  );
  if (
    !capability ||
    capability.reasoning.state === "unsupported" ||
    capability.reasoning.state === "discovery_failed"
  ) {
    return "";
  }
  const acpOption = state.agentCatalog?.configOptions.find(
    (option) =>
      option.category === "thought_level" ||
      ["thought_level", "reasoning", "reasoning_effort"].includes(option.id),
  );
  if (acpOption) {
    const saved =
      state.runtimeSettings?.runtime === settings.agentRuntime
        ? state.runtimeSettings.config.find(
            (selection) => selection.optionId === acpOption.id,
          )?.value
        : undefined;
    return saved ?? acpOption.current ?? "";
  }
  const model =
    state.agentModels.find((item) => item.id === settings.agentModel) ??
    state.agentModels.find((item) => item.current);
  return state.runtimeSettings?.reasoning || model?.defaultReasoning || "";
});

const conversation = ref<InstanceType<typeof AgentConversation> | null>(null);

type ConnectionStatus =
  | "loading"
  | "unconfigured"
  | "ready"
  | "running"
  | "connected"
  | "failed"
  | "permission";

const connection = computed<ConnectionStatus>(() => {
  if (state.settingsLoading) {
    return "loading";
  }
  if (!configured.value) {
    return "unconfigured";
  }
  if (state.permission) {
    return "permission";
  }
  if (state.sendFailed) {
    return "failed";
  }
  if (state.running) {
    return "running";
  }
  return state.connected ? "connected" : "ready";
});

const statusLabel = computed(() => {
  switch (connection.value) {
    case "loading":
      return "读取设置";
    case "unconfigured":
      return "未连接";
    case "permission":
      return "需要授权";
    case "failed":
      return "连接失败";
    case "running":
      return "运行中";
    case "connected":
      return "已连接";
    default:
      return "已配置";
  }
});

const statusHint = computed(() => {
  switch (connection.value) {
    case "loading":
      return "正在读取本地 Agent 设置";
    case "unconfigured":
      return "尚未配置本地 Agent";
    case "permission":
      return "Agent 正在等待你的授权决定";
    case "failed":
      return state.error ?? "最近一次会话连接失败";
    case "running":
      return "Agent 正在回复";
    case "connected":
      return "最近一次会话已成功返回";
    default:
      return "发送消息时启动本地 Agent 会话";
  }
});

const subtitle = computed(() => {
  if (!configured.value) {
    return "尚未配置";
  }
  const model = state.settings?.agentModel;
  return `${runtimeLabel.value}${model ? ` · ${model}` : ""}`;
});

const composerPlaceholder = computed(() => {
  if (state.settingsLoading) {
    return "正在读取 Agent 设置…";
  }
  if (!configured.value) {
    return "先配置本地 Agent";
  }
  return "询问当前代码、算法或实验…";
});

const programTitle = computed(
  () => state.settings?.agentProgram ?? "尚未配置 Agent 程序",
);

function hidePanel() {
  emit("hide");
}

const historyCopy = ref<"idle" | "copied" | "failed">("idle");

async function copyHistoryRaw() {
  historyCopy.value = (await agent.copyHistoryRaw()) ? "copied" : "failed";
}

watch(
  () => state.historyWarning,
  () => {
    historyCopy.value = "idle";
  },
);

watch(
  () => state.permission?.id,
  (id) => {
    if (id) {
      void nextTick(() => conversation.value?.scrollToBottom());
    }
  },
);
</script>

<template>
  <div class="panel agent-panel">
    <header class="agent-head">
      <span class="agent-mark" aria-hidden="true">
        <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
          <path d="M12 3.5v3M12 17.5v3M3.5 12h3M17.5 12h3M6 6l2.1 2.1M15.9 15.9 18 18M18 6l-2.1 2.1M8.1 15.9 6 18" />
          <circle cx="12" cy="12" r="2.6" />
        </svg>
      </span>
      <span class="agent-sub" :title="programTitle">{{ subtitle }}</span>
      <span
        class="agent-status"
        :class="`is-${connection}`"
        role="status"
        :title="statusHint"
      >
        <span class="agent-status-dot" aria-hidden="true" />
        {{ statusLabel }}
      </span>
      <div class="agent-actions">
        <button
          class="icon-button"
          type="button"
          title="Agent 设置"
          aria-label="Agent 设置"
          @click="agent.openSettings"
        >
          <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <circle cx="12" cy="12" r="2.4" />
            <path d="M12 4.5v2M12 17.5v2M4.5 12h2M17.5 12h2M6.7 6.7l1.4 1.4M15.9 15.9l1.4 1.4M17.3 6.7l-1.4 1.4M8.1 15.9l-1.4 1.4" />
          </svg>
        </button>
        <button
          class="icon-button"
          type="button"
          :title="clearBlocked ? '请先停止当前回复，再清空对话' : '清空对话'"
          aria-label="清空对话"
          :disabled="!canClear"
          @click="requestClear"
        >
          <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true">
            <path d="M5 7h14M9.5 7V5.5h5V7M8 7l.7 11.5h6.6L16 7M10.5 10v5.5M13.5 10v5.5" />
          </svg>
        </button>
        <button
          class="icon-button"
          type="button"
          title="隐藏 Agent 面板"
          aria-label="隐藏 Agent 面板"
          @click="hidePanel"
        >
          <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M5 12h14M13 6l6 6-6 6" />
          </svg>
        </button>
      </div>
    </header>

    <div v-if="clearConfirm" class="agent-clear-confirm" role="alertdialog" aria-label="确认清空对话">
        <span>将删除当前项目的对话记录。</span>
        <button class="agent-clear-confirm-action is-danger" type="button" @click="confirmClear">清空</button>
        <button class="agent-clear-cancel" type="button" @click="cancelClear">取消</button>
      </div>

    <AgentContextBar :context="context" />

    <div v-if="state.historyWarning" class="agent-history-warning" role="alert">
      <p>{{ state.historyWarning }}</p>
      <p v-if="state.historyWarningDetail" class="agent-history-warning-detail">{{ state.historyWarningDetail }}</p>
      <div class="agent-history-warning-actions">
        <button
          v-if="canCopyHistoryRaw"
          class="secondary-button is-small"
          type="button"
          :disabled="historyCopy === 'copied'"
          @click="copyHistoryRaw"
        >
          {{ historyCopy === "copied" ? "已复制" : historyCopy === "failed" ? "复制失败" : "复制原始内容" }}
        </button>
        <button
          v-if="!historyReplacementRequired"
          class="secondary-button is-small"
          type="button"
          @click="agent.dismissHistoryWarning"
        >
          关闭
        </button>
      </div>
    </div>

    <div class="agent-chat">
      <AgentConversation ref="conversation">
        <div v-if="state.messages.length === 0 && !state.live" class="agent-empty">
          <span class="agent-empty-mark" aria-hidden="true">
            <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
              <path d="M4.75 5.75h14.5v9.5h-8.1L6.4 18.4v-3.15H4.75z" />
              <path d="M8.5 9.5h.01M12 9.5h.01M15.5 9.5h.01" stroke-width="2.2" />
            </svg>
          </span>
          <template v-if="state.settingsLoading">
            <h2>正在读取 Agent 设置…</h2>
          </template>
          <template v-else-if="!configured">
            <h2>未连接 Coding Agent</h2>
            <p>
              配置本地 Agent 后，消息会在打开的项目目录内运行。未配置时不会产生任何回复。
            </p>
            <button class="primary-button agent-empty-action" type="button" @click="agent.openSettings">
              配置本地 Agent
            </button>
          </template>
          <template v-else>
            <h2>问当前代码、算法或实验</h2>
            <p>
              Agent 会收到当前项目、文件、选中范围和打开的理论文档。解释是协助，不是验证结论。
            </p>
            <div class="agent-suggestions">
              <button
                class="suggestion"
                type="button"
                @click="state.prompt = '解释当前选区在求解器中的作用，以及它依赖的数学原理。'"
              >
                解释当前选区
              </button>
              <button
                class="suggestion"
                type="button"
                @click="state.prompt = '指出当前实现与理论文档可能不一致的地方，并说明哪部分尚未验证。'"
              >
                对照理论文档
              </button>
            </div>
          </template>
        </div>

        <AgentMessage
          v-for="message in state.messages"
          :key="message.id"
          :role="message.role"
          :text="message.text"
          :blocks="message.blocks"
          :task="message.task"
          :apply-change="applyChange"
          :open-file="openAgentFile"
        />

        <AgentMessage
          v-if="state.live"
          role="agent"
          :text="state.live.text"
          :blocks="state.live.blocks"
          :task="state.live.task"
          streaming
          :apply-change="applyChange"
          :open-file="openAgentFile"
        />

        <AgentConfirmation
          v-if="state.permission"
          :request="state.permission"
          :busy="state.permissionBusy"
          @respond="agent.respond"
        />

        <div v-if="state.error" class="agent-failure" role="alert">
          <div class="agent-failure-head">
            {{ state.sendFailed ? "连接失败" : "Agent 错误" }}
          </div>
          <p>{{ state.error }}</p>
          <div class="agent-failure-actions">
            <button class="secondary-button is-small" type="button" @click="agent.dismissError">
              关闭
            </button>
            <button class="secondary-button is-small" type="button" @click="agent.openSettings">
              检查设置
            </button>
          </div>
        </div>
      </AgentConversation>
    </div>

    <AgentPromptInput
      v-model="state.prompt"
      :disabled="!configured || state.settingsLoading"
      :running="state.running"
      :placeholder="composerPlaceholder"
      :runtime-label="runtimeLabel"
      :model-label="state.settings?.agentModel ?? ''"
      :reasoning-label="reasoningLabel"
      :permission="state.settings?.agentPermission ?? 'ask'"
      :permission-busy="state.permissionSaving"
      :configured="configured"
      @send="agent.send"
      @stop="agent.stop"
      @open-settings="agent.openSettings"
      @update-permission="agent.setPermission"
    />
  </div>
</template>

<style scoped>
.agent-head {
  flex: none;
  height: 34px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 8px 0 10px;
  border-bottom: 1px solid var(--line);
  background: var(--canvas);
}

.agent-mark {
  flex: none;
  width: 24px;
  height: 24px;
  display: grid;
  place-items: center;
  border: 1px solid var(--accent-line);
  border-radius: 7px;
  background: var(--accent-soft);
  color: var(--accent);
}

.agent-sub {
  min-width: 0;
  max-width: 150px;
  overflow: hidden;
  color: var(--muted);
  font: var(--type-meta) var(--sans);
  white-space: nowrap;
  text-overflow: ellipsis;
}

.agent-status {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  margin-left: auto;
  color: var(--muted);
  font-size: var(--type-meta);
  white-space: nowrap;
}

.agent-status-dot {
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: var(--faint);
}

.agent-status.is-ready .agent-status-dot {
  background: var(--line-strong);
}

.agent-status.is-connected {
  color: var(--accent);
}

.agent-status.is-connected .agent-status-dot,
.agent-status.is-running .agent-status-dot {
  background: var(--accent);
}

.agent-status.is-running {
  color: var(--accent);
}

.agent-status.is-running .agent-status-dot {
  animation: agent-pulse 1.4s ease-in-out infinite;
}

.agent-status.is-permission,
.agent-status.is-failed {
  color: var(--danger);
}

.agent-status.is-permission .agent-status-dot,
.agent-status.is-failed .agent-status-dot {
  background: var(--danger);
}

.agent-clear-confirm {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 5px 10px;
  border-bottom: 1px solid var(--line);
  background: var(--canvas);
  color: var(--body);
  font-size: var(--type-meta);
}

.agent-clear-confirm span {
  flex: 1;
  min-width: 0;
}

.agent-clear-confirm-action.is-danger {
  border-color: var(--danger);
  color: var(--danger);
}

.agent-actions {
  flex: none;
  display: flex;
  align-items: center;
  gap: 1px;
}

.agent-actions .icon-button {
  width: 24px;
  height: 24px;
}

.agent-chat {
  flex: 1;
  min-height: 0;
  display: flex;
  background: var(--canvas);
}

.agent-history-warning {
  flex: none;
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin: 8px 8px 0;
  padding: 7px 8px;
  border: 1px solid #ecd7d2;
  border-radius: 8px;
  background: var(--danger-soft);
}

.agent-history-warning p {
  flex: 1;
  min-width: 0;
  margin: 0;
  color: var(--danger);
  font-size: var(--type-meta);
  line-height: 1.5;
  overflow-wrap: anywhere;
}

.agent-history-warning .secondary-button {
  flex: none;
}

.agent-history-warning-actions {
  flex: none;
  display: flex;
  gap: 6px;
}

.agent-empty {
  min-height: 260px;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  padding: 24px 18px;
  text-align: center;
}

.agent-empty-mark {
  width: 36px;
  height: 36px;
  display: grid;
  place-items: center;
  margin-bottom: 10px;
  border: 1px solid var(--accent-line);
  border-radius: 10px;
  background: var(--accent-soft);
  color: var(--accent);
}

.agent-empty h2 {
  margin: 0 0 7px;
  color: var(--ink);
  font-size: var(--type-label);
  font-weight: 650;
}

.agent-empty p {
  max-width: 280px;
  margin: 0;
  color: var(--muted);
  font-size: var(--type-ui);
  line-height: 1.65;
}

.agent-empty-action {
  margin-top: 12px;
}

.agent-suggestions {
  width: 100%;
  display: grid;
  gap: 6px;
  margin-top: 16px;
}

.suggestion {
  width: 100%;
  padding: 9px 12px;
  border: 1px solid var(--line);
  border-radius: 8px;
  background: var(--canvas);
  color: var(--body);
  font-size: var(--type-meta);
  text-align: left;
  transition:
    border-color var(--motion-hover, 160ms) var(--ease-out, ease),
    background-color var(--motion-hover, 160ms) var(--ease-out, ease);
}

.suggestion:hover {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: var(--accent);
}

.agent-failure {
  margin: 10px 0;
  padding: 9px 10px;
  border: 1px solid #ecd7d2;
  border-radius: 8px;
  background: var(--danger-soft);
}

.agent-failure-head {
  color: var(--danger);
  font-size: var(--type-meta);
  font-weight: 650;
}

.agent-failure p {
  margin: 5px 0 8px;
  color: var(--danger);
  font-size: var(--type-meta);
  line-height: 1.5;
  overflow-wrap: anywhere;
}

.agent-failure-actions {
  display: flex;
  justify-content: flex-end;
  gap: 6px;
}

@keyframes agent-pulse {
  50% {
    opacity: 0.35;
  }
}

@media (prefers-reduced-motion: reduce) {
  .agent-status.is-running .agent-status-dot {
    animation: none;
  }
}
</style>
