<script setup lang="ts">
import { computed, defineAsyncComponent, ref, watch } from "vue";
import type { AgentToolBlock } from "../../composables/agentTranscript";
import { proposalKey } from "../../composables/agentTranscript";
import type { AgentChange, AppliedAgentChange } from "../../lib/types";
import { ApplyRefreshError, errorMessage } from "../../lib/errors";

const DiffViewer = defineAsyncComponent(() => import("../DiffViewer.vue"));

const props = defineProps<{
  block: AgentToolBlock;
  applyChange?: (
    change: AgentChange,
    options?: { refreshOnly?: boolean },
  ) => Promise<AppliedAgentChange>;
  openFile?: (path: string) => void;
}>();

const open = ref(
  props.block.status === "approval" ||
    props.block.status === "changed" ||
    props.block.status === "denied" ||
    props.block.changes.length > 0,
);
const selectedChange = ref(0);
const applyingKeys = ref<string[]>([]);
const applyMessages = ref<Record<string, string>>({});
const applyFailures = ref<Record<string, boolean>>({});
const appliedKeys = ref<string[]>([]);
const refreshFailedKeys = ref<string[]>([]);
const retryBlockedKeys = ref<string[]>([]);
const refreshedKeys = ref<string[]>([]);

const proposalKeys = computed(() =>
  props.block.changes.map((item, index) => proposalKey(item, index)),
);

function keyFor(index: number): string {
  const target = props.block.changes[index];
  return target ? proposalKey(target, index) : "";
}
function applying(key: string) { return applyingKeys.value.includes(key); }
function messageFor(key: string) { return applyMessages.value[key] ?? ""; }
function failedFor(key: string) { return applyFailures.value[key] === true; }
function applied(key: string) { return appliedKeys.value.includes(key); }
function refreshFailed(key: string) { return refreshFailedKeys.value.includes(key); }
function refreshed(key: string) { return refreshedKeys.value.includes(key); }

function addKey(list: typeof applyingKeys, key: string) {
  if (!list.value.includes(key)) list.value = [...list.value, key];
}
function removeKey(list: typeof applyingKeys, key: string) {
  list.value = list.value.filter((item) => item !== key);
}

async function applySelected() {
  const index = selectedChange.value;
  const target = change.value;
  const key = keyFor(index);
  if (!target || !props.applyChange || target.applied || applied(key) || applying(key)) return;
  addKey(applyingKeys, key);
  applyMessages.value = { ...applyMessages.value, [key]: "" };
  applyFailures.value = { ...applyFailures.value, [key]: false };
  try {
    const result = await props.applyChange(target);
    addKey(appliedKeys, key);
    removeKey(refreshFailedKeys, key);
    applyMessages.value = {
      ...applyMessages.value,
      [key]: result.created ? `已创建 ${target.path}` : `已应用 ${target.path}`,
    };
  } catch (cause) {
    if (target.applied || cause instanceof ApplyRefreshError) {
      applyFailures.value = { ...applyFailures.value, [key]: false };
      addKey(refreshFailedKeys, key);
      if (cause instanceof ApplyRefreshError && cause.retryable) {
        removeKey(retryBlockedKeys, key);
      } else {
        addKey(retryBlockedKeys, key);
      }
      applyMessages.value = {
        ...applyMessages.value,
        [key]: `已写入，但刷新失败：${errorMessage(cause)}`,
      };
    } else {
      applyFailures.value = { ...applyFailures.value, [key]: true };
      applyMessages.value = { ...applyMessages.value, [key]: `应用失败：${errorMessage(cause)}` };
    }
  } finally {
    removeKey(applyingKeys, key);
  }
}

async function retryRefresh() {
  const index = selectedChange.value;
  const target = change.value;
  const key = keyFor(index);
  if (!target || !props.applyChange || applying(key)) return;
  addKey(applyingKeys, key);
  try {
    await props.applyChange(target, { refreshOnly: true });
    removeKey(refreshFailedKeys, key);
    removeKey(retryBlockedKeys, key);
    addKey(appliedKeys, key);
    addKey(refreshedKeys, key);
    applyMessages.value = { ...applyMessages.value, [key]: `已刷新 ${target.path}` };
  } catch (cause) {
    applyMessages.value = { ...applyMessages.value, [key]: `刷新失败：${errorMessage(cause)}` };
  } finally {
    removeKey(applyingKeys, key);
  }
}

