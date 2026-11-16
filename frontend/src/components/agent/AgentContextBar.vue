<script setup lang="ts">
// Context is shown as inspectable references before it is attached to a turn.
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
    <div class="agent-context-scroll">
      <button
        class="agent-context-chip is-project"
        type="button"
        :title="context.projectRoot"
        @click="open = true"
      >
        {{ context.projectName }}
      </button>
      <button
        class="agent-context-chip"
        :class="{ 'is-empty': !context.filePath }"
        type="button"
        :title="context.filePath ?? '当前没有打开代码文件'"
        @click="open = true"
      >
        {{ context.filePath ? context.fileLabel : "未选择文件" }}
      </button>
      <button
        v-if="selectionLabel"
        class="agent-context-chip is-selection"
        type="button"
        :title="`${range} · ${context.selectionChars} 字符`"
        @click="open = true"
      >
        {{ selectionLabel }}
      </button>
      <button
        v-if="context.theoryPath"
        class="agent-context-chip is-theory"
        type="button"
        :title="context.theoryPath"
        @click="open = true"
      >
        理论文档
      </button>
    </div>
    <button
      class="agent-context-toggle"
      type="button"
      :aria-expanded="open"
      title="查看将随消息发送的上下文"
      @click="open = !open"
    >
      上下文
      <svg
        viewBox="0 0 24 24"
        width="11"
        height="11"
        fill="none"
        stroke="currentColor"
        stroke-width="1.8"
        stroke-linecap="round"
        stroke-linejoin="round"
        aria-hidden="true"
        :class="{ 'is-open': open }"
      >
        <path d="m6 9 6 6 6-6" />
      </svg>
    </button>

    <dl v-if="open" class="agent-context-details">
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
    <p v-if="open" class="agent-context-note">
      以上内容会在发送消息时附加给 Agent；项目目录同时作为会话工作目录。
    </p>
  </div>
</template>

<style scoped>
.agent-context-bar {
  flex: none;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 3px 5px;
  min-height: 27px;
  padding: 3px 7px 3px 9px;
  border-bottom: 1px solid var(--line);
  background: var(--shell);
}

.agent-context-scroll {
  min-width: 0;
  flex: 1;
  display: flex;
  gap: 4px;
  overflow-x: auto;
  scrollbar-width: none;
}

.agent-context-scroll::-webkit-scrollbar {
  display: none;
}

.agent-context-chip {
  flex: none;
  max-width: 150px;
  overflow: hidden;
  padding: 1px 5px;
  border: 1px solid var(--line);
  border-radius: 3px;
  background: var(--canvas);
  color: var(--body);
  font: 9px var(--mono);
  white-space: nowrap;
  text-overflow: ellipsis;
}

.agent-context-chip:hover {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: var(--accent);
}

.agent-context-chip.is-project {
  max-width: 120px;
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: var(--accent);
}

.agent-context-chip.is-selection,
.agent-context-chip.is-theory {
  border-color: var(--accent-line);
  color: var(--accent);
}

.agent-context-chip.is-empty {
  color: var(--muted);
}

.agent-context-toggle {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 1px 3px;
  border: 0;
  background: transparent;
  color: var(--muted);
  font-size: 9px;
}

.agent-context-toggle:hover {
  color: var(--accent);
}

.agent-context-toggle svg {
  transition: transform 140ms ease-out;
}

.agent-context-toggle svg.is-open {
  transform: rotate(180deg);
}

.agent-context-details {
  flex-basis: 100%;
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  gap: 3px 7px;
  max-height: 150px;
  margin: 2px 0 0;
  padding: 5px 6px;
  overflow: auto;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--canvas);
  font-size: 9.5px;
}

.agent-context-details dt {
  color: var(--muted);
}

.agent-context-details dd {
  min-width: 0;
  display: grid;
  gap: 1px;
  margin: 0;
  color: var(--body);
  overflow-wrap: anywhere;
}

.agent-context-details code {
  color: var(--muted);
  font: 9px var(--mono);
  overflow-wrap: anywhere;
}

.agent-context-caveat {
  color: var(--muted);
  font-size: 9px;
}

.agent-context-selection {
  max-height: 120px;
  margin: 3px 0 0;
  padding: 4px 5px;
  overflow: auto;
  border: 1px solid var(--line);
  border-radius: 3px;
  background: var(--shell);
  color: var(--body);
  font: 8.5px/1.5 var(--mono);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.agent-context-note {
  flex-basis: 100%;
  margin: 0;
  color: var(--faint);
  font-size: 8.5px;
  line-height: 1.45;
}
</style>
