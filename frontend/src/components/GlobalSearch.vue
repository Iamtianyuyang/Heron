<script setup lang="ts">
import { computed, inject, onMounted, ref, watch } from "vue";
import { NavigationKey } from "../composables/useNavigation";
import { WorkspaceKey } from "../composables/useWorkspace";
import { extensionOf, isTextPath } from "../lib/files";

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ close: [] }>();

const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const query = ref("");
const selected = ref(0);
const input = ref<HTMLInputElement | null>(null);

const entries = computed(() => {
  const all = workspace.state.tree?.entries ?? [];
  return all
    .filter(
      (entry) =>
        entry.kind === "file" &&
        (isTextPath(entry.path) || extensionOf(entry.path) === "pdf"),
    )
    .map((entry) => entry.path);
});

const results = computed(() => {
  const needle = query.value.trim().toLowerCase();
  const list = needle
    ? entries.value.filter((path) => path.toLowerCase().includes(needle))
    : entries.value;
  return list.slice(0, 14);
});

watch(
  () => props.open,
  (open) => {
    if (open) {
      query.value = "";
      selected.value = 0;
      requestAnimationFrame(() => input.value?.focus());
    }
  },
);

watch(results, () => {
  selected.value = 0;
});

function close() {
  emit("close");
}

function openPath(path: string) {
  if (extensionOf(path) === "pdf") {
    navigation.openTheory(path);
  } else if (path.startsWith("theory/") && path.toLowerCase().endsWith(".md")) {
    navigation.openTheory(path);
  } else if (path.startsWith("experiments/")) {
    navigation.openExperiment(path);
  } else {
    navigation.openCode(path);
  }
  close();
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    event.preventDefault();
    close();
  } else if (event.key === "ArrowDown") {
    event.preventDefault();
    selected.value = Math.min(selected.value + 1, results.value.length - 1);
  } else if (event.key === "ArrowUp") {
    event.preventDefault();
    selected.value = Math.max(selected.value - 1, 0);
  } else if (event.key === "Enter" && results.value[selected.value]) {
    event.preventDefault();
    openPath(results.value[selected.value]);
  }
}

onMounted(() => {
  if (props.open) {
    input.value?.focus();
  }
});
</script>

<template>
  <div v-if="open" class="search-backdrop" @mousedown.self="close">
    <section class="search-dialog" role="dialog" aria-modal="true" aria-label="全局搜索" @keydown="onKeydown">
      <div class="search-input-row">
        <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true">
          <circle cx="10.5" cy="10.5" r="5.5" />
          <path d="m15 15 4 4" />
        </svg>
        <input
          ref="input"
          v-model="query"
          type="search"
          placeholder="搜索项目文件…"
          aria-label="搜索项目文件"
          spellcheck="false"
        />
        <span class="search-hint">Esc 关闭</span>
      </div>
      <div class="search-results">
        <button
          v-for="(path, index) in results"
          :key="path"
          class="search-result"
          :class="{ 'is-active': index === selected }"
          type="button"
          :title="path"
          @mouseenter="selected = index"
          @click="openPath(path)"
        >
          <span class="search-result-path">{{ path }}</span>
          <span class="search-result-kind">
            {{ extensionOf(path) === "pdf" ? "论文" : path.startsWith("theory/") ? "理论" : path.startsWith("experiments/") ? "实验" : "源码" }}
          </span>
        </button>
        <p v-if="results.length === 0" class="panel-empty-small">
          {{ query ? "没有匹配的文件。" : "项目还没有可搜索的文件。" }}
        </p>
      </div>
    </section>
  </div>
</template>
