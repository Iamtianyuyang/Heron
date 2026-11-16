<script setup lang="ts">
// Tool card follows shadcn-vue AI Elements Tool: a collapsible shell with
// status, parameters, result, and error slots. Heron's adapter events do not
// carry structured parameters or results yet, so absent fields are labeled.
import { computed, defineAsyncComponent, ref, watch } from "vue";
import type { AgentToolBlock } from "../../composables/agentTranscript";

const DiffViewer = defineAsyncComponent(() => import("../DiffViewer.vue"));

const props = defineProps<{
  block: AgentToolBlock;
}>();

const open = ref(
  props.block.status === "approval" ||
    props.block.status === "changed" ||
    props.block.status === "denied" ||
    props.block.changes.length > 0,
);
const selectedChange = ref(0);

const status = computed(() => {
  switch (props.block.status) {
    case "approval":
      return { label: "等待授权", tone: "warn" };
    case "approved":
      return { label: "已授权", tone: "accent" };
    case "denied":
      return { label: "已拒绝", tone: "danger" };
    case "changed":
      return { label: "提议修改", tone: "accent" };
    default:
      return { label: "工具请求", tone: "quiet" };
  }
});

const change = computed(
  () => props.block.changes[selectedChange.value] ?? null,
);

const missingDetail = computed(
  () => props.block.input === null && props.block.output === null,
);

watch(
  () => props.block.changes.map((item) => item.path).join("\n"),
  () => {
    selectedChange.value = 0;
  },
);

watch(
  () => props.block.status,
  (value) => {
    if (value === "approval" || value === "changed" || value === "denied") {
      open.value = true;
    }
  },
);

watch(
  () => props.block.changes.length,
  (length) => {
    if (length > 0) {
      open.value = true;
    }
  },
);
</script>

<template>
  <section class="agent-tool" :class="`is-${status.tone}`">
    <button
      class="agent-tool-head"
      type="button"
      :aria-expanded="open"
      @click="open = !open"
    >
      <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M14.5 6.2a4.2 4.2 0 0 0 5.3 5.3L11 20.3a2.3 2.3 0 0 1-3.3-3.3z" />
        <path d="m13 7.7 3.3 3.3" />
      </svg>
      <span class="agent-tool-name" :title="block.name">{{ block.name }}</span>
      <span
        class="agent-tool-status"
        :title="block.events > 1 ? `适配器报告了 ${block.events} 次工具调用事件` : status.label"
      >
        {{ status.label }}<template v-if="block.events > 1"> ×{{ block.events }}</template>
      </span>
      <svg
        class="agent-tool-chevron"
        :class="{ 'is-open': open }"
        viewBox="0 0 24 24"
        width="12"
        height="12"
        fill="none"
        stroke="currentColor"
        stroke-width="1.8"
        stroke-linecap="round"
        stroke-linejoin="round"
        aria-hidden="true"
      >
        <path d="m9 6 6 6-6 6" />
      </svg>
    </button>

    <div v-if="open" class="agent-tool-body">
      <ul v-if="block.notes.length" class="agent-tool-notes">
        <li v-for="(note, index) in block.notes" :key="index">{{ note }}</li>
      </ul>

      <dl class="agent-tool-fields">
        <template v-if="block.input !== null">
          <dt>参数</dt>
          <dd><pre>{{ block.input }}</pre></dd>
        </template>
        <template v-if="block.output !== null">
          <dt>输出</dt>
          <dd><pre>{{ block.output }}</pre></dd>
        </template>
        <template v-if="block.error !== null">
          <dt>错误</dt>
          <dd class="is-error">{{ block.error }}</dd>
        </template>
      </dl>
      <p v-if="missingDetail" class="agent-tool-gap">
        适配器未提供工具参数与输出；这里只显示它实际报告的事件。
      </p>

      <template v-if="block.changes.length">
        <div class="agent-tool-tabs" role="tablist" aria-label="提议修改的文件">
          <button
            v-for="(item, index) in block.changes"
            :key="item.path"
            class="agent-tool-tab"
            :class="{ 'is-active': index === selectedChange }"
            type="button"
            role="tab"
            :aria-selected="index === selectedChange"
            :title="item.path"
            @click="selectedChange = index"
          >
            {{ item.path }}
          </button>
        </div>
        <div v-if="change" class="agent-tool-diff">
          <Suspense>
            <DiffViewer
              :path="change.path"
              :original="change.oldText ?? ''"
              :modified="change.newText"
            />
            <template #fallback>
              <p class="agent-tool-loading">正在加载 Diff…</p>
            </template>
          </Suspense>
        </div>
        <div class="agent-tool-change-foot">
          <span>提议修改 · 未应用</span>
          <button
            class="secondary-button is-small"
            type="button"
            disabled
            title="应用修改、生成报告和提交的流程尚未接入"
          >
            应用修改
          </button>
        </div>
      </template>
    </div>
  </section>
