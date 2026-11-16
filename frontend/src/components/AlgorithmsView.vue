<script setup lang="ts">
import { computed, inject, ref } from "vue";
import { NavigationKey } from "../composables/useNavigation";
import { WorkspaceKey } from "../composables/useWorkspace";
import { fileBadge, formatBytes, isTextPath } from "../lib/files";

const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;

const modules = computed(() => {
  const entries = workspace.state.tree?.entries ?? [];
  const files = entries
    .filter(
      (entry) =>
        entry.kind === "file" &&
        entry.path.startsWith("code/") &&
        isTextPath(entry.path),
    )
    .sort((left, right) => {
      const depth = left.path.split("/").length - right.path.split("/").length;
      return depth !== 0 ? depth : left.path.localeCompare(right.path);
    });
  return files.map((entry) => ({
    path: entry.path,
    name: entry.path.replace(/^code\//, ""),
    size: entry.size,
  }));
});

const filter = ref("");
const visible = computed(() => {
  const query = filter.value.trim().toLowerCase();
  return query
    ? modules.value.filter((item) => item.path.toLowerCase().includes(query))
    : modules.value;
});

function open(path: string) {
  navigation.openCode(path);
}
</script>

<template>
  <section class="center-view algorithms-view" aria-label="算法模块">
    <header class="view-head">
      <div>
        <h1>算法模块</h1>
        <p>code/ 中的实现单元。打开后在“工作台”中阅读源码。</p>
      </div>
      <span class="view-count">{{ modules.length }} 个模块</span>
    </header>
    <div class="view-toolbar">
      <input
        v-model="filter"
        class="filter-input"
        type="search"
        placeholder="筛选算法模块…"
        aria-label="筛选算法模块"
        spellcheck="false"
      />
    </div>
    <div class="algorithm-list">
      <button
        v-for="item in visible"
        :key="item.path"
        class="algorithm-row"
        type="button"
        :title="item.path"
        @click="open(item.path)"
      >
        <span class="file-badge">{{ fileBadge(item.path) }}</span>
        <span class="algorithm-name">{{ item.name }}</span>
        <span class="algorithm-meta">{{ formatBytes(item.size) }}</span>
        <span class="algorithm-open">在源码中打开</span>
      </button>
      <p v-if="visible.length === 0" class="panel-empty-small">
        {{ filter ? "没有匹配的模块。" : "code/ 下还没有文本模块。" }}
      </p>
    </div>
  </section>
</template>
