<script setup lang="ts">
import { computed, ref } from "vue";
import type { AgentContext } from "../../composables/agentTranscript";

const props = defineProps<{
  context: AgentContext;
}>();

const open = ref(false);

const range = computed(() => {
  if (props.context.startLine === null) {
    return null;
  }
  if (props.context.endLine === null) {
    return `L${props.context.startLine}`;
  }
  return props.context.endLine === props.context.startLine
    ? `L${props.context.startLine}`
    : `L${props.context.startLine}–${props.context.endLine}`;
});

const selectionLabel = computed(() => {
  if (props.context.selectionText.trim()) {
    return `${range.value} · ${props.context.selectionChars} 字符`;
  }
  return range.value;
});

const summaryItems = computed(() => {
  const items: Array<{ text: string; title: string }> = [];
  if (props.context.filePath) {
    items.push({
      text: props.context.fileLabel,
      title: props.context.filePath,
    });
  }
  if (selectionLabel.value) {
    items.push({
      text: selectionLabel.value,
      title: `${range.value ?? "选区"} · ${props.context.selectionChars} 字符`,
    });
  }
  if (props.context.theoryPath) {
    items.push({ text: "理论文档", title: props.context.theoryPath });
  }
  if (items.length === 0) {
    items.push({ text: "仅项目目录", title: props.context.projectRoot });
  }
  return items;
});

const selectionPreview = computed(() => {
  const text = props.context.selectionText;
  if (!text.trim()) {
    return "";
  }
  return text.length > 600 ? `${text.slice(0, 600)}\n…（仅显示前 600 字符）` : text;
});
</script>

<template>
  <div class="agent-context-bar">
    <button
      class="agent-context-summary"
      type="button"
      :aria-expanded="open"
      title="查看将随消息发送的上下文"
      @click="open = !open"
    >
      <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M9.5 7.5 7 10a3.5 3.5 0 0 0 5 5l2.5-2.5" />
        <path d="m14.5 16.5 2.5-2.5a3.5 3.5 0 0 0-5-5l-2.5 2.5" />
      </svg>
      <span class="agent-context-label">上下文</span>
      <span class="agent-context-items">
        <span
          v-for="(item, index) in summaryItems"
          :key="index"
          class="agent-context-item"
          :title="item.title"
        >
          {{ item.text }}
        </span>
      </span>
      <svg
        class="agent-context-chevron"
        :class="{ 'is-open': open }"
        viewBox="0 0 24 24"
        width="11"
        height="11"
        fill="none"
        stroke="currentColor"
        stroke-width="1.8"
        stroke-linecap="round"
        stroke-linejoin="round"
        aria-hidden="true"
      >
        <path d="m6 9 6 6 6-6" />
      </svg>
    </button>

    <div v-show="open" class="agent-context-details-wrap">
      <dl class="agent-context-details">
        <dt>项目</dt>
        <dd>
          <span>{{ context.projectName }}</span>
          <code>{{ context.projectRoot || "无" }}</code>
        </dd>
        <dt>当前文件</dt>
        <dd><code>{{ context.filePath ?? "无" }}</code></dd>
        <dt>选区</dt>
        <dd>
          <span v-if="selectionLabel">{{ selectionLabel }}</span>
          <span v-else>未选择代码</span>
          <pre v-if="selectionPreview" class="agent-context-selection">{{ selectionPreview }}</pre>
        </dd>
        <dt>理论文档</dt>
        <dd>
          <code>{{ context.theoryPath ?? "无" }}</code>
          <span v-if="context.theoryPath" class="agent-context-caveat">
            仅表示当前打开的文档，未建立形式关联。
          </span>
        </dd>
      </dl>
      <p class="agent-context-note">
        以上内容会在发送消息时附加给 Agent；项目目录同时作为会话工作目录。
      </p>
    </div>
  </div>
</template>

<style scoped>
.agent-context-bar {
  flex: none;
  border-bottom: 1px solid var(--line);
  background: var(--canvas);
}

.agent-context-summary {
  width: 100%;
  height: 31px;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0 10px;
  border: 0;
  background: transparent;
  color: var(--muted);
  text-align: left;
}

.agent-context-summary:hover {
  background: var(--shell);
}

.agent-context-summary > svg {
  flex: none;
  color: var(--faint);
}

.agent-context-label {
  flex: none;
  color: var(--faint);
  font-size: 9px;
}

.agent-context-items {
  min-width: 0;
  flex: 1;
  display: flex;
  align-items: center;
  gap: 6px;
  overflow: hidden;
  white-space: nowrap;
}

.agent-context-item {
  min-width: 0;
  overflow: hidden;
  color: var(--body);
  font: 9.5px var(--mono);
  text-overflow: ellipsis;
}

.agent-context-item + .agent-context-item::before {
  content: "·";
  margin-right: 6px;
  color: var(--faint);
}

.agent-context-chevron {
  flex: none;
  color: var(--faint);
  transition: transform 140ms ease-out;
}

.agent-context-chevron.is-open {
  transform: rotate(180deg);
}

.agent-context-details-wrap {
  padding: 2px 10px 10px;
  background: var(--canvas);
}

.agent-context-details {
  display: grid;
  grid-template-columns: 52px minmax(0, 1fr);
  gap: 7px 8px;
  margin: 0;
  padding: 9px;
  border: 1px solid var(--line);
  border-radius: 8px;
  background: var(--shell);
  font-size: 10px;
}

.agent-context-details dt {
  color: var(--faint);
  font-size: 9.5px;
}

.agent-context-details dd {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
  margin: 0;
  color: var(--body);
  overflow-wrap: anywhere;
}

.agent-context-details code {
  color: var(--muted);
  font: 9px/1.5 var(--mono);
  overflow-wrap: anywhere;
}

.agent-context-selection {
  max-height: 120px;
  overflow: auto;
  margin: 2px 0 0;
  padding: 6px;
  border: 1px solid var(--line);
  border-radius: 5px;
  background: var(--canvas);
  font: 9px/1.5 var(--mono);
  white-space: pre-wrap;
}

.agent-context-caveat {
  color: var(--faint);
  font-size: 9px;
  line-height: 1.45;
}

.agent-context-note {
  margin: 7px 1px 0;
  color: var(--faint);
  font-size: 9px;
  line-height: 1.5;
}
</style>
