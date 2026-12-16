<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { formatBytes } from "../../lib/files";
import {
  filterModules,
  type AlgorithmStatusFilter,
} from "./index";
import type {
  AlgorithmIndexState,
  AlgorithmInterface,
  AlgorithmModule,
  LinkState,
  ModuleStatus,
} from "./model";

const props = defineProps<{
  state: AlgorithmIndexState;
  selectedId: string | null;
}>();

const emit = defineEmits<{
  select: [id: string];
  openSource: [path: string];
  openTheory: [path: string];
  openValidation: [path: string];
  reload: [];
}>();

const query = ref("");
const filter = ref<AlgorithmStatusFilter>("all");

const modules = computed(() => props.state.index?.modules ?? []);
const visible = computed(() =>
  filterModules(modules.value, query.value, filter.value),
);
const selected = computed(
  () => visible.value.find((module) => module.id === props.selectedId) ?? null,
);
const filterActive = computed(() => query.value.trim() !== "" || filter.value !== "all");

function clearFilters() {
  query.value = "";
  filter.value = "all";
}

// Auto-select only when the selected module no longer exists in the index, and
// always from the visible set so an active filter cannot select a hidden row.
watch(
  () => [props.selectedId, modules.value] as const,
  () => {
    if (modules.value.length === 0) {
      return;
    }
    const id = props.selectedId;
    if (id && modules.value.some((module) => module.id === id)) {
      return;
    }
    const next =
      visible.value.find((module) => module.status === "linked") ??
      visible.value[0];
    if (next) {
      emit("select", next.id);
    }
  },
  { immediate: true },
);
const counts = computed(
  () =>
    props.state.index?.counts ?? {
      modules: 0,
      linked: 0,
      partial: 0,
      pending: 0,
      unreadable: 0,
      unregistered: 0,
    },
);
const attention = computed(
  () => counts.value.partial + counts.value.pending + counts.value.unreadable,
);
const unregistered = computed(() => props.state.index?.unregistered ?? []);
const unregisteredTotal = computed(
  () => props.state.index?.unregisteredTotal ?? 0,
);
const truncatedFiles = computed(() => props.state.index?.truncatedFiles ?? 0);
const notices = computed(() => props.state.index?.notices ?? []);

const publicInterfaces = computed(
  () => selected.value?.interfaces.filter((item) => item.isPublic) ?? [],
);
const privateInterfaces = computed(
  () => selected.value?.interfaces.filter((item) => !item.isPublic) ?? [],
);
const displayedInterfaces = computed(() => {
  const pool =
    publicInterfaces.value.length > 0
      ? publicInterfaces.value
      : (selected.value?.interfaces ?? []);
  return [...pool].sort((left, right) => {
    const leftEvidence = left.theory.length + left.validation.length;
    const rightEvidence = right.theory.length + right.validation.length;
    if (leftEvidence !== rightEvidence) {
      return rightEvidence - leftEvidence;
    }
    if (left.isMethod !== right.isMethod) {
      return left.isMethod ? 1 : -1;
    }
    return left.line - right.line;
  });
});
const showingPrivate = computed(
  () =>
    publicInterfaces.value.length === 0 && privateInterfaces.value.length > 0,
);

const STATUS_LABELS: Record<ModuleStatus, string> = {
  linked: "已关联",
  partial: "部分关联",
  pending: "待补充",
  unreadable: "读取失败",
};

const LINK_LABELS: Record<LinkState, string> = {
  resolved: "已解析",
  "missing-file": "文件缺失",
  "missing-anchor": "标题缺失",
  "missing-test": "测试缺失",
  unsafe: "路径不安全",
};

function statusLabel(status: ModuleStatus): string {
  return STATUS_LABELS[status];
}

function linkLabel(state: LinkState): string {
  return LINK_LABELS[state];
}

function resolvedTheory(module: AlgorithmModule): number {
  return module.theory.filter((item) => item.state === "resolved").length;
}

