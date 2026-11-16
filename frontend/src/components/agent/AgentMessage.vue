<script setup lang="ts">
// Message layout follows shadcn-vue AI Elements Message / MessageContent.
import { computed } from "vue";
import { renderAgentMarkdown } from "../../lib/markdown";
import type { AgentBlock } from "../../composables/agentTranscript";
import AgentTool from "./AgentTool.vue";

const props = defineProps<{
  role: "user" | "agent";
  text: string;
  blocks: AgentBlock[];
  streaming?: boolean;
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
</script>

<template>
  <div class="agent-message" :class="role === 'user' ? 'is-user' : 'is-agent'">
    <template v-if="role === 'user'">
      <p class="message-text">{{ text }}</p>
    </template>
    <template v-else>
      <span class="message-role">AGENT</span>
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
          <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
            <circle cx="12" cy="12" r="8.5" />
            <path d="M12 8v4.5M12 15.6h.01" />
          </svg>
          <span>{{ item.block.text }}</span>
        </div>
        <AgentTool v-else :block="item.block" />
      </template>
      <p v-if="!blocks.length && !streaming && text" class="message-text">{{ text }}</p>
      <p v-if="streaming" class="agent-streaming" role="status">
        {{ streamingLabel }}<span class="stream-caret" aria-hidden="true" />
      </p>
    </template>
  </div>
</template>

<style scoped>
.agent-markdown {
  min-width: 0;
  max-width: 100%;
  overflow-wrap: anywhere;
}

.agent-markdown :deep(h1) {
  font-size: 15px;
}

.agent-markdown :deep(h2) {
  font-size: 13px;
}

.agent-markdown :deep(pre) {
  max-width: 100%;
  font-size: 10px;
}

.agent-markdown :deep(code) {
  overflow-wrap: anywhere;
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

.agent-markdown > :last-child {
  margin-bottom: 0;
}

.agent-notice {
  display: flex;
  align-items: flex-start;
  gap: 5px;
  margin: 4px 0 7px;
  padding: 4px 6px;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--shell);
  color: var(--muted);
  font-size: 10px;
  line-height: 1.45;
  overflow-wrap: anywhere;
}

.agent-notice svg {
  flex: none;
  margin-top: 1px;
}

.agent-notice.is-error {
  border-color: #ecd7d2;
  background: var(--danger-soft);
  color: var(--danger);
}

.agent-streaming {
  margin: 2px 0 0;
  color: var(--muted);
  font-size: 10px;
}

@media (prefers-reduced-motion: reduce) {
  .stream-caret {
    animation: none;
  }
}
</style>
