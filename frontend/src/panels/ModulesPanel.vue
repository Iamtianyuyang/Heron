<script setup lang="ts">
import { computed, inject, ref } from "vue";
import { NavigationKey } from "../composables/useNavigation";
import { WorkspaceKey } from "../composables/useWorkspace";
import { fileBadge, isTextPath } from "../lib/files";

const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const filter = ref("");

const modules = computed(() =>
  (workspace.state.tree?.entries ?? [])
    .filter(
      (entry) =>
        entry.kind === "file" &&
        entry.path.startsWith("code/") &&
        isTextPath(entry.path),
    )
    .map((entry) => entry.path)
    .sort((left, right) => {
      const depth = left.split("/").length - right.split("/").length;
      return depth !== 0 ? depth : left.localeCompare(right);
    }),
);

const visibleModules = computed(() => {
  const query = filter.value.trim().toLowerCase();
  return query
    ? modules.value.filter((path) => path.toLowerCase().includes(query))
    : modules.value;
});

const groups = computed(() => {
  const map = new Map<string, string[]>();
  for (const path of visibleModules.value) {
    const parts = path.split("/");
    const dir = parts.length > 2 ? parts.slice(1, -1).join("/") : "code";
    const list = map.get(dir) ?? [];
    list.push(path);
    map.set(dir, list);
  }
  return [...map.entries()].map(([dir, paths]) => ({ dir, paths }));
});
</script>

<template>
  <div class="panel modules-panel">
    <div class="panel-toolbar">
      <input
        v-model="filter"
        class="filter-input"
        type="search"
        placeholder="筛选模块…"
        aria-label="筛选算法模块"
        spellcheck="false"
      />
      <span class="panel-count">{{ modules.length }}</span>
    </div>
    <div class="panel-scroll">
      <p v-if="workspace.state.treeLoading && !workspace.state.tree" class="panel-loading">
        正在读取项目结构…
      </p>
      <p v-else-if="visibleModules.length === 0" class="panel-empty-small">
        {{ filter ? "没有匹配的模块。" : "code/ 下还没有文本模块。" }}
      </p>
      <template v-for="group in groups" :key="group.dir">
        <p class="group-label">{{ group.dir }}</p>
        <button
          v-for="path in group.paths"
          :key="path"
          class="module-row"
          :class="{ 'is-selected': workspace.state.selectedPath === path }"
          type="button"
          :title="path"
          @click="navigation.openCode(path)"
        >
          <span class="file-badge">{{ fileBadge(path) }}</span>
          <span class="module-name">{{ path.replace(/^code\//, "") }}</span>
        </button>
      </template>
    </div>
    <p class="panel-footnote">代码模块 · 只读</p>
  </div>
</template>
