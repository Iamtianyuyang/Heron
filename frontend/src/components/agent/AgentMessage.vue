<script setup lang="ts">
import { computed, inject, ref } from "vue";
import { BridgeKey } from "../../lib/bridge";
import { errorMessage } from "../../lib/errors";
import { externalHref, isExternalHref, renderAgentMarkdown } from "../../lib/markdown";
import type { AgentBlock, PartitionTask } from "../../composables/agentTranscript";
import AgentTool from "./AgentTool.vue";
import type { AgentChange, AppliedAgentChange } from "../../lib/types";

const props = defineProps<{
  role: "user" | "agent";
  text: string;
  blocks: AgentBlock[];
  streaming?: boolean;
  task?: PartitionTask;
  applyChange?: (
    change: AgentChange,
    options?: { refreshOnly?: boolean },
  ) => Promise<AppliedAgentChange>;
  openFile?: (path: string) => void;
}>();

const renderedBlocks = computed(() =>
  props.blocks.map((block) => ({
    block,
    html: block.type === "text" ? renderAgentMarkdown(block.text) : "",
  })),
);

const streamingLabel = computed(() =>
  props.blocks.length === 0 ? "正在等待 Agent 输出…" : "Agent 正在回复…",
);

const bridge = inject(BridgeKey, null);
const linkError = ref<string | null>(null);

async function onClick(event: MouseEvent) {
  const anchor = (event.target as Element | null)?.closest("a");
  if (!anchor) {
    return;
  }
  // The renderer sets target="_blank"; the webview must never navigate or
  // attempt a new window, so every anchor click stays here, including an
  // anchor whose href is missing or empty.
  event.preventDefault();
  const href = anchor.getAttribute("href");
  if (!href) {
    return;
  }
  const trimmed = href.trim();
  if (!isExternalHref(trimmed)) {
    return;
  }
  const open = bridge?.openExternalUrl;
  if (!open) {
    return;
  }
  try {
    await open(externalHref(trimmed));
    linkError.value = null;
  } catch (cause) {
    linkError.value = errorMessage(cause);
  }
}
</script>

<template>
  <div
    class="agent-message"
    :class="role === 'user' ? 'is-user' : 'is-agent'"
    @click="onClick"
  >
    <template v-if="task?.kind === 'partition'">
      <p class="partition-summary" role="status">
        <template v-if="role === 'user'">AI 分区请求</template>
        <template v-else-if="task.status === 'success'">已生成 {{ task.count }} 个分区草稿，请在文档区域逐条确认。</template>
        <template v-else-if="task.status === 'failed'">AI 分区未能生成可用草稿，无法解析响应或请求未完成。</template>
        <template v-else>正在生成分区草稿…</template>
      </p>
      <details v-if="text" class="partition-details">
        <summary>{{ role === 'user' ? '查看原始提示词' : '查看原始响应' }}</summary>
        <pre>{{ text }}</pre>
      </details>
    </template>
    <template v-else-if="role === 'user'">
      <p class="message-text">{{ text }}</p>
    </template>
    <template v-else>
      <template v-for="(item, index) in renderedBlocks" :key="index">
        <div
          v-if="item.block.type === 'text'"
          class="agent-markdown markdown"
          v-html="item.html"
        />
        <div
          v-else-if="item.block.type === 'notice'"
          class="agent-notice"
          :class="{ 'is-error': item.block.error }"
        >
          <svg viewBox="0 0 24 24" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
            <circle cx="12" cy="12" r="8.5" />
            <path d="M12 8v4.5M12 15.6h.01" />
          </svg>
          <span>{{ item.block.text }}</span>
        </div>
        <AgentTool
          v-else
          :block="item.block"
          :apply-change="applyChange"
          :open-file="openFile"
        />
      </template>
      <div v-if="linkError" class="agent-notice is-error" role="alert">
        <svg viewBox="0 0 24 24" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
          <circle cx="12" cy="12" r="8.5" />
          <path d="M12 8v4.5M12 15.6h.01" />
        </svg>
        <span>无法打开链接：{{ linkError }}</span>
      </div>
      <p v-if="!blocks.length && !streaming && text" class="message-text">{{ text }}</p>
      <p v-if="streaming" class="agent-streaming" role="status">
        {{ streamingLabel }}<span class="stream-caret" aria-hidden="true" />
      </p>
    </template>
  </div>
