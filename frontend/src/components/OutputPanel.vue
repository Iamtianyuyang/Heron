<script setup lang="ts">
import {
  computed,
  inject,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
} from "vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { errorMessage } from "../lib/errors";
import {
  applyExperimentFeed,
  createExperimentFeedCursor,
} from "../composables/experimentFeedBridge";
import { experimentFeed } from "../composables/experimentFeed";
import {
  MAX_OUTPUT_HEIGHT,
  MAX_RENDERED_LOGS,
  MIN_OUTPUT_HEIGHT,
  formatLogTime,
  formatRunDuration,
  getOutputStore,
  runStatusLabel,
  type OutputArtifact,
  type OutputLogEntry,
  type OutputTab,
} from "../composables/useOutput";
import { formatBytes } from "../lib/files";

const props = defineProps<{
  projectRoot?: string;
  projectName?: string;
}>();

const workspace = inject(WorkspaceKey, null);
const bridge = inject(BridgeKey, null);
const root = computed(
  () => props.projectRoot ?? workspace?.state.project?.root ?? "",
);
const output = computed(() =>
  getOutputStore(
    root.value,
    props.projectName ?? workspace?.state.project?.name ?? "",
  ),
);
const state = computed(() => output.value.state);
const feedCursor = createExperimentFeedCursor();

watch(
  () => [
    experimentFeed.projectRoot,
    experimentFeed.runId,
    experimentFeed.status,
    experimentFeed.updatedAt,
    experimentFeed.events.length,
    experimentFeed.eventsEpoch,
    experimentFeed.stdout.length,
    experimentFeed.stderr.length,
    experimentFeed.artifacts.length,
    experimentFeed.message,
  ],
  () => applyExperimentFeed(output.value, experimentFeed, feedCursor),
  { immediate: true },
);
const problems = computed(() => output.value.problems.value);
const visibleLogs = computed(() =>
  state.value.logs.slice(-MAX_RENDERED_LOGS),
);
const hiddenLogs = computed(
  () => state.value.logs.length - visibleLogs.value.length,
);

const copyState = ref<"idle" | "copied" | "failed">("idle");
const artifactCopy = ref<{ path: string; ok: boolean } | null>(null);
const copyError = ref<string | null>(null);
const rootEl = ref<HTMLElement | null>(null);
const logScroll = ref<HTMLElement | null>(null);
const following = ref(true);
const dragging = ref(false);
let copyTimer: number | undefined;
let artifactTimer: number | undefined;
let dragStartY = 0;
let dragStartHeight = 0;

const panelStyle = computed(() =>
  state.value.collapsed ? undefined : { height: `${state.value.height}px` },
);
const shortRunId = computed(() => {
  const id = state.value.run?.id;
  if (!id) {
    return "";
  }
  return id.length > 14 ? `${id.slice(0, 14)}…` : id;
});
const runDuration = computed(() => {
  const run = state.value.run;
  return run ? formatRunDuration(run) : "";
});
const collapsedHint = computed(() => {
  const run = state.value.run;
  if (!run) {
    return "无运行记录";
  }
  const problemCount = problems.value.length;
  return problemCount > 0
    ? `${state.value.logs.length} 条输出 · ${problemCount} 个问题`
    : `${state.value.logs.length} 条输出`;
});
const executorDetail = computed(
  () =>
    state.value.executor.detail ||
    "当前版本没有可用的实验执行器。接入后，运行日志、标准错误与产物会显示在这里。",
);
const entriesForCopy = computed<readonly OutputLogEntry[]>(() =>
  state.value.tab === "problems" ? problems.value : state.value.logs,
);

const LEVEL_TEXT: Record<OutputLogEntry["level"], string> = {
  info: "INFO",
  warn: "WARN",
  error: "ERROR",
};

function toggle() {
  output.value.toggleCollapsed();
  if (!state.value.collapsed) {
    clampHeightToContainer();
    void scrollToEnd();
  }
}

function selectTab(tab: OutputTab) {
  output.value.setTab(tab);
  if (tab === "output") {
    following.value = true;
    void scrollToEnd();
  }
}

function clearLogs() {
  output.value.clear();
  following.value = true;
}

function flashCopy(stateValue: "copied" | "failed") {
  copyState.value = stateValue;
  window.clearTimeout(copyTimer);
  copyTimer = Number(window.setTimeout(() => {
    copyState.value = "idle";
  }, 1600));
}