function resolvedValidation(module: AlgorithmModule): number {
  return module.validation.filter((item) => item.state === "resolved").length;
}

function moduleMeta(module: AlgorithmModule): string {
  return `接口 ${module.interfaces.length} · 理论 ${resolvedTheory(module)}/${module.theory.length} · 验证 ${resolvedValidation(module)}/${module.validation.length}`;
}

function interfaceLine(item: AlgorithmInterface): string {
  return `第 ${item.line} 行`;
}

function referenceText(path: string, suffix: string | null): string {
  return suffix ? `${path}${suffix}` : path;
}

function parameterFlag(item: AlgorithmInterface["parameters"][number]): string {
  if (item.kind === "variadic") {
    return "可变位置";
  }
  if (item.kind === "keyword-variadic") {
    return "可变关键字";
  }
  if (item.kind === "keyword-only") {
    return "仅关键字";
  }
  return item.required ? "必填" : "可选";
}
</script>

<template>
  <section class="center-view algorithms-view" aria-label="算法模块">
    <div class="algorithms-surface">
      <header class="view-head">
        <div>
          <h1>算法模块</h1>
          <p>
            从 code_roots 下的实现与函数 docstring 索引；入口只校验文件、标题和测试函数存在。
          </p>
        </div>
        <span class="view-count">
          <template v-if="state.index">
            {{ counts.modules }} 个模块 · {{ counts.linked }} 个已关联
            <template v-if="state.loading"> · 正在重新索引…</template>
          </template>
          <template v-else-if="state.loading">正在索引…</template>
          <template v-else>未索引</template>
        </span>
      </header>

      <div class="view-toolbar algorithms-toolbar">
        <input
          v-model="query"
          class="filter-input"
          type="search"
          placeholder="搜索模块、接口、理论或测试…"
          aria-label="搜索算法模块"
          spellcheck="false"
        />
        <div class="status-filters" role="group" aria-label="按关联状态筛选">
          <button
            type="button"
            :class="{ 'is-active': filter === 'all' }"
            :aria-pressed="filter === 'all'"
            @click="filter = 'all'"
          >
            全部 {{ counts.modules }}
          </button>
          <button
            type="button"
            :class="{ 'is-active': filter === 'linked' }"
            :aria-pressed="filter === 'linked'"
            @click="filter = 'linked'"
          >
            已关联 {{ counts.linked }}
          </button>
          <button
            type="button"
            :class="{ 'is-active': filter === 'attention' }"
            :aria-pressed="filter === 'attention'"
            @click="filter = 'attention'"
          >
            待补充 {{ attention }}
          </button>
        </div>
        <button
          class="reload-button"
          type="button"
          :disabled="state.loading"
          title="重新读取项目文件并校验理论、测试引用"
          @click="emit('reload')"
        >
          重新索引
        </button>
      </div>

      <p
        v-for="notice in notices"
        :key="notice"
        class="list-note reference-notice"
        role="status"
      >
        {{ notice }}
      </p>

      <div v-if="state.loading && !state.index" class="algorithm-state" role="status">
        正在索引 code/ 与理论引用…
      </div>
      <div v-else-if="state.error" class="algorithm-state is-error" role="alert">
        <p>{{ state.error }}</p>
        <button class="secondary-button" type="button" @click="emit('reload')">
          重新索引
        </button>
      </div>
      <div v-else-if="modules.length === 0" class="algorithm-state">
        <p>code/ 中还没有可索引的 Python 实现文件。</p>
        <p class="state-note">
          算法模块来自 code/ 的 .py 文件；测试目录与包初始化文件不计入模块。
        </p>
      </div>

      <div v-else class="algorithms-columns">
        <aside class="module-list-pane" aria-label="算法模块列表">
          <div class="module-list">
            <button
              v-for="module in visible"
              :key="module.id"
              class="module-item"
              :class="{ 'is-selected': module.id === selectedId }"
              type="button"
              :title="module.path"
              @click="emit('select', module.id)"
            >
              <span class="module-item-head">
                <span class="module-item-name">{{ module.name }}</span>
                <span class="status-chip" :class="`is-${module.status}`">
                  {{ statusLabel(module.status) }}
                </span>
              </span>
              <span class="module-item-path">{{ module.path }}</span>
              <span class="module-item-summary">
                {{ module.summary || "无模块说明" }}
              </span>
              <span class="module-item-meta">{{ moduleMeta(module) }}</span>
            </button>
            <p v-if="visible.length === 0" class="panel-empty-small">
              {{ query || filter !== "all" ? "没有匹配的算法模块。" : "code/ 下还没有模块。" }}
            </p>
          </div>

          <p v-if="truncatedFiles > 0" class="list-note">
            已索引前 {{ counts.modules }} 个实现文件，另有 {{ truncatedFiles }} 个超出上限未读取。
          </p>

          <details v-if="unregisteredTotal > 0" class="unregistered">
            <summary>未登记文件 {{ unregisteredTotal }}</summary>
            <button
              v-for="file in unregistered"
              :key="file.path"
              class="unregistered-row"
              type="button"
              :title="file.path"
              @click="emit('openSource', file.path)"
            >
              <span class="unregistered-path">{{ file.path }}</span>
              <span class="unregistered-reason">{{ file.reason }}</span>
            </button>
            <p v-if="unregisteredTotal > unregistered.length" class="list-note">
              仅显示前 {{ unregistered.length }} 个。
            </p>
          </details>
        </aside>

        <section class="module-detail" aria-live="polite">
          <template v-if="selected">
            <header class="detail-head">
              <div class="detail-title">
                <h2>{{ selected.name }}</h2>
                <span class="status-chip" :class="`is-${selected.status}`">
                  {{ statusLabel(selected.status) }}
                </span>
              </div>
              <p class="detail-path">
                <button
                  class="path-link"
                  type="button"
                  :title="`在源码中打开 ${selected.path}`"
                  @click="emit('openSource', selected.path)"
                >
                  {{ selected.path }}
                </button>
                <span v-if="selected.size !== null"> · {{ formatBytes(selected.size) }}</span>
                <span> · {{ selected.lineCount }} 行</span>
              </p>
              <p class="detail-summary">
                {{ selected.summary || "该文件没有模块说明。" }}
              </p>
            </header>

            <p v-if="selected.error" class="detail-error" role="alert">
              {{ selected.error }}
            </p>

            <dl class="module-facts">
              <div>
                <dt>领域</dt>
                <dd>
                  <span class="fact-faint">未标注</span>
                  <span class="fact-note">project.yaml 0.1 不包含领域字段</span>
                </dd>
              </div>
              <div>
                <dt>理论主题</dt>
                <dd>{{ selected.theoryTitle || "未解析到理论文档标题" }}</dd>
              </div>
              <div>
                <dt>接口</dt>
                <dd>
                  {{ publicInterfaces.length }} 个公开 · {{ privateInterfaces.length }} 个内部
                </dd>
              </div>
              <div>
                <dt>理论参考</dt>
                <dd>{{ resolvedTheory(selected) }}/{{ selected.theory.length }} 可解析</dd>
              </div>
              <div>
                <dt>验证入口</dt>
                <dd>{{ resolvedValidation(selected) }}/{{ selected.validation.length }} 可解析</dd>
              </div>
            </dl>

            <div v-if="selected.missing.length" class="gap-box">
              <p class="gap-title">待补充</p>
              <ul>
                <li v-for="gap in selected.missing" :key="gap">{{ gap }}</li>
              </ul>
              <p class="gap-help">
                依据现有 docstring 约定填写
                <code>Theory: theory/…</code>
                与
                <code>Validation: code/tests/…::test_name</code>
                后重新索引。
              </p>
            </div>

            <section class="detail-section">
              <h3>
                接口
                <span class="section-count">{{ selected.interfaces.length }}</span>
              </h3>
              <p v-if="showingPrivate" class="section-note">
                该文件没有公开接口，以下为内部函数。
              </p>
              <article
                v-for="item in displayedInterfaces"
                :key="`${item.name}:${item.line}`"
                class="interface"
              >
                <header class="interface-head">
                  <code class="interface-name">{{ item.name }}</code>
                  <span class="interface-line">{{ interfaceLine(item) }}</span>
                </header>
                <p v-if="item.summary" class="interface-summary">{{ item.summary }}</p>
                <pre class="interface-signature">{{ item.signature }}</pre>
                <dl class="io-list">
                  <div>
                    <dt>输入</dt>
                    <dd>
                      <span
                        v-for="parameter in item.parameters"
                        :key="parameter.name"
                        class="io-param"
                      >
                        <code>{{ parameter.name }}</code>
                        <span v-if="parameter.annotation">{{ parameter.annotation }}</span>
                        <span v-if="parameter.defaultValue !== null" class="io-default">
                          = {{ parameter.defaultValue }}
                        </span>
                        <span class="io-flag">{{ parameterFlag(parameter) }}</span>
                      </span>
                      <span v-if="item.parameters.length === 0" class="io-empty">无参数</span>
                    </dd>
                  </div>
                  <div>
                    <dt>输出</dt>
                    <dd>
                      <span class="io-return">{{ item.returns || "未标注" }}</span>
                    </dd>
                  </div>
                </dl>
                <div
                  v-if="item.theory.length > 0 || item.validation.length > 0"
                  class="interface-links"
                >
                  <button
                    v-for="link in item.theory.filter((entry) => entry.state === 'resolved')"
                    :key="`theory:${link.reference}`"
                    class="ref-chip"
                    type="button"
                    :title="link.reference"
                    @click="emit('openTheory', link.path)"
                  >
                    理论 · {{ referenceText(link.path, link.anchor ? `#${link.anchor}` : null) }}
                  </button>
                  <span
                    v-for="link in item.theory.filter((entry) => entry.state !== 'resolved')"
                    :key="`theory-broken:${link.reference}`"
                    class="ref-chip is-broken"
                    :title="link.detail ?? link.reference"
                  >
                    理论 · {{ link.reference }}（{{ linkLabel(link.state) }}）
                  </span>
                  <button
                    v-for="link in item.validation.filter((entry) => entry.state === 'resolved')"
                    :key="`validation:${link.reference}`"
                    class="ref-chip"
                    type="button"
                    :title="link.reference"
                    @click="emit('openValidation', link.path)"
                  >
                    验证 · {{ referenceText(link.path, link.test ? `::${link.test}` : null) }}
                  </button>
                  <span
                    v-for="link in item.validation.filter((entry) => entry.state !== 'resolved')"
                    :key="`validation-broken:${link.reference}`"
                    class="ref-chip is-broken"
                    :title="link.detail ?? link.reference"
                  >
                    验证 · {{ link.reference }}（{{ linkLabel(link.state) }}）
                  </span>
                </div>
              </article>
              <p v-if="selected.interfaces.length === 0" class="panel-empty-small">
                未发现顶层函数或类方法。
              </p>
            </section>

            <section v-if="selected.theory.length > 0" class="detail-section">
              <h3>
                理论参考
                <span class="section-count">{{ selected.theory.length }}</span>
              </h3>
              <ul class="reference-list">
                <li v-for="link in selected.theory" :key="link.reference">
                  <div class="reference-main">
                    <button
                      v-if="link.state === 'resolved'"
                      class="reference-path"
                      type="button"
                      :title="`打开 ${link.path}`"
                      @click="emit('openTheory', link.path)"
                    >
                      {{ referenceText(link.path, link.anchor ? `#${link.anchor}` : null) }}
                    </button>
                    <span v-else class="reference-path is-broken">{{ link.reference }}</span>
                    <span class="reference-state" :class="`is-${link.state}`">
                      {{ linkLabel(link.state) }}
                    </span>
                  </div>
                  <p v-if="link.title" class="reference-note">{{ link.title }}</p>
                  <p v-if="link.detail" class="reference-note is-bad">{{ link.detail }}</p>
                  <button
                    v-if="link.state === 'resolved'"
                    class="reference-action"
                    type="button"
                    @click="emit('openTheory', link.path)"
                  >
                    打开文档
                  </button>
                </li>
              </ul>
            </section>

            <section v-if="selected.validation.length > 0" class="detail-section">
              <h3>
                验证入口
                <span class="section-count">{{ selected.validation.length }}</span>
              </h3>
              <ul class="reference-list">
                <li v-for="link in selected.validation" :key="link.reference">
                  <div class="reference-main">
                    <button
                      v-if="link.state === 'resolved'"
                      class="reference-path"
                      type="button"
                      :title="`打开 ${link.path}`"
                      @click="emit('openValidation', link.path)"
                    >
                      {{ referenceText(link.path, link.test ? `::${link.test}` : null) }}
                    </button>
                    <span v-else class="reference-path is-broken">{{ link.reference }}</span>
                    <span class="reference-state" :class="`is-${link.state}`">
                      {{ linkLabel(link.state) }}
                    </span>
                  </div>
                  <p v-if="link.line !== null" class="reference-note">
                    测试函数位于第 {{ link.line }} 行
                  </p>
                  <p v-if="link.detail" class="reference-note is-bad">{{ link.detail }}</p>
                  <button
                    v-if="link.state === 'resolved'"
                    class="reference-action"
                    type="button"
                    @click="emit('openValidation', link.path)"
                  >
                    打开测试
                  </button>
                </li>
              </ul>
            </section>

            <footer class="evidence-note">
              证据边界：这里只校验理论文件、标题和测试函数是否存在；Heron
              未运行测试，也不判断实现是否符合理论。
            </footer>
          </template>
          <p v-else-if="filterActive" class="panel-empty-small detail-placeholder">
            没有匹配的算法模块。
            <button class="secondary-button is-small" type="button" @click="clearFilters">清除搜索 / 重置筛选</button>
          </p>
          <p v-else class="panel-empty-small detail-placeholder">
            当前筛选结果中没有选中模块，从结果中选择一个模块。
          </p>
        </section>
      </div>
    </div>
  </section>
