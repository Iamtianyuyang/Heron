<script setup lang="ts">
import { computed, inject } from "vue";
import { WorkspaceKey } from "../../composables/useWorkspace";

const workspace = inject(WorkspaceKey)!;
const state = workspace.state;

const codeFileCount = computed(
  () =>
    state.tree?.entries.filter(
      (entry) => entry.kind === "file" && entry.path.startsWith("code/"),
    ).length ?? 0,
);

function refresh() {
  void workspace.refresh();
}
</script>

<template>
  <div class="panel algorithm-explorer">
    <div class="algorithm-toolbar">
      <span class="algorithm-source">已识别模块</span>
      <span class="algorithm-count" title="已识别的算法模块数量">0</span>
      <button
        class="algorithm-refresh"
        type="button"
        title="刷新项目结构"
        aria-label="刷新项目结构"
        :disabled="state.busy"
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

    <div v-if="state.treeLoading && !state.tree" class="algorithm-state">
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

    <div v-else class="algorithm-state">
      <svg
        class="algorithm-empty-icon"
        viewBox="0 0 24 24"
        width="24"
        height="24"
        fill="none"
        stroke="currentColor"
        stroke-width="1.4"
        stroke-linecap="round"
        stroke-linejoin="round"
        aria-hidden="true"
      >
        <path d="M4 7.3c0-.7.6-1.3 1.3-1.3h4l1.8 1.8h7.6c.7 0 1.3.6 1.3 1.3v8.6c0 .7-.6 1.3-1.3 1.3H5.3c-.7 0-1.3-.6-1.3-1.3z" />
        <path d="M9 13h6" />
      </svg>
      <p class="algorithm-title">未识别到算法模块</p>
      <p class="algorithm-copy">当前项目没有提供算法模块元数据。</p>
      <p v-if="codeFileCount" class="algorithm-copy">
        项目树中的 {{ codeFileCount }} 个 <code>code/</code> 源码文件不会按文件名被当作已注册算法。
      </p>
      <p v-else class="algorithm-copy">
        项目树中没有 <code>code/</code> 源码文件。
      </p>
      <p class="algorithm-hint">
        模块注册信息接入后，这里只显示名称、入口与验证状态均来自项目的真实模块。
      </p>
    </div>

    <p class="algorithm-foot">
      仅显示项目声明的算法模块 · 不把源码文件名当作算法
    </p>
  </div>
</template>

<style scoped>
.algorithm-explorer {
  min-width: 0;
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
  font-size: 11px;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.algorithm-count {
  flex: none;
  color: var(--faint);
  font: 10px var(--mono);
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
  background: var(--shell);
  color: var(--accent);
}

.algorithm-state {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 6px;
  padding: 22px 14px;
  overflow: auto;
}

.algorithm-state p {
  margin: 0;
}

.algorithm-state p[role="status"] {
  color: var(--muted);
  font-size: 12px;
}

.algorithm-state.is-error p {
  color: var(--danger);
  font-size: 12px;
  line-height: 1.6;
}

.algorithm-empty-icon {
  margin-bottom: 3px;
  color: var(--faint);
}

.algorithm-title {
  color: var(--ink);
  font-size: 12.5px;
  font-weight: 600;
}

.algorithm-copy {
  color: var(--body);
  font-size: 11.5px;
  line-height: 1.65;
}

.algorithm-copy code {
  padding: 0 3px;
  border: 1px solid var(--line);
  border-radius: 3px;
  background: var(--shell);
  font: 10px var(--mono);
}

.algorithm-hint {
  color: var(--muted);
  font-size: 10.5px;
  line-height: 1.6;
}

.algorithm-spinner {
  width: 14px;
  height: 14px;
  margin-bottom: 3px;
  border: 1.5px solid var(--line-strong);
  border-top-color: var(--accent);
  border-radius: 50%;
  animation: algorithm-spin 0.9s linear infinite;
}

@keyframes algorithm-spin {
  to {
    transform: rotate(360deg);
  }
}

.algorithm-foot {
  flex: none;
  min-height: 26px;
  margin: 0;
  padding: 5px 10px;
  border-top: 1px solid var(--line);
  color: var(--faint);
  font-size: 9.5px;
  line-height: 1.5;
}
</style>