// Every other copy action in the app goes through the Tauri clipboard
// command. Keep the browser clipboard as a fallback so a missing command does
// not disable copying inside the output drawer.
async function writeClipboard(text: string): Promise<void> {
  const copy = bridge?.copyText;
  if (copy) {
    try {
      await copy(text);
      return;
    } catch {
      // Fall through to navigator.clipboard.
    }
  }
  await navigator.clipboard.writeText(text);
}

async function copyCurrent() {
  const entries = entriesForCopy.value;
  if (entries.length === 0) {
    return;
  }
  copyError.value = null;
  try {
    await writeClipboard(output.value.toText(entries));
    flashCopy("copied");
  } catch (cause) {
    copyError.value = `复制失败：${errorMessage(cause)}`;
    flashCopy("failed");
  }
}

async function copyArtifactPath(item: OutputArtifact) {
  copyError.value = null;
  try {
    await writeClipboard(item.path);
    artifactCopy.value = { path: item.path, ok: true };
  } catch (cause) {
    copyError.value = `复制失败：${errorMessage(cause)}`;
    artifactCopy.value = { path: item.path, ok: false };
  }
  window.clearTimeout(artifactTimer);
  artifactTimer = Number(window.setTimeout(() => {
    artifactCopy.value = null;
  }, 1600));
}

function maxHeight(): number {
  const parentHeight =
    rootEl.value?.parentElement?.getBoundingClientRect().height ??
    window.innerHeight;
  return Math.max(
    MIN_OUTPUT_HEIGHT,
    Math.min(MAX_OUTPUT_HEIGHT, Math.floor(parentHeight - 140)),
  );
}

function clampHeightToContainer() {
  if (state.value.collapsed) {
    return;
  }
  const next = Math.min(state.value.height, maxHeight());
  if (next !== state.value.height) {
    output.value.setHeight(next);
    output.value.saveUiState();
  }
}

function onResizeStart(event: PointerEvent) {
  if (state.value.collapsed) {
    return;
  }
  dragging.value = true;
  dragStartY = event.clientY;
  dragStartHeight = state.value.height;
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
  event.preventDefault();
}

function onResizeMove(event: PointerEvent) {
  if (!dragging.value) {
    return;
  }
  const height = Math.min(
    maxHeight(),
    Math.max(MIN_OUTPUT_HEIGHT, dragStartHeight + (dragStartY - event.clientY)),
  );
  output.value.setHeight(height);
}

function onResizeEnd(event: PointerEvent) {
  if (!dragging.value) {
    return;
  }
  dragging.value = false;
  try {
    (event.currentTarget as HTMLElement).releasePointerCapture(event.pointerId);
  } catch {
    // The pointer may already be released by the browser.
  }
  output.value.saveUiState();
}

function nudgeResize(delta: number) {
  const height = Math.min(
    maxHeight(),
    Math.max(MIN_OUTPUT_HEIGHT, state.value.height + delta),
  );
  output.value.setHeight(height);
  output.value.saveUiState();
}

function onResizeKeydown(event: KeyboardEvent) {
  if (event.key === "ArrowUp") {
    event.preventDefault();
    nudgeResize(16);
  } else if (event.key === "ArrowDown") {
    event.preventDefault();
    nudgeResize(-16);
  } else if (event.key === "Home") {
    event.preventDefault();
    output.value.setHeight(MIN_OUTPUT_HEIGHT);
    output.value.saveUiState();
  } else if (event.key === "End") {
    event.preventDefault();
    output.value.setHeight(maxHeight());
    output.value.saveUiState();
  }
}

function updateFollowing() {
  const el = logScroll.value;
  if (!el) {
    return;
  }
  following.value =
    el.scrollHeight - el.scrollTop - el.clientHeight < 24;
}

async function scrollToEnd() {
  await nextTick();
  const el = logScroll.value;
  if (el) {
    el.scrollTop = el.scrollHeight;
    following.value = true;
  }
}

watch(
  () => state.value.logs[state.value.logs.length - 1]?.seq ?? 0,
  async () => {
    if (state.value.tab !== "output") {
      return;
    }
    await nextTick();
    if (following.value) {
      const el = logScroll.value;
      if (el) {
        el.scrollTop = el.scrollHeight;
      }
    }
  },
  { flush: "post" },
);

const onWindowResize = () => clampHeightToContainer();

onMounted(() => {
  window.addEventListener("resize", onWindowResize);
  if (!state.value.collapsed) {
    clampHeightToContainer();
    void scrollToEnd();
  }
});

