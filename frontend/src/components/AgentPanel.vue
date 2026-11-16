<script setup lang="ts">
import { computed, defineAsyncComponent, inject, nextTick, ref, watch } from "vue";
import type { DockviewPanelApi } from "dockview-vue";
import { AgentSessionKey } from "../composables/useAgentSession";
import { basename } from "../lib/files";

const DiffViewer = defineAsyncComponent(
  () => import("./DiffViewer.vue"),
);

const AgentSettingsDialog = defineAsyncComponent(
  () => import("./AgentSettingsDialog.vue"),
);

const props = defineProps<{
  panelApi: DockviewPanelApi;
}>();

const agent = inject(AgentSessionKey)!;
const { state, configured, label, context } = agent;

const scrollRef = ref<HTMLDivElement | null>(null);
const selectedChangeIndex = ref(0);

const pendingReview = computed(() => {
  for (let index = state.messages.length - 1; index >= 0; index -= 1) {
    const message = state.messages[index];
    if (message.role === "agent" && message.changes.length > 0) {
      return { message, changes: message.changes };
    }
  }
  return null;
});

const selectedChange = computed(
  () => pendingReview.value?.changes[selectedChangeIndex.value] ?? null,
);

watch(
  () => pendingReview.value?.message.id,
  () => {
    selectedChangeIndex.value = 0;
  },
);

watch(
  () => [state.messages.length, state.streaming, state.permission, state.error],
  () => {
    void nextTick(() => {
      const target = scrollRef.value;
      if (target) {
        target.scrollTop = target.scrollHeight;
      }
    });
  },
  { deep: true },
);

function hidePanel() {
  props.panelApi.close();
}

const contextLine = computed(() => {
  if (context.value.startLine === null) {
    return null;
  }
  return context.value.startLine === context.value.endLine
    ? `L${context.value.startLine}`
    : `L${context.value.startLine}–${context.value.endLine}`;
});
</script>

