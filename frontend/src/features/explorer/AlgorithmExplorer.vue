<script setup lang="ts">
import { computed, inject, onBeforeUnmount, onMounted, ref } from "vue";
import { NavigationKey } from "../../composables/useNavigation";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { BridgeKey } from "../../lib/bridge";
import type { ModuleStatus } from "../algorithms/model";
import { useSharedAlgorithmIndex } from "../algorithms/useAlgorithmIndex";

const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const bridge = inject(BridgeKey)!;
const index = useSharedAlgorithmIndex(workspace, bridge);

const root = ref<HTMLElement | null>(null);
let visibility: IntersectionObserver | null = null;

// Dockview mounts an inactive tab's component but keeps it out of the DOM, so
// this panel builds the index only once its tab is actually shown. Without an
// IntersectionObserver the visibility signal is unavailable and the panel
// builds on mount as before.
onMounted(() => {
  if (typeof IntersectionObserver === "undefined") {
    void index.ensure();
    return;
  }
  const element = root.value;
  if (!element) {
    return;
  }
  visibility = new IntersectionObserver((entries) => {
    if (!entries.some((entry) => entry.isIntersecting)) {
      return;
    }
    visibility?.disconnect();
    visibility = null;
    void index.ensure();
  });
  visibility.observe(element);
});

onBeforeUnmount(() => {
  visibility?.disconnect();
  visibility = null;
});

const query = ref("");
const state = workspace.state;

const modules = computed(() => index.state.index?.modules ?? []);
const counts = computed(
  () =>
    index.state.index?.counts ?? {
      modules: 0,
      linked: 0,
      partial: 0,
      pending: 0,
      unreadable: 0,
      unregistered: 0,
    },
);
const visible = computed(() => {
  const value = query.value.trim().toLowerCase();
  if (!value) {
    return modules.value;
  }
  return modules.value.filter(
    (module) =>
      module.name.toLowerCase().includes(value) ||
      module.path.toLowerCase().includes(value),
  );
});
const selectedId = computed(() => navigation.algorithmId.value);

const STATUS_LABELS: Record<ModuleStatus, string> = {
  linked: "已关联",
  partial: "部分关联",
  pending: "待补充",
  unreadable: "读取失败",
};

function open(id: string) {
  navigation.openAlgorithm(id);
}

function refresh() {
  void workspace.refresh();
  void index.reload();
}

function interfaceCount(count: number): string {
  return `${count} 接口`;
}
</script>

<template>
  <div ref="root" class="panel algorithm-explorer">
    <div class="algorithm-toolbar">
      <span class="algorithm-source">已识别模块</span>
      <span class="algorithm-count" title="从 code/ 与 docstring 派生的模块数量">
        {{ counts.modules }}
      </span>
      <button
        class="algorithm-refresh"
        type="button"
        title="刷新项目结构与模块索引"
        aria-label="刷新项目结构与模块索引"
        :disabled="state.busy || index.state.loading"
        @click="refresh"
      >
        <svg
          viewBox="0 0 24 24"
          width="13"
          height="13"
          fill="none"
          stroke="currentColor"
          stroke-width="1.7"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
        >
          <path d="M19 8.5V5m0 0h-3.5M19 5l-2.8 2.8a6 6 0 1 0 1.3 6.2" />
        </svg>
      </button>
    </div>

    <div class="algorithm-filter">
      <input
        v-model="query"
        type="search"
        placeholder="筛选模块…"
        aria-label="筛选算法模块"
        spellcheck="false"
      />
    </div>

    <div class="algorithm-scroll">
      <div
        v-if="index.state.loading && !index.state.index"
        class="algorithm-state"
      >
        <span class="algorithm-spinner" aria-hidden="true" />
        <p role="status">正在解析模块索引…</p>
      </div>

      <div
        v-else-if="index.state.error"
        class="algorithm-state is-error"
        role="alert"
      >
        <p>{{ index.state.error }}</p>
        <button class="secondary-button" type="button" @click="refresh">
          重新读取
        </button>
      </div>

      <div v-else-if="state.treeLoading && !state.tree" class="algorithm-state">
        <span class="algorithm-spinner" aria-hidden="true" />
        <p role="status">正在读取项目结构…</p>
      </div>

      <div
        v-else-if="!state.tree && state.error"
        class="algorithm-state is-error"
        role="alert"
      >
        <p>{{ state.error }}</p>
        <button class="secondary-button" type="button" @click="refresh">
          重新读取
        </button>
      </div>

      <div v-else-if="visible.length === 0" class="algorithm-state">
        <p class="algorithm-title">
          {{ query ? "没有匹配的模块" : "未识别到算法模块" }}
        </p>
        <p v-if="!query && counts.unregistered" class="algorithm-copy">
          {{ counts.unregistered }} 个文件未注册为模块；文件名不会被当作算法。
        </p>
        <p v-else-if="!query" class="algorithm-copy">
          项目没有可解析的 <code>code/</code> Python 文件。
        </p>
      </div>

      <template v-else>
        <button
          v-for="module in visible"
          :key="module.id"
          class="algo-row"
          :class="{ 'is-selected': module.id === selectedId }"
          type="button"
          :title="`${module.path} · ${STATUS_LABELS[module.status]}`"
          @click="open(module.id)"
        >
          <span class="algo-status" :class="`is-${module.status}`" aria-hidden="true" />
          <span class="algo-name">{{ module.name }}</span>
          <span class="algo-meta">
            {{ interfaceCount(module.interfaces.length) }}
            <span class="algo-state">{{ STATUS_LABELS[module.status] }}</span>
          </span>
        </button>
      </template>
    </div>

    <p class="algorithm-foot">
      模块与关联状态来自源码和 docstring · 不代表验证通过
    </p>
  </div>