onBeforeUnmount(() => {
  window.removeEventListener("resize", onWindowResize);
  window.clearTimeout(copyTimer);
  window.clearTimeout(artifactTimer);
});
</script>

<template>
  <section
    ref="rootEl"
    class="output-panel"
    :class="{ 'is-open': !state.collapsed, 'is-empty': state.collapsed && !state.run }"
    :style="panelStyle"
    aria-label="实验输出"
  >
    <div
      v-if="!state.collapsed"
      class="out-resize"
      role="separator"
      aria-orientation="horizontal"
      aria-label="调整输出面板高度"
      :aria-valuemin="MIN_OUTPUT_HEIGHT"
      :aria-valuemax="maxHeight()"
      :aria-valuenow="state.height"
      tabindex="0"
      @pointerdown="onResizeStart"
      @pointermove="onResizeMove"
      @pointerup="onResizeEnd"
      @pointercancel="onResizeEnd"
      @keydown="onResizeKeydown"
    />

    <div class="out-head">
      <button
        class="out-toggle"
        type="button"
        :aria-expanded="!state.collapsed"
        aria-controls="output-panel-body"
        @click="toggle"
      >
        <span class="out-title">输出</span>
        <span class="out-status" :class="`is-${output.statusTone.value}`">
          {{ output.headerStatus.value }}
        </span>
        <span v-if="state.run" class="out-meta" :title="state.run.id">
          运行 {{ shortRunId }}
          <template v-if="state.run.projectName">
            · {{ state.run.projectName }}
          </template>
        </span>
        <span class="out-spacer" />
        <span class="out-hint">{{ collapsedHint }}</span>
        <svg
          class="out-chevron"
          :class="{ 'is-open': !state.collapsed }"
          viewBox="0 0 24 24"
          width="13"
          height="13"
          fill="none"
          stroke="currentColor"
          stroke-width="1.8"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
        >
          <path d="m7 9.5 5 5 5-5" />
        </svg>
      </button>
    </div>

    <div v-if="!state.collapsed" id="output-panel-body" class="out-body">
      <div class="out-toolbar">
        <div class="out-tabs" role="tablist" aria-label="输出视图">
          <button
            v-for="tab in [
              { id: 'output', label: '输出', count: state.logs.length },
              { id: 'problems', label: '问题', count: problems.length },
              { id: 'artifacts', label: '产物', count: state.artifacts.length },
            ]"
            :key="tab.id"
            class="out-tab"
            :class="{ 'is-active': state.tab === tab.id }"
            type="button"
            role="tab"
            :aria-selected="state.tab === tab.id"
            @click="selectTab(tab.id as OutputTab)"
          >
            {{ tab.label }}
            <span class="out-tab-count">{{ tab.count }}</span>
          </button>
        </div>
        <span class="out-spacer" />
        <span v-if="copyState !== 'idle'" class="out-action-note" role="status">
          {{ copyState === "copied" ? "已复制" : "复制失败" }}
        </span>
        <button
          v-if="state.tab !== 'artifacts'"
          class="out-action"
          type="button"
          :disabled="entriesForCopy.length === 0"
          @click="copyCurrent"
        >
          复制
        </button>
        <button
          v-if="state.tab === 'output'"
          class="out-action"
          type="button"
          :disabled="state.logs.length === 0"
          @click="clearLogs"
        >
          清空
        </button>
      </div>

      <p v-if="copyError" class="out-copy-error" role="alert">
        {{ copyError }}
      </p>

      <div
        v-if="!state.run && state.executor.status === 'unavailable'"
        class="out-blocked"
        role="note"
      >
        <strong>阻塞</strong>
        <span>{{ executorDetail }}</span>
      </div>
      <div v-else-if="!state.run" class="out-waiting" role="note">
        {{ state.executor.status === "ready" ? "执行器已就绪，等待运行事件。" : "尚未检测到运行入口。" }}
      </div>

      <div
        v-if="state.run"
        class="out-run"
        :class="`is-${output.statusTone.value}`"
        aria-live="polite"
      >
        <span class="out-run-status">{{ runStatusLabel(state.run.status) }}</span>
        <span class="out-run-id" :title="state.run.id">运行 {{ shortRunId }}</span>
        <span v-if="state.run.projectName" class="out-run-project">
          {{ state.run.projectName }}
        </span>
        <span v-if="state.run.exitCode !== null" class="out-run-exit">
          退出 {{ state.run.exitCode }}
        </span>
        <span v-if="state.run.label" class="out-run-label" :title="state.run.label">
          {{ state.run.label }}
        </span>
        <span class="out-spacer" />
        <span v-if="runDuration" class="out-run-time">{{ runDuration }}</span>
      </div>
      <p v-if="state.run?.error" class="out-run-error" role="alert">
        {{ state.run.error }}
      </p>

      <div
        v-if="state.tab === 'output'"
        ref="logScroll"
        class="out-scroll"
        role="tabpanel"
        aria-label="输出日志"
        @scroll.passive="updateFollowing"
      >
        <p v-if="state.droppedLogs > 0" class="out-note">
          已丢弃最早的 {{ state.droppedLogs }} 条日志，仅保留最近
          {{ state.logs.length }} 条。
        </p>
        <p v-if="hiddenLogs > 0" class="out-note">
          为保持滚动流畅，仅显示最近 {{ MAX_RENDERED_LOGS }} 条；复制会包含当前保留的
          {{ state.logs.length }} 条。
        </p>
        <ol v-if="visibleLogs.length" class="out-log">
          <li
            v-for="entry in visibleLogs"
            :key="entry.seq"
            class="out-line"
            :class="`is-${entry.level}`"
          >
            <span class="out-time">{{ formatLogTime(entry.time) }}</span>
            <span class="out-level">{{ LEVEL_TEXT[entry.level] }}</span>
            <span class="out-source" :title="entry.source">{{ entry.source }}</span>
            <span class="out-text">{{ entry.text }}</span>
          </li>
        </ol>
        <div v-else class="out-empty">
          <template v-if="state.run">该运行尚未产生输出。</template>
          <template v-else-if="state.executor.status === 'unavailable'">
            尚无日志。运行入口接入后，stdout 与 stderr 会显示在这里。
          </template>
          <template v-else>尚无输出。运行实验后，stdout 与 stderr 会显示在这里。</template>
        </div>
        <button
          v-if="!following && visibleLogs.length"
          class="out-latest"
          type="button"
          @click="scrollToEnd"
        >
          跳到最新
        </button>
      </div>

      <div
        v-else-if="state.tab === 'problems'"
        class="out-scroll"
        role="tabpanel"
        aria-label="问题"
      >
        <ol v-if="problems.length" class="out-log">
          <li
            v-for="entry in problems"
            :key="`${entry.seq}-${entry.time}`"
            class="out-line"
            :class="`is-${entry.level}`"
          >
            <span class="out-time">{{ formatLogTime(entry.time) }}</span>
            <span class="out-level">{{ LEVEL_TEXT[entry.level] }}</span>
            <span class="out-source" :title="entry.source">{{ entry.source }}</span>
            <span class="out-text">{{ entry.text }}</span>
          </li>
        </ol>
        <div v-else class="out-empty">
          暂无问题。标准错误、告警和运行错误会汇总在这里。
        </div>
      </div>

      <div v-else class="out-scroll" role="tabpanel" aria-label="产物">
        <ul v-if="state.artifacts.length" class="out-artifacts">
          <li
            v-for="item in state.artifacts"
            :key="`${item.runId}-${item.path}`"
            class="out-artifact"
          >
            <div class="out-artifact-main">
              <span class="out-artifact-name" :title="item.path">{{ item.name }}</span>
              <span v-if="item.size !== null" class="out-artifact-size">
                {{ formatBytes(item.size) }}
              </span>
              <button
                class="out-action"
                type="button"
                :aria-label="`复制 ${item.name} 的路径`"
                title="复制路径"
                @click="copyArtifactPath(item)"
              >
                {{
                  artifactCopy && artifactCopy.path === item.path
                    ? artifactCopy.ok
                      ? "已复制"
                      : "复制失败"
                    : "复制路径"
                }}
              </button>
            </div>
            <div class="out-artifact-meta">
              <span class="out-chip" :title="item.runId || '未记录运行 ID'">
                运行 {{ item.runId || "未记录" }}
              </span>
              <span class="out-chip is-project" :title="item.projectRoot">
                {{ item.projectRoot }}
              </span>
              <span v-if="item.sha256" class="out-artifact-sha" :title="item.sha256">
                sha256 {{ item.sha256.slice(0, 12) }}
              </span>
            </div>
            <span class="out-artifact-path" :title="item.path">{{ item.path }}</span>
          </li>
        </ul>
        <div v-else class="out-empty">
          <template v-if="state.run">该运行未记录产物。</template>
          <template v-else>没有运行记录，无法列出产物。</template>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.output-panel {
  flex: none;
  display: flex;
  flex-direction: column;
  min-height: 0;
  border-top: 1px solid var(--line);
  background: var(--app-bg);
}

