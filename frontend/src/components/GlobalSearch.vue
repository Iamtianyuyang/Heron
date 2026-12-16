<script setup lang="ts">
import { computed, inject, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { NavigationKey } from "../composables/useNavigation";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { extensionOf, isOpenablePath } from "../lib/files";
import { codeSymbolKindLabel } from "../lib/codeSymbols";
import { useCodeOutline } from "../composables/useCodeOutline";
import type { ProjectEntry, ProjectSearchHit, TheoryLinksView } from "../lib/types";

const props = withDefaults(defineProps<{ open: boolean; mode?: "all" | "files" | "symbols" }>(), {
  mode: "all",
});
const emit = defineEmits<{ close: [] }>();

const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const bridge = inject(BridgeKey, null);
const query = ref("");
// Keep deliberate keyboard and pointer choices even when delayed content
// matches arrive before the first file. Without an explicit choice, use rank.
const choice = ref<string>();
const input = ref<HTMLInputElement | null>(null);
const options = ref<HTMLElement | null>(null);
let returnFocus: HTMLElement | null = null;
const linksView = ref<TheoryLinksView | null>(null);
const hits = ref<ProjectSearchHit[]>([]);
const pathHits = ref<ProjectEntry[]>([]);
const pathStatus = ref<"idle" | "loading" | "ready" | "error">("idle");
const pathError = ref<string | null>(null);
const pathLimited = ref(false);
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
  () =>
    contentStatus.value !== "loading" &&
    regionsStatus.value !== "loading" &&
    pathStatus.value !== "loading",
);
let searchTimer = 0;
let pathGeneration = 0;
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
        entry.kind === "file" && !entry.path.startsWith("experiments/") &&
        (isOpenablePath(entry.path) || extensionOf(entry.path) === "pdf"),
    )
    .map((entry) => entry.path);
});

type SearchResult =
  | { kind: "file"; key: string; path: string; primary: string; secondary: string; tag: string }
  | { kind: "region"; key: string; path: string; regionId: string; primary: string; secondary: string; tag: string }
  | { kind: "hit"; key: string; path: string; line: number; primary: string; secondary: string; tag: string }
  | { kind: "symbol"; key: string; path: string; line: number; primary: string; secondary: string; tag: string };

const codeOutline = useCodeOutline(() => props.open && props.mode === "symbols");
const symbolEntries = computed(() => codeOutline.report.value?.symbols ?? []);

function fileTag(path: string): string {
  if (extensionOf(path) === "pdf") return "论文";
  return path.startsWith("theory/") ? "理论" : "源码";
}

function excerpt(text: string, compact = false): string[] {
  const needle = query.value.trim().toLowerCase();
  const match = needle ? text.toLowerCase().indexOf(needle) : -1;
  if (match < 0) return [text];
  const start = compact && match > 36 ? match - 22 : 0;
  return [
    (start ? "…" : "") + text.slice(start, match),
    text.slice(match, match + needle.length),
    text.slice(match + needle.length),
  ];
}

const regionEntries = computed(() =>
  (linksView.value?.file.regions ?? [])
    .filter((region) => !region.muted && !region.theory.path.startsWith("experiments/"))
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
  if (props.mode === "symbols") {
    const matches = symbolEntries.value
      .filter((symbol) =>
        !needle ||
        symbol.name.toLowerCase().includes(needle) ||
        (symbol.parent && `${symbol.parent}.${symbol.name}`.toLowerCase().includes(needle)) ||
        codeSymbolKindLabel(symbol.kind).toLowerCase().includes(needle),
      )
      .slice(0, 24)
      .map<SearchResult>((symbol) => ({
        kind: "symbol",
        key: `symbol:${codeOutline.source.value?.path ?? ""}:${symbol.id}`,
        path: codeOutline.source.value?.path ?? "",
        line: symbol.line,
        primary: symbol.parent ? `${symbol.parent}.${symbol.name}` : symbol.name,
        secondary: `${codeOutline.source.value?.path ?? ""}:${symbol.line} · ${symbol.detail}`,
        tag: codeSymbolKindLabel(symbol.kind),
      }));
    return matches;
  }
  const useDiskPaths = Boolean(bridge?.searchProjectPaths) && Boolean(needle);
  const openable = (path: string) => isOpenablePath(path) || extensionOf(path) === "pdf";
  const paths = (useDiskPaths
    ? pathHits.value
        .filter((entry) => entry.kind === "file" && !entry.path.startsWith("experiments/"))
        .map((entry) => entry.path)
    : entries.value.filter((path) => !needle || path.toLowerCase().includes(needle)))
    .filter(openable);
  const fileResults = paths
    .map<SearchResult>((path) => ({
      kind: "file",
      key: `file:${path}`,
      path,
      primary: path,
      secondary: "",
      tag: fileTag(path),
    }));
  if (props.mode === "files") {
    return fileResults.slice(0, 24);
  }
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
  const hitResults = hits.value.filter(hit => !hit.path.startsWith("experiments/")).map<SearchResult>((hit) => ({
    kind: "hit",
    key: `hit:${hit.path}:${hit.line}`,
    path: hit.path,
    line: hit.line,
    primary: `${hit.path}:${hit.line}`,
    secondary: hit.text,
    tag: "内容",
  }));
  const all = [...regions, ...hitResults, ...fileResults];
  const visible = all.slice(0, 18);
  if (choice.value && !visible.some(result => result.key === choice.value)) {
    const chosen = all.find(result => result.key === choice.value);
    if (chosen) visible[visible.length - 1] = chosen;
  }
  return visible;
});