</template>

<style scoped>
.algorithms-view {
  padding: 0;
  overflow: hidden;
}

.algorithms-surface {
  height: 100%;
  min-height: 0;
  display: flex;
  flex-direction: column;
  container: algorithms / inline-size;
  padding: 18px 22px 0;
}

.algorithms-toolbar {
  flex: none;
  display: flex;
  align-items: center;
  gap: 10px;
  margin: 12px 0 0;
  flex-wrap: wrap;
}

.algorithms-toolbar .filter-input {
  flex: 1 1 220px;
  max-width: 340px;
}

.status-filters {
  display: flex;
  gap: 2px;
  padding: 2px;
  border: 1px solid var(--line);
  border-radius: 6px;
  background: var(--shell);
}

.status-filters button {
  height: 22px;
  padding: 0 8px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--muted);
  font-size: var(--type-meta);
  white-space: nowrap;
}

.status-filters button:hover {
  background: var(--shell-strong);
  color: var(--ink);
}

.status-filters button.is-active {
  background: var(--canvas);
  color: var(--ink);
  box-shadow: inset 0 0 0 1px var(--line);
}

.reload-button {
  height: 26px;
  padding: 0 9px;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--canvas);
  color: var(--muted);
  font-size: var(--type-meta);
  white-space: nowrap;
}