.output-panel.is-open {
  background: var(--canvas);
}

.out-resize {
  flex: none;
  height: 5px;
  cursor: row-resize;
  touch-action: none;
  background: var(--app-bg);
  border-bottom: 1px solid transparent;
}

.out-resize:hover,
.out-resize:focus-visible {
  background: var(--accent-soft);
  border-bottom-color: var(--accent-line);
  outline: none;
}

.out-head {
  flex: none;
}

.out-toggle {
  width: 100%;
  height: 30px;
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 0 12px;
  border: 0;
  background: transparent;
  text-align: left;
}

.out-title {
  flex: none;
  color: var(--ink);
  font-size: var(--type-meta);
  font-weight: 600;
}

.out-status {
  flex: none;
  padding: 0 5px;
  border: 1px solid var(--line);
  border-radius: 3px;
  background: var(--shell);
  color: var(--body);
  font: var(--type-meta)/16px var(--mono);
  white-space: nowrap;
}

.out-status.is-active,
.out-status.is-ok {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: var(--accent);
}

.out-status.is-error {
  border-color: #e3c9c3;
  background: var(--danger-soft);
  color: var(--danger);
}

.out-status.is-warn {
  color: var(--ink);
  background: var(--shell-strong);
}

.out-meta {
  min-width: 0;
  overflow: hidden;
  color: var(--muted);
  font: var(--type-meta) var(--mono);
  white-space: nowrap;
  text-overflow: ellipsis;
}