const selected = computed(() => Math.max(0, results.value.findIndex(r => r.key === choice.value)));

let searchGeneration = 0;

async function runContentSearch() {
  const search = bridge?.searchProject;
  const needle = query.value.trim();
  const generation = ++searchGeneration;
  const root = projectRoot();
  if (!search || needle.length < 2 || props.mode !== "all") {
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

async function runPathSearch() {
  const search = bridge?.searchProjectPaths;
  const needle = query.value.trim();
  const generation = ++pathGeneration;
  const root = projectRoot();
  if (!search || !needle || props.mode === "symbols") {
    pathHits.value = [];
    pathStatus.value = "idle";
    pathError.value = null;
    pathLimited.value = false;
    return;
  }
  pathStatus.value = "loading";
  pathError.value = null;
  try {
    const found = await search.call(bridge, needle, null, 80);
    if (
      generation !== pathGeneration ||
      query.value.trim() !== needle ||
      root !== projectRoot()
    ) return;
    pathHits.value = found.entries;
    pathLimited.value = found.truncated;
    pathStatus.value = "ready";
  } catch (cause) {
    if (
      generation !== pathGeneration ||
      query.value.trim() !== needle ||
      root !== projectRoot()
    ) return;
    pathStatus.value = "error";
    pathError.value = cause instanceof Error ? cause.message : String(cause);
  }
}

watch(query, () => {
  window.clearTimeout(searchTimer);
  searchGeneration++;
  pathGeneration++;
  hits.value = [];
  pathHits.value = [];
  pathError.value = null;
  pathStatus.value = "idle";
  pathLimited.value = false;
  choice.value = undefined;
  contentError.value = null;
  contentStatus.value = "idle";
  if (options.value?.parentElement) options.value.parentElement.scrollTop = 0;
  if (props.mode === "symbols") return;
  const needle = query.value.trim();
  const content = props.mode === "all" && needle.length >= 2 && Boolean(bridge?.searchProject);
  const paths = needle.length >= 1 && Boolean(bridge?.searchProjectPaths);
  if (!content && !paths) return;
  if (content) contentStatus.value = "loading";
  if (paths) pathStatus.value = "loading";
  searchTimer = window.setTimeout(() => {
    if (paths) void runPathSearch();
    if (content) void runContentSearch();
  }, 150);
}, { flush:"sync" });

function retryContentSearch() {
  void runContentSearch();
}

function retryPathSearch() {
  void runPathSearch();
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
      returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      query.value = "";
      choice.value = undefined;
      linksView.value = null;
      contentStatus.value = "idle";
      contentError.value = null;
      regionsStatus.value = "idle";
      regionsError.value = null;
      pathHits.value = [];
      pathStatus.value = "idle";
      pathError.value = null;
      pathLimited.value = false;
      if (props.mode === "all") void loadLinks();
      void nextTick(() => input.value?.focus());
    }
  },
);