.reload-button:hover:not(:disabled) {
  border-color: var(--line-strong);
  color: var(--ink);
}

.algorithm-state {
  margin: 18px 0 0;
  padding: 20px 2px;
  border-top: 1px solid var(--line);
  color: var(--muted);
  font-size: var(--type-ui);
  line-height: 1.7;
}

.algorithm-state p {
  margin: 0 0 6px;
}

.algorithm-state.is-error p {
  color: var(--danger);
}

.state-note {
  color: var(--faint);
  font-size: var(--type-meta);
}

.algorithms-columns {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(210px, 0.42fr) minmax(0, 1fr);
  margin-top: 12px;
  border-top: 1px solid var(--line);
}

.module-list-pane {
  min-height: 0;
  overflow: auto;
  padding: 8px 10px 18px 0;
  border-right: 1px solid var(--line);
}

.module-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.module-item {
  width: 100%;
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 8px 9px;
  border: 1px solid transparent;
  border-radius: 5px;
  background: transparent;
  text-align: left;
}

.module-item:hover {
  background: var(--shell);
}

.module-item.is-selected {
  border-color: var(--accent-line);
  background: var(--accent-soft);
}

.module-item-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.module-item-name {
  min-width: 0;
  overflow: hidden;
  color: var(--ink);
  font: var(--type-ui) var(--mono);
  white-space: nowrap;
  text-overflow: ellipsis;
}

