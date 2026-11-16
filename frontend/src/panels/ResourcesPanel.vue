<script setup lang="ts">
import { computed, inject, ref, watch } from "vue";
import { NavigationKey } from "../composables/useNavigation";
import { WorkspaceKey } from "../composables/useWorkspace";
import { fileBadge, isTextPath } from "../lib/files";

interface ResourceNode {
  name: string;
  path: string;
  kind: "dir" | "file";
  children: ResourceNode[];
}

interface ResourceRow extends ResourceNode {
  depth: number;
}

const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const expanded = ref<Set<string>>(new Set());

const tree = computed<ResourceNode[]>(() => {
  const root: ResourceNode = { name: "", path: "", kind: "dir", children: [] };
  const folders = new Map<string, ResourceNode>([["", root]]);
  for (const entry of workspace.state.tree?.entries ?? []) {
    const segments = entry.path.split("/");
    const name = segments.pop();
    if (!name) {
      continue;
    }
    const parent = folders.get(segments.join("/")) ?? root;
    const node: ResourceNode = {
      name,
      path: entry.path,
      kind: entry.kind,
      children: [],
    };
    parent.children.push(node);
    if (entry.kind === "dir") {
      folders.set(entry.path, node);
    }
  }
  const sort = (nodes: ResourceNode[]) => {
    nodes.sort((left, right) => {
      if (left.kind !== right.kind) {
        return left.kind === "dir" ? -1 : 1;
      }
      return left.name.localeCompare(right.name);
    });
    nodes.forEach((node) => sort(node.children));
  };
  sort(root.children);
  return root.children;
});

const rows = computed<ResourceRow[]>(() => {
  const result: ResourceRow[] = [];
  const visit = (nodes: ResourceNode[], depth: number) => {
    for (const node of nodes) {
      result.push({ ...node, depth });
      if (node.kind === "dir" && expanded.value.has(node.path)) {
        visit(node.children, depth + 1);
      }
    }
  };
  visit(tree.value, 0);
  return result;
});

const fileCount = computed(
  () => workspace.state.tree?.entries.filter((entry) => entry.kind === "file").length ?? 0,
);

watch(
  () => workspace.state.tree,
  (next) => {
    if (!next) {
      expanded.value = new Set();
      return;
    }
    expanded.value = new Set(
      next.entries
        .filter((entry) => entry.kind === "dir" && !entry.path.includes("/"))
        .map((entry) => entry.path),
    );
  },
  { immediate: true },
);

function toggle(path: string) {
  const next = new Set(expanded.value);
  if (next.has(path)) {
    next.delete(path);
  } else {
    next.add(path);
  }
  expanded.value = next;
}

function isActive(path: string): boolean {
  return (
    workspace.state.selectedPath === path ||
    workspace.state.theoryPath === path ||
    workspace.state.experimentPath === path
  );
}

function openFile(path: string) {
  if (!isTextPath(path)) {
    return;
  }
  if (path.startsWith("theory/") && path.toLowerCase().endsWith(".md")) {
    navigation.openTheory(path);
  } else if (path.startsWith("experiments/")) {
    navigation.openExperiment(path);
  } else {
    navigation.openCode(path);
  }
}
</script>

<template>
  <div class="panel resources-panel">
    <div class="panel-toolbar">
      <span class="resource-project">{{ workspace.state.project?.name }}</span>
      <span class="panel-count">{{ fileCount }}</span>
    </div>
    <div class="panel-scroll resource-scroll">
      <p v-if="workspace.state.treeLoading && !workspace.state.tree" class="panel-loading">
        正在读取项目资源…
      </p>
      <p v-else-if="rows.length === 0" class="panel-empty-small">项目中没有可显示的文件。</p>
      <button
        v-for="row in rows"
        :key="row.path"
        class="resource-row"
        :class="{ 'is-active': isActive(row.path), 'is-folder': row.kind === 'dir' }"
        type="button"
        :style="{ paddingLeft: `${8 + row.depth * 13}px` }"
        :title="row.path"
        :disabled="row.kind === 'file' && !isTextPath(row.path)"
        @click="row.kind === 'dir' ? toggle(row.path) : openFile(row.path)"
      >
        <svg
          v-if="row.kind === 'dir'"
          class="resource-chevron"
          :class="{ 'is-open': expanded.has(row.path) }"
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
        <span v-else class="file-badge">{{ fileBadge(row.path) }}</span>
        <span class="resource-name">{{ row.name }}</span>
      </button>
    </div>
  </div>
</template>