<template>
  <div class="panel agent-panel">
    <div class="agent-head">
      <span class="agent-name">Coding Agent</span>
      <span class="agent-chip" :class="{ 'is-empty': !configured }">
        {{ label }}
      </span>
      <span v-if="state.running" class="agent-live">运行中</span>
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
        :disabled="state.messages.length === 0"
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

    <div class="agent-context">
      <span v-if="context.filePath" class="context-chip" :title="context.filePath">
        {{ context.fileLabel }}<span v-if="contextLine"> · {{ contextLine }}</span>
      </span>
      <span v-else class="context-chip is-empty">未选择文件</span>
      <span v-if="context.theoryPath" class="context-chip is-theory" :title="context.theoryPath">
        {{ basename(context.theoryPath) }}
      </span>
      <span class="context-note">上下文随提问发送</span>
    </div>

    <div ref="scrollRef" class="agent-scroll" aria-live="polite">
      <div v-if="state.messages.length === 0 && !state.running" class="agent-empty">
        <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M4.75 5.75h14.5v9.5h-8.1L6.4 18.4v-3.15H4.75z" />
          <path d="M8.5 9.5h.01M12 9.5h.01M15.5 9.5h.01" stroke-width="2.2" />
        </svg>
        <template v-if="state.settingsLoading">
          <p>正在读取 Agent 设置…</p>
        </template>
        <template v-else-if="!configured">
          <h2>配置一个本地 Coding Agent</h2>
          <p>
            Agent 通过 ACP 在打开的项目目录内运行。配置程序与参数后，可从当前文件、选中代码和理论文档发起提问。
          </p>
          <button class="secondary-button" type="button" @click="agent.openSettings">
            配置 ACP Agent
          </button>
        </template>
        <template v-else>
          <h2>基于当前科研上下文提问</h2>
          <p>
            Agent 会收到当前文件、选中范围和当前理论文档。解释只是协助，不是验证结论；只有源码、测试和运行记录能作为证据。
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
            工具权限会在此请求；工具日志与自动化实验输出尚未接入。
          </p>
        </template>
      </div>

      <div
        v-for="message in state.messages"
        :key="message.id"
        class="agent-message"
        :class="message.role === 'user' ? 'is-user' : 'is-agent'"
      >
        <template v-if="message.role === 'agent'">
          <span class="message-role">AGENT</span>
          <p class="message-text">{{ message.text }}</p>
          <ul v-if="message.notices.length" class="agent-notices">
            <li v-for="(notice, index) in message.notices" :key="index">{{ notice }}</li>
          </ul>
        </template>
        <p v-else class="message-text">{{ message.text }}</p>
      </div>

      <div v-if="state.running" class="agent-message is-agent">
        <span class="message-role">AGENT</span>
        <p class="message-text">
          {{ state.streaming || "正在读取项目并思考…" }}<span class="stream-caret" aria-hidden="true" />
        </p>
      </div>

      <div v-if="pendingReview" class="agent-review">
        <div class="agent-review-head">
          <span class="agent-review-title">提议修改 · 未应用</span>
          <span class="agent-review-note">应用、报告与提交尚未接入</span>
        </div>
        <div class="agent-change-tabs">
          <button
            v-for="(change, index) in pendingReview.changes"
            :key="`${change.path}-${index}`"
            class="agent-change-tab"
            :class="{ 'is-active': index === selectedChangeIndex }"
            type="button"
            :title="change.path"
            @click="selectedChangeIndex = index"
          >
            {{ change.path }}
          </button>
        </div>
        <Suspense v-if="selectedChange">
          <DiffViewer
            :path="selectedChange.path"
            :original="selectedChange.oldText ?? ''"
            :modified="selectedChange.newText"
          />
          <template #fallback>
            <p class="panel-loading">正在加载 Diff…</p>
          </template>
        </Suspense>
        <div class="agent-review-actions">
          <button
            class="secondary-button is-small"
            type="button"
            disabled
            title="应用修改、生成报告和提交的流程尚未接入"
          >
            应用修改
          </button>
        </div>
      </div>

      <div v-if="state.permission" class="permission-card" role="alertdialog" aria-label="Agent 权限请求">
        <div class="permission-title">{{ state.permission.title }}</div>
        <p>Agent 请求在项目目录内执行操作。选择一次响应；超时会被拒绝。</p>
        <div class="permission-options">
          <button
            v-for="option in state.permission.options"
            :key="option.optionId"
            class="secondary-button is-small"
            :class="{ 'is-primary': !option.kind.startsWith('reject') }"
            type="button"
            :disabled="state.permissionBusy"
            @click="agent.respond(option.optionId)"
          >
            {{ option.name }}
          </button>
        </div>
      </div>

      <p v-if="state.error" class="agent-error" role="alert">{{ state.error }}</p>
    </div>

    <form class="agent-composer" @submit.prevent="agent.send">
      <textarea
        v-model="state.prompt"
        rows="2"
        :disabled="!configured || state.running"
        :placeholder="configured ? '询问当前代码、算法或实验…' : '先配置本地 ACP Agent'"
        aria-label="给 Coding Agent 的消息"
        @keydown.enter.exact.prevent="agent.send"
      />
      <div class="agent-composer-foot">
        <span class="agent-small-note">ACP · 单轮 · 项目目录 · 工具由适配器管理</span>
        <button
          v-if="state.running"
          class="secondary-button is-small"
          type="button"
          @click="agent.stop"
        >
          停止
        </button>
        <button
          v-else
          class="send-button"
          type="submit"
          :disabled="!configured || !state.prompt.trim()"
          title="发送消息"
          aria-label="发送消息"
        >
          <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M12 19V5M6.5 10.5 12 5l5.5 5.5" />
          </svg>
        </button>
      </div>
    </form>

    <AgentSettingsDialog v-if="state.settingsOpen" />
  </div>
</template>