</template>

<style scoped>
.agent-tool {
  margin: 6px 0 8px;
  border: 1px solid var(--line);
  border-radius: 5px;
  background: var(--canvas);
  overflow: hidden;
}

.agent-tool.is-warn {
  border-color: #e3c9c3;
  background: #fbf6f5;
}

.agent-tool.is-danger {
  border-color: #ecd7d2;
}

.agent-tool-head {
  width: 100%;
  min-height: 28px;
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 4px 7px;
  border: 0;
  background: transparent;
  color: var(--accent);
  text-align: left;
}

.agent-tool-head:hover {
  background: var(--accent-soft);
}

.agent-tool-name {
  min-width: 0;
  flex: 1;
  overflow: hidden;
  color: var(--ink);
  font-size: 10.5px;
  font-weight: 600;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.agent-tool-status {
  flex: none;
  padding: 0 4px;
  border: 1px solid var(--accent-line);
  border-radius: 3px;
  background: var(--accent-soft);
  color: var(--accent);
  font: 8.5px var(--mono);
  white-space: nowrap;
}

.agent-tool.is-warn .agent-tool-status {
  border-color: #e3c9c3;
  background: #fbf0ee;
  color: var(--danger);
}

.agent-tool.is-danger .agent-tool-status {
  border-color: #ecd7d2;
  background: var(--danger-soft);
  color: var(--danger);
}

.agent-tool.is-quiet .agent-tool-status {
  border-color: var(--line);
  background: var(--shell);
  color: var(--muted);
}

.agent-tool-chevron {
  flex: none;
  color: var(--muted);
  transition: transform 140ms ease-out;
}

.agent-tool-chevron.is-open {
  transform: rotate(90deg);
}

.agent-tool-body {
  padding: 6px 7px 7px;
  border-top: 1px solid var(--line);
}

.agent-tool-notes {
  margin: 0 0 5px;
  padding: 0;
  list-style: none;
  color: var(--muted);
  font-size: 9.5px;
  line-height: 1.5;
  overflow-wrap: anywhere;
}

.agent-tool-notes li {
  margin: 0 0 2px;
}

.agent-tool-fields {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  gap: 3px 7px;
  margin: 0 0 5px;
  font-size: 9.5px;
}

.agent-tool-fields dt {
  color: var(--muted);
}

.agent-tool-fields dd {
  min-width: 0;
  margin: 0;
  color: var(--body);
}

.agent-tool-fields pre {
  margin: 0;
  padding: 4px 5px;
  overflow: auto;
  border: 1px solid var(--line);
  border-radius: 3px;
  background: var(--shell);
  font: 9px/1.5 var(--mono);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.agent-tool-fields dd.is-error {
  color: var(--danger);
}

.agent-tool-gap {
  margin: 0 0 5px;
  color: var(--muted);
  font-size: 9px;
  line-height: 1.5;
}

.agent-tool-tabs {
  display: flex;
  overflow-x: auto;
  margin: 0 -7px 0;
  border-top: 1px solid var(--line);
  border-bottom: 1px solid var(--line);
}

.agent-tool-tab {
  flex: none;
  max-width: 210px;
  overflow: hidden;
  padding: 4px 7px;
  border: 0;
  border-right: 1px solid var(--line);
  background: transparent;
  color: var(--muted);
  font: 8.5px var(--mono);
  white-space: nowrap;
  text-overflow: ellipsis;
}

.agent-tool-tab.is-active {
  background: var(--canvas);
  color: var(--accent);
  box-shadow: inset 0 -2px 0 var(--accent);
}

.agent-tool-diff :deep(.diff-viewer) {
  height: 180px;
  min-height: 140px;
}

.agent-tool-loading {
  margin: 0;
  padding: 12px 8px;
  color: var(--muted);
  font-size: 10px;
}

.agent-tool-change-foot {
  display: flex;
  align-items: center;
  gap: 6px;
  padding-top: 5px;
}

.agent-tool-change-foot span {
  flex: 1;
  color: var(--muted);
  font-size: 9px;
}
</style>
