<script setup lang="ts">
import { computed, inject, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { NavigationKey } from "../composables/useNavigation";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { extensionOf, isTextPath } from "../lib/files";
import type { ProjectSearchHit, TheoryLinksView } from "../lib/types";

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ close: [] }>();

const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const bridge = inject(BridgeKey, null);
const query = ref("");
const selected = ref(0);
const input = ref<HTMLInputElement | null>(null);
const linksView = ref<TheoryLinksView | null>(null);
const hits = ref<ProjectSearchHit[]>([]);
// Per-class read failures stay visible instead of collapsing into the
// zero-match copy; each class retries independently against the query.
const contentError = ref<string | null>(null);
const regionsError = ref<string | null>(null);
const contentStatus = ref<"idle" | "loading" | "ready" | "error">("idle");
const regionsStatus = ref<"idle" | "loading" | "ready" | "error">("idle");
const hasPartialFailure = computed(
  () => contentStatus.value === "error" || regionsStatus.value === "error",
);
const sourcesSettled = computed(
  () => contentStatus.value !== "loading" && regionsStatus.value !== "loading",
);
let searchTimer = 0;
// The dialog lives at the app root and survives project switches, so a
// registry read must prove it still belongs to the same project and the same
// request before it may publish regions.
let linksGeneration = 0;

function projectRoot(): string | null {
  return workspace.state.project?.root ?? null;
}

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

type SearchResult =
  | { kind: "file"; key: string; path: string; primary: string; secondary: string; tag: string }
  | { kind: "region"; key: string; path: string; regionId: string; primary: string; secondary: string; tag: string }
  | { kind: "hit"; key: string; path: string; line: number; primary: string; secondary: string; tag: string };

function fileTag(path: string): string {
  return extensionOf(path) === "pdf"
    ? "论文"
    : path.startsWith("theory/")
      ? "理论"
      : path.startsWith("experiments/")
        ? "实验"
        : "源码";
}

const regionEntries = computed(() =>
  (linksView.value?.file.regions ?? [])
    .filter((region) => !region.muted)
    .map((region) => ({
      id: region.id,
      path: region.theory.path,
      label: region.label,
      summary: region.summary,
      quote: region.theory.start.text,
    })),
);

const results = computed<SearchResult[]>(() => {
  const needle = query.value.trim().toLowerCase();
  const fileResults = entries.value
    .filter((path) => !needle || path.toLowerCase().includes(needle))
    .map<SearchResult>((path) => ({
      kind: "file",
      key: `file:${path}`,
      path,
      primary: path,
      secondary: "",
      tag: fileTag(path),
    }));
  if (!needle) {
    return fileResults.slice(0, 14);
  }
  const regions = regionEntries.value
    .map((region) => {
      const rank = region.label.toLowerCase().includes(needle)
        ? 0
        : region.summary.toLowerCase().includes(needle)
          ? 1
          : region.quote.toLowerCase().includes(needle)
            ? 2
            : -1;
      return { region, rank };
    })
    .filter((item) => item.rank >= 0)
    .sort((left, right) => left.rank - right.rank)
    .map<SearchResult>(({ region }) => ({
      kind: "region",
      key: `region:${region.id}`,
      path: region.path,
      regionId: region.id,
      primary: region.label,
      secondary: region.path,
      tag: "区域",
    }));
  const hitResults = hits.value.map<SearchResult>((hit) => ({
    kind: "hit",
    key: `hit:${hit.path}:${hit.line}`,
    path: hit.path,
    line: hit.line,
    primary: `${hit.path}:${hit.line}`,
    secondary: hit.text,
    tag: "内容",
  }));
  return [...regions, ...hitResults, ...fileResults].slice(0, 18);
});

let searchGeneration = 0;

async function runContentSearch() {
  const search = bridge?.searchProject;
  const needle = query.value.trim();
  const generation = ++searchGeneration;
  const root = projectRoot();
  if (!search || needle.length < 2) {
    hits.value = [];
    contentStatus.value = "idle";
    contentError.value = null;
    return;
  }
  contentStatus.value = "loading";
  contentError.value = null;
  try {
    const found = await search(needle, 40);
    if (
      generation !== searchGeneration ||
      query.value.trim() !== needle ||
      root !== projectRoot()
    ) {
      return;
    }
    hits.value = found;
    contentStatus.value = "ready";
  } catch (cause) {
    if (
      generation !== searchGeneration ||
      query.value.trim() !== needle ||
      root !== projectRoot()
    ) {
      return;
    }
    contentStatus.value = "error";
    contentError.value = cause instanceof Error ? cause.message : String(cause);
  }
}