.out-spacer {
  flex: 1;
}

.out-hint {
  flex: none;
  color: #5f666f;
  font-size: var(--type-meta);
  white-space: nowrap;
}

.out-chevron {
  flex: none;
  color: var(--muted);
  transition: transform var(--motion-hover, 160ms) var(--ease-out, ease);
}

.out-chevron.is-open {
  transform: rotate(180deg);
}

.out-body {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  border-top: 1px solid var(--line);
  background: var(--canvas);
}

.out-toolbar {
  flex: none;
  min-height: 29px;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0 8px 0 10px;
  border-bottom: 1px solid var(--line);
  background: var(--app-bg);
}

.out-tabs {
  display: flex;
  align-items: stretch;
  align-self: stretch;
}

.out-tab {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 0 8px;
  border: 0;
  border-bottom: 2px solid transparent;
  background: transparent;
  color: var(--muted);
  font-size: var(--type-meta);
  white-space: nowrap;
}

.out-tab:hover {
  color: var(--ink);
}

.out-tab.is-active {
  border-bottom-color: var(--accent);
  color: var(--ink);
  font-weight: 600;
}

.out-tab-count {
  color: var(--faint);
  font: var(--type-meta) var(--mono);
}

.out-action {
  height: 21px;
  padding: 0 7px;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--canvas);
  color: var(--muted);
  font-size: var(--type-meta);
  white-space: nowrap;
}

.out-action:hover:not(:disabled) {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: var(--accent);
}

.out-action-note {
  color: var(--muted);
  font-size: var(--type-meta);
}

.out-blocked,
.out-waiting {
  flex: none;
  display: flex;
  align-items: baseline;
  gap: 8px;
  margin: 8px 10px 0;
  padding: 6px 8px;
  border: 1px solid var(--line-strong);
  border-radius: 4px;
  background: var(--app-bg);
  color: var(--body);
  font-size: var(--type-meta);
  line-height: 1.55;
}

.out-waiting {
  border-color: var(--line);
  background: var(--app-bg);
  color: var(--muted);
}

.out-blocked strong {
  flex: none;
  color: var(--ink);
  font-weight: 650;
}

.out-run {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 25px;
  padding: 3px 10px;
  border-bottom: 1px solid var(--line);
  color: var(--muted);
  font: var(--type-meta) var(--mono);
}

.out-run-status {
  color: var(--ink);
  font-weight: 650;
}

.out-run.is-active .out-run-status,
.out-run.is-ok .out-run-status {
  color: var(--accent);
}

.out-run.is-error .out-run-status {
  color: var(--danger);
}

.out-run.is-warn .out-run-status {
  color: var(--ink);
}