</template>

<style scoped>
.algorithm-explorer {
  min-width: 0;
  display: flex;
  flex-direction: column;
}

.algorithm-toolbar {
  flex: none;
  height: 36px;
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 0 8px 0 10px;
  border-bottom: 1px solid var(--line);
}

.algorithm-source {
  min-width: 0;
  flex: 1;
  overflow: hidden;
  color: var(--muted);
  font-size: var(--type-meta);
  white-space: nowrap;
  text-overflow: ellipsis;
}

.algorithm-count {
  flex: none;
  color: var(--faint);
  font: var(--type-meta) var(--mono);
}

.algorithm-refresh {
  width: 22px;
  height: 22px;
  display: grid;
  place-items: center;
  flex: none;
  padding: 0;
  border: 1px solid transparent;
  border-radius: 4px;
  background: transparent;
  color: var(--muted);
}

.algorithm-refresh:hover:not(:disabled) {
  border-color: var(--line);
  background: var(--canvas);
  color: var(--ink);
}

.algorithm-filter {
  flex: none;
  padding: 7px 9px;
  border-bottom: 1px solid var(--line);
}

.algorithm-filter input {
  width: 100%;
  height: 26px;
  padding: 0 7px;
  border: 1px solid var(--line);
  border-radius: 5px;
  outline: none;
  background: var(--canvas);
  color: var(--ink);
  font-size: var(--type-meta);
}

.algorithm-filter input:focus {
  border-color: var(--accent);
}

.algorithm-filter input::placeholder {
  color: var(--faint);
}

.algorithm-scroll {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 6px;
}

.algorithm-state {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 7px;
  padding: 18px 10px;
  color: var(--muted);
  font-size: var(--type-meta);
  line-height: 1.55;
}

.algorithm-state p {
  margin: 0;
}

.algorithm-state.is-error {
  color: var(--danger);
}

.algorithm-spinner {
  width: 14px;
  height: 14px;
  border: 2px solid var(--line-strong);
  border-top-color: var(--accent);
  border-radius: 50%;
  animation: algorithm-spin 800ms linear infinite;
}

@keyframes algorithm-spin {
  to {
    transform: rotate(360deg);
  }
}

.algorithm-title {
  color: var(--ink);
  font-size: var(--type-meta);
  font-weight: 600;
}

.algorithm-copy code {
  font: var(--type-meta) var(--mono);
}

.algo-row {
  width: 100%;
  display: grid;
  grid-template-columns: 7px minmax(0, 1fr);
  grid-template-rows: auto auto;
  column-gap: 7px;
  row-gap: 1px;
  align-items: center;
  padding: 6px 7px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  text-align: left;
}

.algo-row:hover {
  background: var(--shell);
}

.algo-row.is-selected {
  background: var(--accent-soft);
}

.algo-status {
  grid-row: 1 / 3;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--faint);
}

.algo-status.is-linked {
  background: var(--accent);
}

.algo-status.is-partial {
  background: #9a7b2f;
}

.algo-status.is-unreadable {
  background: var(--danger);
}

.algo-name {
  overflow: hidden;
  color: var(--ink);
  font: var(--type-meta) var(--mono);
  white-space: nowrap;
  text-overflow: ellipsis;
}

.algo-row.is-selected .algo-name {
  color: var(--accent);
  font-weight: 600;
}

.algo-meta {
  display: flex;
  gap: 6px;
  color: var(--faint);
  font-size: var(--type-meta);
}

.algo-state {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.algorithm-foot {
  flex: none;
  margin: 0;
  padding: 6px 10px;
  border-top: 1px solid var(--line);
  color: var(--faint);
  font-size: var(--type-meta);
  line-height: 1.5;
}
</style>