watch(query, () => {
  window.clearTimeout(searchTimer);
  const needle = query.value.trim();
  if (needle.length < 2) {
    searchGeneration += 1;
    hits.value = [];
    contentStatus.value = "idle";
    contentError.value = null;
    return;
  }
  searchTimer = window.setTimeout(() => {
    void runContentSearch();
  }, 150);
});

function retryContentSearch() {
  void runContentSearch();
}

function retryRegions() {
  void loadLinks();
}

async function loadLinks() {
  const load = bridge?.loadTheoryLinks;
  if (!load) {
    return;
  }
  const generation = ++linksGeneration;
  const root = projectRoot();
  regionsStatus.value = "loading";
  regionsError.value = null;
  try {
    const view = await load();
    if (generation !== linksGeneration || root !== projectRoot()) {
      return;
    }
    linksView.value = view;
    regionsStatus.value = "ready";
  } catch (cause) {
    if (generation === linksGeneration && root === projectRoot()) {
      linksView.value = null;
      regionsStatus.value = "error";
      regionsError.value = cause instanceof Error ? cause.message : String(cause);
    }
  }
}

watch(
  () => props.open,
  (open) => {
    if (open) {
      query.value = "";
      selected.value = 0;
      contentStatus.value = "idle";
      contentError.value = null;
      regionsStatus.value = "idle";
      regionsError.value = null;
      void loadLinks();
      requestAnimationFrame(() => input.value?.focus());
    }
  },
);

// Drop the previous project's regions as soon as the workspace switches, even
// if the dialog is closed and no new read starts until it opens again.
watch(projectRoot, () => {
  linksGeneration++;
  searchGeneration++;
  linksView.value = null;
  regionsStatus.value = "idle";
  regionsError.value = null;
  contentStatus.value = "idle";
  contentError.value = null;
  hits.value = [];
  if (props.open) {
    void loadLinks();
  }
});

watch(results, () => {
  selected.value = 0;
});

function close() {
  emit("close");
}

function openResult(result: SearchResult) {
  if (result.kind === "hit") {
    navigation.openCode(result.path, result.line);
    close();
    return;
  }
  if (result.kind === "region") {
    window.dispatchEvent(
      new CustomEvent("heron-focus-region", {
        detail: { path: result.path, regionId: result.regionId },
      }),
    );
    navigation.openTheory(result.path);
  } else {
    openPath(result.path);
  }
  close();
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
  if (event.isComposing || event.keyCode === 229) {
    return;
  }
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
    openResult(results.value[selected.value]);
  }
}

onMounted(() => {
  void loadLinks();
  if (props.open) {
    input.value?.focus();
  }
});

onBeforeUnmount(() => {
  window.clearTimeout(searchTimer);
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
          placeholder="搜索文件、原理区域…"
          aria-label="搜索文件与原理区域"
          spellcheck="false"
        />
        <span class="search-hint">Esc 关闭</span>
      </div>
      <div class="search-results">
        <div v-if="contentStatus === 'error'" class="search-class-error" role="alert">
          <span>内容搜索失败，结果可能不完整。</span>
          <button type="button" class="search-retry" @click="retryContentSearch">重试内容搜索</button>
        </div>
        <div v-if="regionsStatus === 'error'" class="search-class-error" role="alert">
          <span>区域搜索失败，结果可能不完整。</span>
          <button type="button" class="search-retry" @click="retryRegions">重试区域搜索</button>
        </div>
        <button
          v-for="(result, index) in results"
          :key="result.key"
          class="search-result"
          :class="{ 'is-active': index === selected }"
          type="button"
          :title="result.kind === 'region' ? result.secondary : result.path"
          @mouseenter="selected = index"
          @click="openResult(result)"
        >
          <span class="search-result-path">{{ result.primary }}</span>
          <span v-if="result.secondary" class="search-result-secondary">{{ result.secondary }}</span>
          <span class="search-result-kind">{{ result.tag }}</span>
        </button>
        <p v-if="results.length === 0" class="panel-empty-small">
          <template v-if="query && hasPartialFailure">结果可能不完整，部分来源读取失败后重试。</template>
          <template v-else-if="!sourcesSettled">正在搜索…</template>
          <template v-else>{{ query ? "没有匹配的文件、区域或内容。" : "项目还没有可搜索的文件。" }}</template>
        </p>
      </div>
    </section>
  </div>
</template>