.out-run-id,
.out-run-project,
.out-run-label {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.out-run-project {
  color: var(--faint);
}

.out-run-label {
  max-width: 220px;
}

.out-run-exit {
  padding: 0 4px;
  border: 1px solid var(--line);
  border-radius: 3px;
  color: var(--ink);
}

.out-run-time {
  color: var(--faint);
  white-space: nowrap;
}

.out-run-error {
  flex: none;
  margin: 0;
  padding: 5px 10px;
  border-bottom: 1px solid #ecd7d2;
  background: var(--danger-soft);
  color: var(--danger);
  font-size: var(--type-meta);
  line-height: 1.5;
  overflow-wrap: anywhere;
}

.out-copy-error {
  flex: none;
  margin: 0;
  padding: 5px 10px;
  border-bottom: 1px solid #ecd7d2;
  background: var(--danger-soft);
  color: var(--danger);
  font-size: var(--type-meta);
  line-height: 1.5;
  overflow-wrap: anywhere;
}

.out-scroll {
  position: relative;
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 4px 0 8px;
}

.out-note {
  margin: 4px 10px 6px;
  color: var(--faint);
  font-size: var(--type-meta);
  line-height: 1.5;
}

.out-log {
  margin: 0;
  padding: 0;
  list-style: none;
  font: var(--type-meta)/1.6 var(--mono);
}

.out-line {
  display: grid;
  grid-template-columns: 74px 38px minmax(48px, max-content) minmax(0, 1fr);
  gap: 8px;
  align-items: baseline;
  padding: 1px 10px;
}

.out-line:hover {
  background: var(--app-bg);
}

.out-line.is-error {
  background: var(--danger-soft);
}

.out-line.is-warn {
  background: var(--app-bg);
}

.out-time {
  color: var(--faint);
  white-space: nowrap;
}

.out-level {
  color: var(--muted);
  font-size: var(--type-meta);
  letter-spacing: 0.03em;
}

.out-line.is-error .out-level {
  color: var(--danger);
}

.out-line.is-warn .out-level {
  color: var(--muted);
}

.out-source {
  max-width: 110px;
  overflow: hidden;
  color: var(--accent);
  font-size: var(--type-meta);
  white-space: nowrap;
  text-overflow: ellipsis;
}

.out-text {
  min-width: 0;
  color: var(--body);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.out-empty {
  padding: 12px 12px 14px;
  color: var(--muted);
  font-size: var(--type-meta);
  line-height: 1.6;
}

.out-latest {
  position: sticky;
  bottom: 4px;
  left: 50%;
  display: block;
  margin: 4px auto;
  padding: 2px 8px;
  border: 1px solid var(--accent-line);
  border-radius: 10px;
  background: var(--canvas);
  color: var(--accent);
  font-size: var(--type-meta);
}

.out-artifacts {
  margin: 0;
  padding: 0;
  list-style: none;
}

.out-artifact {
  display: grid;
  gap: 3px;
  padding: 7px 12px;
  border-bottom: 1px solid var(--line);
}

.out-artifact:hover {
  background: var(--app-bg);
}

.out-artifact-main {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.out-artifact-name {
  overflow: hidden;
  color: var(--ink);
  font: var(--type-meta) var(--mono);
  font-weight: 600;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.out-artifact-size {
  color: var(--muted);
  font: var(--type-meta) var(--mono);
  white-space: nowrap;
}

.out-artifact-main .out-action {
  margin-left: auto;
  flex: none;
}

.out-artifact-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.out-chip {
  max-width: 100%;
  overflow: hidden;
  padding: 0 5px;
  border: 1px solid var(--accent-line);
  border-radius: 3px;
  background: var(--accent-soft);
  color: var(--accent);
  font: var(--type-meta)/15px var(--mono);
  white-space: nowrap;
  text-overflow: ellipsis;
}

.out-chip.is-project {
  border-color: var(--line);
  background: var(--shell);
  color: var(--muted);
}

.out-artifact-sha {
  color: var(--faint);
  font: var(--type-meta) var(--mono);
  white-space: nowrap;
}

.out-artifact-path {
  overflow: hidden;
  color: var(--muted);
  font: var(--type-meta) var(--mono);
  white-space: nowrap;
  text-overflow: ellipsis;
}

@media (max-width: 980px) {
  .out-hint {
    display: none;
  }

  .out-line {
    grid-template-columns: 68px 34px minmax(40px, max-content) minmax(0, 1fr);
    gap: 6px;
  }
}
</style>