.module-item-path {
  overflow: hidden;
  color: var(--muted);
  font: var(--type-meta) var(--mono);
  white-space: nowrap;
  text-overflow: ellipsis;
}

.module-item-summary {
  display: -webkit-box;
  overflow: hidden;
  color: var(--body);
  font-size: var(--type-meta);
  line-height: 1.5;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}

.module-item-meta {
  color: var(--faint);
  font: var(--type-meta) var(--mono);
}

.status-chip {
  flex: none;
  padding: 1px 5px;
  border: 1px solid var(--line);
  border-radius: 3px;
  background: var(--shell);
  color: var(--muted);
  font-size: var(--type-meta);
  line-height: 1.4;
  white-space: nowrap;
}

.status-chip.is-linked {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: var(--accent);
}

.status-chip.is-partial {
  border-color: var(--line-strong);
  background: var(--canvas);
  color: var(--ink);
}

.status-chip.is-unreadable {
  border-color: rgba(155, 65, 56, 0.28);
  background: var(--danger-soft);
  color: var(--danger);
}

.list-note {
  margin: 8px 0 0;
  color: var(--faint);
  font-size: var(--type-meta);
  line-height: 1.5;
}

.reference-notice {
  flex: none;
  margin: 10px 0 0;
  color: var(--muted);
}