// Drop the previous project's regions as soon as the workspace switches, even
// if the dialog is closed and no new read starts until it opens again.
watch(projectRoot, () => {
  window.clearTimeout(searchTimer);
  returnFocus = null;
  query.value = "";
  choice.value = undefined;
  linksGeneration++;
  searchGeneration++;
  pathGeneration++;
  linksView.value = null;
  regionsStatus.value = "idle";
  regionsError.value = null;
  contentStatus.value = "idle";
  contentError.value = null;
  hits.value = [];
  pathHits.value = [];
  pathStatus.value = "idle";
  pathError.value = null;
  pathLimited.value = false;
  if (props.open && props.mode === "all") {
    void loadLinks();
  }
});

watch(selected, () => {
  if (choice.value) void nextTick(() =>
    options.value?.querySelector(".is-active")?.scrollIntoView?.({ block: "nearest" }));
});

function close(restore = false) {
  const origin = returnFocus;
  returnFocus = null;
  window.clearTimeout(searchTimer);
  searchGeneration++;
  pathGeneration++;
  emit("close");
  if (restore && origin?.isConnected) void nextTick(() => origin.focus({ preventScroll: true }));
}

function openResult(result: SearchResult) {
  if (result.kind === "hit" || result.kind === "symbol") {
    navigation.openCode(result.path, result.line);
  } else if (result.kind === "region") {
    window.dispatchEvent(
      new CustomEvent("heron-focus-region", {
        detail: { path: result.path, regionId: result.regionId },
      }),
    );
    navigation.openTheory(result.path);
  } else if (extensionOf(result.path) === "pdf" ||
      (result.path.startsWith("theory/") && result.path.toLowerCase().endsWith(".md"))) {
    navigation.openTheory(result.path);
  } else {
    navigation.openCode(result.path);
  }
  close();
}

function move(delta: number) {
  if (!results.value.length) return;
  const index = Math.min(results.value.length - 1, Math.max(0, selected.value + delta));
  choice.value = results.value[index].key;
}

function onKeydown(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229) return;
  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    close(true);
  } else if (event.key === "Tab") {
    event.preventDefault();
    const controls = [...(event.currentTarget as HTMLElement).querySelectorAll<HTMLElement>(
      "input, button:not([tabindex='-1']):not(:disabled)",
    )];
    const index = controls.indexOf(document.activeElement as HTMLElement);
    controls[(index + (event.shiftKey ? -1 : 1) + controls.length) % controls.length]?.focus();
  } else if (!(event.target instanceof HTMLButtonElement)) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      move(event.key === "ArrowDown" ? 1 : -1);
    } else if (event.key === "Enter" && results.value[selected.value]) {
      event.preventDefault();
      openResult(results.value[selected.value]);
    }
  }
}

onMounted(() => {
  if (props.open) {
    if (props.mode === "all") void loadLinks();
    input.value?.focus();
  }
});

onBeforeUnmount(() => {
  window.clearTimeout(searchTimer);
});

const placeholder = computed(() => {
  if (props.mode === "files") return "输入文件名或路径片段，支持缩写…";
  if (props.mode === "symbols") return "搜索当前文件的类、函数、方法…";
  return "查找文件名、原理卡片或代码…";
});
const emptyMessage = computed(() => {
  if (props.mode === "symbols") {
    return query.value.trim()
      ? "当前文件没有匹配的函数、类或方法。"
      : "当前源码没有可列出的函数、类或方法。";
  }
  if (props.mode === "files") return query.value.trim() ? "没有匹配这个名称或缩写的文件。" : "项目还没有可搜索的文件。";
  return query.value.trim() ? "没有匹配的文件、区域或内容。" : "项目还没有可搜索的文件。";
});
const footerHint = computed(() => {
  if (props.mode === "files") return "Ctrl+P";
  if (props.mode === "symbols") return "Ctrl+T · 当前文件";
  return "↑ ↓ 选择　 Enter 打开　 Ctrl+P 文件　 Ctrl+T 符号";
});
</script>