const status = computed(() => {
  switch (props.block.status) {
    case "running":
      return { label: "执行中", tone: "accent" };
    case "approval":
      return { label: "等待授权", tone: "warn" };
    case "approved":
      return { label: "已授权", tone: "accent" };
    case "denied":
      return { label: "已拒绝", tone: "danger" };
    case "done":
      return { label: "已完成", tone: "quiet" };
    case "error":
      return { label: "失败", tone: "danger" };
    case "changed":
      return {
        label: props.block.changes.some((item) => item.applied) ? "已写入" : "提议修改",
        tone: "accent",
      };
    default:
      return { label: "已请求", tone: "quiet" };
  }
});

const change = computed(
  () => props.block.changes[selectedChange.value] ?? null,
);
const changeKey = computed(() => keyFor(selectedChange.value));
const changeIsApplied = computed(
  () => Boolean(change.value?.applied) || applied(changeKey.value),
);
const changeNeedsApply = computed(
  () => Boolean(change.value) && !changeIsApplied.value && !applied(changeKey.value),
);

const missingDetail = computed(
  () => props.block.input === null && props.block.output === null,
);

watch(
  () => proposalKeys.value.join("\n"),
  () => {
    selectedChange.value = 0;
  },
);

watch(
  () => props.block.status,
  (value) => {
    if (
      value === "approval" ||
      value === "changed" ||
      value === "denied" ||
      value === "error"
    ) {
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
      <span class="agent-tool-icon" aria-hidden="true">
        <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
          <path d="M14.5 6.2a4.2 4.2 0 0 0 5.3 5.3L11 20.3a2.3 2.3 0 0 1-3.3-3.3z" />
          <path d="m13 7.7 3.3 3.3" />
        </svg>
      </span>
      <span class="agent-tool-title">
        <span class="agent-tool-name" :title="block.name">{{ block.name }}</span>
        <span v-if="block.events > 1" class="agent-tool-events">
          {{ block.events }} 次事件
        </span>
      </span>
      <span
        class="agent-tool-status"
        :title="block.events > 1 ? `适配器报告了 ${block.events} 次工具调用事件` : status.label"
      >
        {{ status.label }}
      </span>
      <svg
        class="agent-tool-chevron"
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
        <template v-if="block.output">
          <dt>输出</dt>
          <dd><pre>{{ block.output }}</pre></dd>
        </template>
        <template v-if="block.error">
          <dt>错误</dt>
          <dd class="is-error">{{ block.error }}</dd>
        </template>
      </dl>
      <p v-if="missingDetail" class="agent-tool-gap">
        适配器未提供工具参数与输出；这里只显示它实际报告的事件。
      </p>

      <template v-if="block.changes.length">
        <div class="agent-tool-tabs" role="tablist" aria-label="修改的文件">
          <button
            v-for="(item, index) in block.changes"
            :key="proposalKeys[index]"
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
              :new-file="change.oldText === null"
            />
            <template #fallback>
              <p class="agent-tool-loading">正在加载 Diff…</p>
            </template>
          </Suspense>
        </div>
        <div v-if="change && refreshFailed(changeKey)" class="agent-tool-change-foot">
          <span>已写入，但刷新失败</span>
          <button
            v-if="change.applied && applyChange && !retryBlockedKeys.includes(changeKey)"
            class="secondary-button is-small"
            type="button"
            :disabled="applying(changeKey)"
            @click="retryRefresh"
          >
            {{ applying(changeKey) ? "刷新中…" : "重试刷新" }}
          </button>
          <button v-if="openFile" class="secondary-button is-small" type="button" @click="openFile(change.path)">打开文件</button>
        </div>
        <div v-else-if="change && changeNeedsApply" class="agent-tool-change-foot">
          <span>提议修改 · 未应用</span>
          <button
            class="secondary-button is-small"
            type="button"
            :disabled="applying(changeKey) || !applyChange"
            :title="applyChange ? '把当前提议写入项目文件' : '当前环境不支持应用修改'"
            @click="applySelected"
          >
            {{ applying(changeKey) ? "应用中…" : "应用修改" }}
          </button>
        </div>
        <div v-else-if="change && changeIsApplied" class="agent-tool-change-foot">
          <span>{{ refreshed(changeKey) ? "已刷新" : "已写入" }} · 只读</span>
          <button v-if="openFile" class="secondary-button is-small" type="button" @click="openFile(change.path)">打开文件</button>
        </div>
        <p v-if="change && messageFor(changeKey)" :class="{ 'is-error': failedFor(changeKey) }" class="agent-tool-apply-result" role="status">{{ messageFor(changeKey) }}</p>
      </template>
    </div>
  </section>
</template>

<style scoped>
.agent-tool {
  margin: 8px 0 12px;
  overflow: hidden;
  border: 1px solid var(--line);
  border-radius: 8px;
  background: var(--canvas);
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
  min-height: 38px;
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 6px 9px;
  border: 0;
  background: transparent;
  text-align: left;
}

.agent-tool-head:hover {
  background: var(--shell);
}

.agent-tool-icon {
  flex: none;
  width: 22px;
  height: 22px;
  display: grid;
  place-items: center;
  border-radius: 6px;
  background: var(--accent-soft);
  color: var(--accent);
}

.agent-tool.is-warn .agent-tool-icon {
  background: #f5e8e5;
  color: var(--danger);
}

.agent-tool.is-danger .agent-tool-icon {
  background: var(--danger-soft);
  color: var(--danger);
}

.agent-tool-title {
  min-width: 0;
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.agent-tool-name {
  overflow: hidden;
  color: var(--ink);
  font-size: var(--type-meta);
  font-weight: 600;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.agent-tool-events {
  color: var(--faint);
  font: var(--type-meta) var(--mono);
}

.agent-tool-status {
  flex: none;
  padding: 2px 6px;
  border-radius: 999px;
  background: var(--shell);
  color: var(--muted);
  font: var(--type-meta) var(--mono);
  white-space: nowrap;
}

.agent-tool.is-accent .agent-tool-status {
  background: var(--accent-soft);
  color: var(--accent);
}

.agent-tool.is-warn .agent-tool-status {
  background: #f5e8e5;
  color: var(--danger);
}

.agent-tool.is-danger .agent-tool-status {
  background: var(--danger-soft);
  color: var(--danger);
}

.agent-tool-chevron {
  flex: none;
  color: var(--faint);
  transition: transform var(--motion-hover, 160ms) var(--ease-out, ease);
}

.agent-tool-chevron.is-open {
  transform: rotate(90deg);
}

.agent-tool-body {
  padding: 9px 10px 10px;
  border-top: 1px solid var(--line);
}

.agent-tool-notes {
  margin: 0 0 6px;
  padding: 0;
  list-style: none;
  color: var(--muted);
  font-size: var(--type-meta);
  line-height: 1.55;
  overflow-wrap: anywhere;
}

.agent-tool-notes li {
  margin: 0 0 3px;
}

.agent-tool-fields {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  gap: 4px 8px;
  margin: 0 0 6px;
  font-size: var(--type-meta);
}

.agent-tool-fields dt {
  color: var(--faint);
}

.agent-tool-fields dd {
  min-width: 0;
  margin: 0;
  color: var(--body);
}

.agent-tool-fields pre {
  margin: 0;
  padding: 6px 7px;
  overflow: auto;
  border: 1px solid var(--line);
  border-radius: 5px;
  background: var(--shell);
  font: var(--type-meta)/1.55 var(--mono);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.agent-tool-fields dd.is-error {
  color: var(--danger);
}

.agent-tool-gap {
  margin: 0 0 6px;
  color: var(--faint);
  font-size: var(--type-meta);
  line-height: 1.5;
}

.agent-tool-tabs {
  display: flex;
  overflow-x: auto;
  margin: 0 -10px;
  border-top: 1px solid var(--line);
  border-bottom: 1px solid var(--line);
}

.agent-tool-tab {
  flex: none;
  max-width: 210px;
  overflow: hidden;
  padding: 5px 9px;
  border: 0;
  border-right: 1px solid var(--line);
  background: transparent;
  color: var(--muted);
  font: var(--type-meta) var(--mono);
  white-space: nowrap;
  text-overflow: ellipsis;
}

.agent-tool-tab.is-active {
  background: var(--canvas);
  color: var(--accent);
  box-shadow: inset 0 -2px 0 var(--accent);
}

.agent-tool-diff :deep(.diff-viewer) {
  height: 190px;
  min-height: 140px;
}

.agent-tool-diff :deep(.diff-viewer.is-added-only) {
  min-height: 0;
}

.agent-tool-loading {
  margin: 0;
  padding: 12px 8px;
  color: var(--muted);
  font-size: var(--type-meta);
}

.agent-tool-change-foot {
  display: flex;
  align-items: center;
  gap: 6px;
  padding-top: 7px;
}

.agent-tool-change-foot span {
  flex: 1;
  color: var(--faint);
  font-size: var(--type-meta);
}
</style>