.unregistered {
  margin-top: 12px;
  padding-top: 8px;
  border-top: 1px solid var(--line);
}

.unregistered summary {
  color: var(--muted);
  font-size: var(--type-meta);
  cursor: pointer;
}

.unregistered-row {
  width: 100%;
  display: flex;
  flex-direction: column;
  gap: 1px;
  padding: 4px 0;
  border: 0;
  background: transparent;
  text-align: left;
}

.unregistered-path {
  overflow: hidden;
  color: var(--body);
  font: var(--type-meta) var(--mono);
  white-space: nowrap;
  text-overflow: ellipsis;
}

.unregistered-reason {
  color: var(--faint);
  font-size: var(--type-meta);
}

.unregistered-row:hover .unregistered-path {
  color: var(--accent);
}

.module-detail {
  min-height: 0;
  overflow: auto;
  container: detail / inline-size;
  padding: 12px 2px 28px 18px;
}

.detail-placeholder {
  margin-top: 6px;
}

.detail-title {
  display: flex;
  align-items: center;
  gap: 8px;
}

.detail-title h2 {
  margin: 0;
  color: var(--ink-strong);
  font-size: var(--type-prose);
  font-weight: 600;
  letter-spacing: -0.01em;
  overflow-wrap: anywhere;
}

.detail-path {
  margin: 4px 0 0;
  color: var(--muted);
  font: var(--type-meta) var(--mono);
  overflow-wrap: anywhere;
}