</template>

<style scoped>
.agent-message {
  margin: 0 0 14px;
  font-size: var(--type-ui);
  line-height: 1.68;
}

.agent-message.is-user {
  max-width: 92%;
  margin-left: auto;
  padding: 8px 11px;
  border: 0;
  border-radius: 12px;
  background: var(--accent-soft);
  color: #233f4d;
  font-size: var(--type-meta);
  line-height: 1.6;
}

.agent-message.is-agent {
  padding: 0 1px;
  color: var(--body);
}

.partition-summary { margin: 0; overflow-wrap: anywhere; }
.partition-details { max-width: 100%; min-width: 0; margin-top: 4px; }
.partition-details summary { cursor: pointer; color: var(--muted); }
.partition-details pre {
  max-width: 100%;
  max-height: 240px;
  overflow: auto;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font: var(--type-meta)/1.55 var(--mono);
}

.message-text {
  margin: 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.agent-markdown {
  min-width: 0;
  max-width: 100%;
  overflow-wrap: anywhere;
}

.agent-markdown :deep(p) {
  margin: 0 0 8px;
}

.agent-markdown :deep(p:last-child) {
  margin-bottom: 0;
}

.agent-markdown :deep(h1) {
  margin: 2px 0 7px;
  font-size: var(--type-label);
}

.agent-markdown :deep(h2),
.agent-markdown :deep(h3) {
  margin: 10px 0 5px;
  font-size: var(--type-ui);
}

.agent-markdown :deep(ul),
.agent-markdown :deep(ol) {
  margin: 4px 0 8px;
  padding-left: 18px;
}

.agent-markdown :deep(li) {
  margin: 2px 0;
}

.agent-markdown :deep(code) {
  padding: 1px 4px;
  border-radius: 4px;
  background: var(--shell);
  font: var(--type-meta)/1.5 var(--mono);
  overflow-wrap: anywhere;
}

.agent-markdown :deep(pre) {
  max-width: 100%;
  margin: 6px 0 9px;
  padding: 8px 9px;
  overflow: auto;
  border: 1px solid var(--line);
  border-radius: 7px;
  background: var(--shell);
  font: var(--type-meta)/1.55 var(--mono);
}

.agent-markdown :deep(pre code) {
  padding: 0;
  background: transparent;
  font: inherit;
}

.agent-markdown :deep(table) {
  display: block;
  max-width: 100%;
  overflow-x: auto;
}

.agent-markdown :deep(img) {
  max-width: 100%;
  height: auto;
}

.agent-notice {
  display: flex;
  align-items: flex-start;
  gap: 5px;
  margin: 6px 0 10px;
  padding: 5px 8px;
  border: 0;
  border-radius: 6px;
  background: var(--shell);
  color: var(--muted);
  font-size: var(--type-meta);
  line-height: 1.5;
  overflow-wrap: anywhere;
}

.agent-notice svg {
  flex: none;
  margin-top: 2px;
  color: var(--faint);
}

.agent-notice.is-error {
  border: 0;
  background: var(--danger-soft);
  color: var(--danger);
}

.agent-streaming {
  margin: 2px 0 0;
  color: var(--muted);
  font-size: var(--type-meta);
}

.stream-caret {
  display: inline-block;
  width: 4px;
  height: 11px;
  margin-left: 2px;
  background: var(--accent);
  vertical-align: -1px;
  animation: agent-blink 1.1s steps(2, start) infinite;
}

@keyframes agent-blink {
  50% {
    opacity: 0;
  }
}

@media (prefers-reduced-motion: reduce) {
  .stream-caret {
    animation: none;
  }
}
</style>