<template>
  <div v-if="open" class="search-backdrop" @mousedown.self.prevent="close(true)">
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
          :placeholder="placeholder"
          role="combobox" aria-controls="project-results" aria-expanded="true" aria-autocomplete="list"
          :aria-activedescendant="results[selected] ? 'project-option-' + selected : undefined"
          aria-label="搜索文件与原理区域"
          spellcheck="false"
        />
        <button type="button" class="search-hint" aria-label="关闭搜索" @click="close(true)">Esc</button>
      </div>
      <div class="search-results">
        <div v-if="mode === 'all' && contentStatus === 'error'" class="search-class-error" role="alert">
          <span>内容搜索失败，结果可能不完整。</span>
          <button type="button" class="search-retry" @click="retryContentSearch">重试内容搜索</button>
        </div>
        <div v-if="mode === 'all' && regionsStatus === 'error'" class="search-class-error" role="alert">
          <span>区域搜索失败，结果可能不完整。</span>
          <button type="button" class="search-retry" @click="retryRegions">重试区域搜索</button>
        </div>
        <div v-if="pathStatus === 'error'" class="search-class-error" role="alert">
          <span>文件名搜索失败{{ pathError ? '：' + pathError : '' }}。</span>
          <button type="button" class="search-retry" @click="retryPathSearch">重试文件名搜索</button>
        </div>
        <div id="project-results" ref="options" role="listbox" aria-label="项目搜索结果">
          <button
            v-for="(result, index) in results"
            :id="'project-option-' + index"
            :key="result.key"
            class="search-result"
            :class="{ 'is-active': index === selected }"
            :aria-selected="index === selected"
            role="option"
            tabindex="-1"
            type="button"
            :title="[result.primary,result.secondary].filter(Boolean).join('\n')"
            @pointermove="choice = result.key"
            @mousedown.prevent
            @click="openResult(result)"
          >
            <span class="search-result-text">
              <span class="search-result-path" :class="{ 'is-label': result.kind === 'region' }">
                <span v-for="(part,i) in excerpt(result.primary)" :key="i" :class="{'is-match':i===1}">{{ part }}</span>
              </span>
              <span v-if="result.secondary" class="search-result-secondary">
                <span v-for="(part,i) in excerpt(result.secondary,true)" :key="i" :class="{'is-match':i===1}">{{ part }}</span>
              </span>
            </span>
            <span class="search-result-kind">{{ result.tag }}</span>
          </button>
        </div>
        <p v-if="results.length === 0" class="panel-empty-small">
          <template v-if="mode === 'all' && query && hasPartialFailure">结果可能不完整，部分来源读取失败后重试。</template>
          <template v-else-if="mode !== 'symbols' && !sourcesSettled">正在搜索…</template>
          <template v-else>{{ emptyMessage }}</template>
        </p>
      </div>
      <footer class="search-guide">
        <span aria-live="polite">{{ mode === "symbols" || sourcesSettled ? (results.length ? (selected + 1) + " / " + results.length : "") : "正在搜索…" }}</span>
        <span>{{ footerHint }}</span>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.search-dialog {
  width:min(680px,calc(100vw - 48px));
  border-color:var(--line);
  border-radius:var(--radius-sheet);
  background:var(--surface);
  box-shadow:0 18px 52px #1a264123, 0 3px 9px #1a26410d;
}
.search-input-row {
  height:48px;
  gap:var(--space-3);
  padding-inline:var(--space-4);
}
.search-input-row input { font-size:var(--type-ui); }
.search-hint {
  cursor:pointer;
  font:inherit;
  font-size:var(--type-meta);
  padding-inline:var(--space-2);
  background:var(--canvas);
  border:1px solid var(--line);
  border-radius:var(--radius-control);
  min-height:var(--target-min);
  color:var(--muted);
}
.search-results {
  overscroll-behavior:contain;
  scrollbar-gutter:stable;
  padding:var(--space-2);
}
.search-result {
  display:grid;
  grid-template-columns:minmax(0,1fr) auto;
  gap:var(--space-3);
  padding:var(--space-2) var(--space-3);
  min-height:34px;
  cursor:pointer;
  border-radius:var(--radius-control);
}
.search-result:not(.is-active):hover { background:transparent; }
.search-result.is-active { background:var(--accent-soft); }
.search-result.is-active .search-result-kind { color:var(--accent-strong); }
.search-result, .search-result-kind { transition: background-color var(--duration-tap) ease, color var(--duration-tap) ease; }
.search-result-text {
  display:grid;
  gap:2px;
  min-width:0;
  grid-template-columns:minmax(0,1fr);
}
.search-result-path,.search-result-secondary {
  max-width:none;
  font:var(--type-meta)/1.5 var(--mono);
}
.search-result-path.is-label { font:inherit; font-size:var(--type-label); font-weight:550; }
.is-match { color:var(--accent-strong); font-weight:650; }
.search-guide {
  display:flex;
  align-items:center;
  justify-content:space-between;
  flex:none;
  font-size:var(--type-meta);
  padding:var(--space-2) var(--space-4);
  color:var(--muted);
  background:var(--canvas);
  border-top:1px solid var(--line);
}
</style>