.path-link {
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--accent);
  font: inherit;
  text-align: left;
  overflow-wrap: anywhere;
}

.path-link:hover {
  text-decoration: underline;
}

.detail-summary {
  margin: 7px 0 0;
  color: var(--body);
  font-size: var(--type-ui);
  line-height: 1.65;
}

.detail-error {
  margin: 10px 0 0;
  padding: 7px 9px;
  border: 1px solid rgba(155, 65, 56, 0.24);
  border-radius: 4px;
  background: var(--danger-soft);
  color: var(--danger);
  font-size: var(--type-meta);
}

.module-facts {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  margin: 12px 0 0;
  border: 1px solid var(--line);
}

@container detail (min-width: 600px) {
  .module-facts {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
}

@container detail (min-width: 880px) {
  .module-facts {
    grid-template-columns: repeat(5, minmax(0, 1fr));
  }
}

@container detail (max-width: 360px) {
  .module-facts {
    grid-template-columns: minmax(0, 1fr);
  }
}

.module-facts > div {
  min-width: 0;
  padding: 7px 9px;
  border-right: 1px solid var(--line);
  border-bottom: 1px solid var(--line);
}

.module-facts dt {
  color: var(--faint);
  font-size: var(--type-meta);
  letter-spacing: 0.03em;
}

.module-facts dd {
  margin: 2px 0 0;
  color: var(--ink);
  font-size: var(--type-meta);
  line-height: 1.5;
  overflow-wrap: anywhere;
}

.fact-faint {
  color: var(--muted);
}

.fact-note {
  display: block;
  color: var(--faint);
  font-size: var(--type-meta);
}

.gap-box {
  margin: 12px 0 0;
  padding: 8px 10px;
  border: 1px dashed var(--line-strong);
  border-radius: 4px;
  background: var(--shell);
}

.gap-title {
  margin: 0;
  color: var(--ink);
  font-size: var(--type-meta);
  font-weight: 600;
}

.gap-box ul {
  margin: 4px 0 0;
  padding-left: 16px;
  color: var(--muted);
  font-size: var(--type-meta);
  line-height: 1.6;
}

.gap-help {
  margin: 5px 0 0;
  color: var(--faint);
  font-size: var(--type-meta);
  line-height: 1.6;
}

.gap-help code {
  font: var(--type-meta) var(--mono);
  color: var(--muted);
}

.detail-section {
  margin-top: 16px;
  padding-top: 10px;
  border-top: 1px solid var(--line);
}

.detail-section h3 {
  display: flex;
  align-items: baseline;
  gap: 6px;
  margin: 0 0 4px;
  color: var(--ink);
  font-size: var(--type-meta);
  font-weight: 600;
}

.section-count {
  color: var(--faint);
  font: var(--type-meta) var(--mono);
  font-weight: 400;
}

.section-note {
  margin: 0 0 4px;
  color: var(--faint);
  font-size: var(--type-meta);
}

.interface {
  padding: 9px 0 11px;
  border-bottom: 1px solid var(--line);
}

.interface:last-of-type {
  border-bottom: 0;
}

.interface-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
}

.interface-name {
  color: var(--ink);
  font: var(--type-meta) var(--mono);
  overflow-wrap: anywhere;
}

.interface-line {
  flex: none;
  color: var(--faint);
  font: var(--type-meta) var(--mono);
}

.interface-summary {
  margin: 3px 0 0;
  color: var(--body);
  font-size: var(--type-meta);
  line-height: 1.6;
}

.interface-signature {
  margin: 6px 0;
  padding: 6px 8px;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--shell);
  color: var(--ink);
  font: var(--type-meta)/1.65 var(--mono);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.io-list {
  display: grid;
  gap: 4px;
  margin: 0;
}

.io-list > div {
  display: grid;
  grid-template-columns: 34px minmax(0, 1fr);
  gap: 6px;
  align-items: start;
}

.io-list dt {
  color: var(--faint);
  font-size: var(--type-meta);
  line-height: 1.8;
}

