<script setup lang="ts">
import { computed, defineAsyncComponent, inject, nextTick, ref, watch } from "vue";
import type { DockviewPanelApi } from "dockview-vue";
import { AgentSessionKey } from "../composables/useAgentSession";
import AgentConfirmation from "./agent/AgentConfirmation.vue";
import AgentContextBar from "./agent/AgentContextBar.vue";
import AgentConversation from "./agent/AgentConversation.vue";
import AgentMessage from "./agent/AgentMessage.vue";
import AgentPromptInput from "./agent/AgentPromptInput.vue";

const AgentSettingsDialog = defineAsyncComponent(
  () => import("./AgentSettingsDialog.vue"),
);

const props = defineProps<{
  panelApi: DockviewPanelApi;
}>();

const agent = inject(AgentSessionKey)!;
const { state, configured, label, runtimeLabel, context } = agent;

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

const composerPlaceholder = computed(() => {
  if (state.settingsLoading) {
    return "正在读取 Agent 设置…";
  }
  if (!configured.value) {
    return "先配置本地 Agent";
  }
  return "询问当前代码、算法或实验…";
});

const composerNote = computed(() => {
  if (!configured.value) {
    return "未连接 · 配置后发送";
  }
  const model = state.settings?.agentModel;
  return `${runtimeLabel.value}${model ? ` · ${model}` : ""} · 单轮会话 · 项目目录`;
});

const programTitle = computed(
  () => state.settings?.agentProgram ?? "尚未配置 Agent 程序",
);

function hidePanel() {
  props.panelApi.close();
}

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
    <div class="agent-head">
      <span class="agent-name">Coding Agent</span>
      <span
        class="agent-status"
        :class="`is-${connection}`"
        role="status"
        :title="statusHint"
      >
        {{ statusLabel }}
      </span>
      <span class="agent-chip" :class="{ 'is-empty': !configured }" :title="programTitle">
        {{ label }}
      </span>
      <span class="agent-head-spacer" />
      <button
        class="icon-button"
        type="button"
        title="Agent 设置"
        aria-label="Agent 设置"
        @click="agent.openSettings"
      >
        <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <circle cx="12" cy="12" r="2.4" />
          <path d="M12 4.5v2M12 17.5v2M4.5 12h2M17.5 12h2M6.7 6.7l1.4 1.4M15.9 15.9l1.4 1.4M17.3 6.7l-1.4 1.4M8.1 15.9l-1.4 1.4" />
        </svg>
      </button>
      <button
        class="icon-button"
        type="button"
        title="清空对话"
        aria-label="清空对话"
        :disabled="state.messages.length === 0 && !state.live"
        @click="agent.clear"
      >
        <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true">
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
        <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M5 12h14M13 6l6 6-6 6" />
        </svg>
      </button>
    </div>

    <AgentContextBar :context="context" />

    <AgentConversation ref="conversation">
      <div v-if="state.messages.length === 0 && !state.live" class="agent-empty">
        <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M4.75 5.75h14.5v9.5h-8.1L6.4 18.4v-3.15H4.75z" />
          <path d="M8.5 9.5h.01M12 9.5h.01M15.5 9.5h.01" stroke-width="2.2" />
        </svg>
        <template v-if="state.settingsLoading">
          <p>正在读取 Agent 设置…</p>
        </template>
        <template v-else-if="!configured">
          <h2>未连接 Coding Agent</h2>
          <p>
            还没有配置本地 Agent。配置程序与参数后，Agent 会在打开的项目目录内运行；未配置时不会产生任何回复。
          </p>
          <button class="secondary-button" type="button" @click="agent.openSettings">
            配置本地 Agent
          </button>
        </template>
        <template v-else>
          <h2>基于当前科研上下文提问</h2>
          <p>
            Agent 会收到当前项目、文件、选中范围和打开的理论文档。解释只是协助，不是验证结论；只有源码、测试和运行记录能作为证据。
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
          <p class="agent-small-note">
            工具调用与授权请求会出现在对话中；参数和输出只在适配器实际提供时显示。
          </p>
        </template>
      </div>

      <AgentMessage
        v-for="message in state.messages"
        :key="message.id"
        :role="message.role"
        :text="message.text"
        :blocks="message.blocks"
      />

      <AgentMessage
        v-if="state.live"
        role="agent"
        :text="state.live.text"
        :blocks="state.live.blocks"
        streaming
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

    <AgentPromptInput
      v-model="state.prompt"
      :disabled="!configured || state.settingsLoading"
      :running="state.running"
      :placeholder="composerPlaceholder"
      :note="composerNote"
      @send="agent.send"
      @stop="agent.stop"
    />

    <AgentSettingsDialog v-if="state.settingsOpen" />
  </div>
</template>

<style scoped>
.agent-head {
  gap: 5px;
  padding: 0 6px 0 9px;
}

.agent-status {
  flex: none;
  max-width: 84px;
  overflow: hidden;
  padding: 1px 5px;
  border: 1px solid var(--line);
  border-radius: 3px;
  background: var(--shell);
  color: var(--muted);
  font: 8.5px var(--mono);
  white-space: nowrap;
  text-overflow: ellipsis;
}

.agent-status.is-connected {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: var(--accent);
}

.agent-status.is-ready {
  border-color: var(--line-strong);
  background: var(--canvas);
  color: var(--body);
}

.agent-status.is-running {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: var(--accent);
}

.agent-status.is-running::before {
  content: "";
  display: inline-block;
  width: 4px;
  height: 4px;
  margin-right: 3px;
  border-radius: 50%;
  background: var(--accent);
  vertical-align: 1px;
}

.agent-status.is-permission {
  border-color: #e3c9c3;
  background: #fbf0ee;
  color: var(--danger);
}

.agent-status.is-failed {
  border-color: #ecd7d2;
  background: var(--danger-soft);
  color: var(--danger);
}

.agent-status.is-unconfigured {
  border-color: var(--line);
  background: var(--shell);
  color: var(--muted);
}

.agent-head .agent-chip {
  min-width: 0;
  flex-shrink: 1;
}

.agent-head .icon-button {
  width: 26px;
  height: 26px;
}

.agent-failure {
  margin: 8px 0;
  padding: 7px 8px;
  border: 1px solid #ecd7d2;
  border-radius: 5px;
  background: var(--danger-soft);
}

.agent-failure-head {
  color: var(--danger);
  font-size: 10.5px;
  font-weight: 650;
}

.agent-failure p {
  margin: 4px 0 6px;
  color: var(--danger);
  font-size: 10px;
  line-height: 1.5;
  overflow-wrap: anywhere;
}

.agent-failure-actions {
  display: flex;
  justify-content: flex-end;
  gap: 5px;
}
</style>