.io-list dd {
  min-width: 0;
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  margin: 0;
}

.io-param {
  display: inline-flex;
  align-items: baseline;
  gap: 4px;
  max-width: 100%;
  padding: 1px 5px;
  border: 1px solid var(--line);
  border-radius: 3px;
  background: var(--canvas);
  color: var(--muted);
  font: var(--type-meta) var(--mono);
  overflow-wrap: anywhere;
}

.io-param code {
  color: var(--ink);
  font: inherit;
}

.io-default {
  color: var(--muted);
}

.io-flag {
  color: var(--faint);
  font: var(--type-meta) var(--sans);
  white-space: nowrap;
}

.io-empty,
.io-return {
  color: var(--muted);
  font: var(--type-meta) var(--mono);
}

.interface-links {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  margin-top: 7px;
}

.ref-chip {
  max-width: 100%;
  padding: 1px 6px;
  border: 1px solid var(--accent-line);
  border-radius: 3px;
  background: var(--accent-soft);
  color: var(--accent);
  font: var(--type-meta) var(--mono);
  text-align: left;
  overflow-wrap: anywhere;
}

button.ref-chip:hover {
  border-color: var(--accent);
}

.ref-chip.is-broken {
  border-color: rgba(155, 65, 56, 0.24);
  background: var(--danger-soft);
  color: var(--danger);
}

.reference-list {
  margin: 4px 0 0;
  padding: 0;
  list-style: none;
}

.reference-list li {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  gap: 2px 8px;
  padding: 5px 0;
  border-bottom: 1px solid var(--line);
}

.reference-list li:last-child {
  border-bottom: 0;
}

.reference-main {
  min-width: 0;
  display: flex;
  align-items: baseline;
  gap: 6px;
  flex-wrap: wrap;
}

.reference-path {
  min-width: 0;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--accent);
  font: var(--type-meta) var(--mono);
  text-align: left;
  overflow-wrap: anywhere;
}

.reference-path.is-broken {
  color: var(--danger);
}

button.reference-path:hover {
  text-decoration: underline;
}

.reference-state {
  flex: none;
  padding: 0 4px;
  border: 1px solid var(--line);
  border-radius: 3px;
  color: var(--muted);
  font-size: var(--type-meta);
  line-height: 1.5;
}

.reference-state.is-resolved {
  border-color: var(--accent-line);
  color: var(--accent);
}

.reference-state.is-missing-file,
.reference-state.is-missing-anchor,
.reference-state.is-missing-test,
.reference-state.is-unsafe {
  border-color: rgba(155, 65, 56, 0.24);
  color: var(--danger);
}

.reference-note {
  grid-column: 1 / -1;
  margin: 1px 0 0;
  color: var(--faint);
  font-size: var(--type-meta);
  line-height: 1.5;
  overflow-wrap: anywhere;
}

.reference-note.is-bad {
  color: var(--danger);
}

.reference-action {
  grid-column: 2;
  grid-row: 1;
  align-self: center;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--muted);
  font-size: var(--type-meta);
  white-space: nowrap;
}

.reference-action:hover {
  color: var(--accent);
}

.evidence-note {
  margin-top: 18px;
  padding-top: 8px;
  border-top: 1px solid var(--line);
  color: var(--faint);
  font-size: var(--type-meta);
  line-height: 1.6;
}

@container algorithms (max-width: 560px) {
  .algorithms-surface {
    padding: 14px 14px 0;
  }

  .algorithms-toolbar .filter-input {
    flex-basis: 100%;
    max-width: none;
  }

  .algorithms-columns {
    display: block;
    overflow: auto;
    padding-bottom: 24px;
  }

  .module-list-pane {
    overflow: visible;
    padding-right: 0;
    border-right: 0;
  }

  .module-detail {
    overflow: visible;
    margin-top: 10px;
    padding: 12px 0 24px;
    border-top: 1px solid var(--line);
  }
}
</style>
