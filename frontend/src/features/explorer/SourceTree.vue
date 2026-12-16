<script setup lang="ts">
import {
  computed,
  inject,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  shallowRef,
  watch,
} from "vue";
import ExplorerIcon from "./ExplorerIcon.vue";
import SourceFolders from "../../components/SourceFolders.vue";
import ContextMenu, {
  type ContextMenuEntry,
  type ContextMenuState,
} from "../../components/ContextMenu.vue";
import { NavigationKey } from "../../composables/useNavigation";
import { SourceActionsKey } from "../../composables/sourceActions";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { BridgeKey } from "../../lib/bridge";
import { errorMessage } from "../../lib/errors";
import { basename, extensionOf, isImagePath, isOpenablePath, isTextPath } from "../../lib/files";
import type { ProjectDirectory, ProjectPathSearch } from "../../lib/types";
import {
  DIRECTORY_PAGE_SIZE,
  LAZY_ROW_HEIGHT,
  decodedName,
  lazyNode,
  type LazyNode,
} from "./lazyTree";
import type { ExplorerCategory } from "./tree";

interface TreeDirectory {
  entries: LazyNode[];
  total: number;
  offset: number;
  hasMore: boolean;
  truncated: boolean;
  loading?: boolean;
  error?: string;
}

interface TreeRow {
  key: string;
  name: string;
  path: string;
  parentPath: string;
  kind: "file" | "dir" | "empty" | "more" | "error";
  category: ExplorerCategory;
  depth: number;
  expanded: boolean;
  previewable: boolean;
  selectable: boolean;
  loading: boolean;
  total?: number;
}

const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const bridge = inject(BridgeKey)!;
const sourceActions = inject(SourceActionsKey);
const state = workspace.state;

const directories = shallowRef<Record<string, TreeDirectory>>({});
const expanded = shallowRef<ReadonlySet<string>>(new Set());
const query = ref("");
const activeKey = ref<string | null>(null);
const notice = ref<string | null>(null);
const initializing = ref(true);
const failed = ref<string | null>(null);
const treeEl = ref<HTMLElement | null>(null);
const contextMenu = ref<ContextMenuState | null>(null);
const searchInput = ref<HTMLInputElement | null>(null);
const scrollTop = ref(0);
const viewportHeight = ref(520);
let epoch = 0;
let resizeObserver: ResizeObserver | null = null;
const inflight = new Set<string>();

const trimmedQuery = computed(() => query.value.trim());
const hits = ref<ProjectPathSearch | null>(null);
const searching = ref(false);
const searchError = ref<string | null>(null);
let searchTimer = 0;
let searchEpoch = 0;

function normalizeDirectory(raw: ProjectDirectory): ProjectDirectory {
  // Keep the adapter tolerant of both direct Tauri JSON (snake_case) and the
  // typed bridge used by tests.
  const value = raw as ProjectDirectory & { has_more?: boolean };
  return {
    path: value.path,
    entries: value.entries,
    offset: value.offset,
    total: value.total,
    hasMore: value.hasMore ?? value.has_more ?? false,
    truncated: value.truncated,
  };
}

async function readDirectory(
  path: string,
  append = false,
  token = epoch,
  background = false,
): Promise<void> {
  const read = bridge.getProjectDirectory;
  if (!read) return;
  const previous = directories.value[path];
  const offset = append ? previous?.entries.length ?? 0 : 0;
  const request = `${token}:${path}:${offset}`;
  if (inflight.has(request)) return;
  inflight.add(request);
  if (!append) {
    directories.value = {
      ...directories.value,
      [path]: previous
        ? { ...previous, loading: true, error: undefined }
        : {
            entries: [],
            total: 0,
            offset: 0,
            hasMore: false,
            truncated: false,
            loading: true,
          },
    };
  }
  try {
    const raw = await read.call(bridge, path, offset, DIRECTORY_PAGE_SIZE);
    if (token !== epoch) return;
    if (!raw) return;
    const result = normalizeDirectory(raw);
    const nodes = result.entries.map((entry) => lazyNode(entry, isOpenablePath));
    const bucket: TreeDirectory = {
      entries: append ? [...(prevEntries(path) ?? []), ...nodes] : nodes,
      total: result.total,
      offset: result.offset,
      hasMore: result.hasMore,
      truncated: result.truncated,
      loading: false,
    };
    directories.value = { ...directories.value, [path]: bucket };
  } catch (cause) {
    if (token !== epoch) return;
    const message = errorMessage(cause);
    if (!background) {
      if (path === "" && !append) failed.value = message;
      else notice.value = message;
    }
    const current = directories.value[path];
    if (current) {
      directories.value = {
        ...directories.value,
        [path]: { ...current, loading: false, error: message },
      };
    }
  } finally {
    inflight.delete(request);
  }
}

function prevEntries(path: string): LazyNode[] | undefined {
  return directories.value[path]?.entries;
}

async function initialize(token: number): Promise<void> {
  initializing.value = true;
  failed.value = null;
  notice.value = null;
  directories.value = {};
  expanded.value = new Set();
  scrollTop.value = 0;
  try {
    await readDirectory("", false, token);
    if (token === epoch && state.selectedPath) void revealPath(state.selectedPath);
  } finally {
    if (token === epoch) initializing.value = false;
  }
}

function refresh(): void {
  epoch += 1;
  inflight.clear();
  contextMenu.value = null;
  const token = epoch;
  void initialize(token);
}

function isExpanded(path: string): boolean {
  return expanded.value.has(path);
}

function toggleDirectory(path: string): void {
  if (!path) return;
  const next = new Set(expanded.value);
  if (next.has(path)) {
    next.delete(path);
  } else {
    next.add(path);
    if (!directories.value[path]) void readDirectory(path, false, epoch);
  }
  expanded.value = next;
  activeKey.value = `dir:${path}`;
}

function loadMore(path: string): void {
  if (directories.value[path]?.loading) return;
  void readDirectory(path, true, epoch);
}

async function copyProjectPath(path: string): Promise<void> {
  if (!bridge.copyText) {
    notice.value = "当前环境不支持复制项目路径";
    return;
  }
  try {
    await bridge.copyText(path);
    notice.value = `已复制项目路径：${path}`;
  } catch (cause) {
    notice.value = `复制失败：${errorMessage(cause)}`;
  }
}

function refreshDirectory(path: string): void {
  if (!path) {
    refresh();
    return;
  }
  const next = { ...directories.value };
  delete next[path];
  directories.value = next;
  if (isExpanded(path)) void readDirectory(path, false, epoch);
}

function openRowContextMenu(row: TreeRow, event: MouseEvent, returnFocus: HTMLElement | null): void {
  event.preventDefault();
  activeKey.value = row.key;
  const items: ContextMenuEntry[] = [];
  if (row.kind === "file") {
    const previewable = isTextPath(row.path) || isImagePath(row.path) || extensionOf(row.path) === "pdf";
    items.push({
      id: `open:${row.path}`,
      label: "打开",
      shortcut: "Enter",
      disabledReason: previewable ? undefined : `${row.name} 不是可预览的文件`,
      select: () => openFile(row.path),
    });
  } else if (row.kind === "dir") {
    items.push(
      {
        id: `toggle:${row.path}`,
        label: row.expanded ? "收起文件夹" : "展开文件夹",
        shortcut: "Enter",
        select: () => toggleDirectory(row.path),
      },
      {
        id: `refresh:${row.path}`,
        label: "刷新文件夹",
        select: () => refreshDirectory(row.path),
      },
    );
  }
  if (items.length) items.push({ kind: "separator", id: `separator:${row.path}` });
  items.push({
    id: `copy:${row.path}`,
    label: "复制项目路径",
    disabledReason: bridge.copyText ? undefined : "当前环境不支持复制项目路径",
    select: () => copyProjectPath(row.path),
  });
  contextMenu.value = {
    anchor: { x: event.clientX, y: event.clientY },
    items,
    returnFocus,
    ariaLabel: `${row.name} 操作`,
  };
}

function buildRows(path: string, depth: number, rows: TreeRow[]): void {
  if (depth > 64) return;
  const bucket = directories.value[path];
  if (!bucket || bucket.loading && !bucket.entries.length) return;
  const ordered = [...bucket.entries].sort((left, right) => {
    if (left.kind !== right.kind) return left.kind === "dir" ? -1 : 1;
    return left.name.localeCompare(right.name, undefined, { numeric: true, sensitivity: "base" });
  });
  for (const node of ordered) {
    if (node.kind === "file") {
      rows.push({
        key: `file:${node.path}`,
        name: node.name,
        path: node.path,
        parentPath: path,
        kind: "file",
        category: node.category,
        depth,
        expanded: false,
        previewable: node.previewable,
        selectable: true,
        loading: false,
      });
      continue;
    }
    const open = isExpanded(node.path);
    const child = directories.value[node.path];
    rows.push({
      key: `dir:${node.path}`,
      name: node.name,
      path: node.path,
      parentPath: path,
      kind: "dir",
      category: "folder",
      depth,
      expanded: open,
      previewable: false,
      selectable: true,
      loading: open && (child?.loading ?? false),
      total: child?.total,
    });
    if (!open) continue;
    if (child?.error) {
      rows.push({
        key: `error:${node.path}`,
        name: `无法读取：${child.error}`,
        path: node.path,
        parentPath: node.path,
        kind: "error",
        category: "folder",
        depth: depth + 1,
        expanded: false,
        previewable: false,
        selectable: false,
        loading: false,
      });
      continue;
    }
    if (!child || child.loading) continue;
    if (!child.entries.length) {
      rows.push({
        key: `empty:${node.path}`,
        name: "空文件夹",
        path: node.path,
        parentPath: node.path,
        kind: "empty",
        category: "folder",
        depth: depth + 1,
        expanded: false,
        previewable: false,
        selectable: false,
        loading: false,
      });
      continue;
    }
    buildRows(node.path, depth + 1, rows);
    if (child.hasMore) {
      rows.push({
        key: `more:${node.path}`,
        name: `显示更多（已显示 ${child.entries.length} / ${child.total} 项）`,
        path: node.path,
        parentPath: node.path,
        kind: "more",
        category: "folder",
        depth: depth + 1,
        expanded: false,
        previewable: false,
        selectable: true,
        loading: false,
        total: child.total,
      });
    }
  }
}

const rows = computed<TreeRow[]>(() => {
  const result: TreeRow[] = [];
  const root = directories.value[""];
  if (!root || root.loading && !root.entries.length) return result;
  buildRows("", 0, result);
  if (root.hasMore) {
    result.push({
      key: "more:",
      name: `显示更多（已显示 ${root.entries.length} / ${root.total} 项）`,
      path: "",
      parentPath: "",
      kind: "more",
      category: "folder",
      depth: 0,
      expanded: false,
      previewable: false,
      selectable: true,
      loading: false,
      total: root.total,
    });
  }
  return result;
});

const focusableKey = computed(() => {
  const current = rows.value.find((row) => row.selectable && row.key === activeKey.value);
  if (current) return current.key;
  return rows.value.find((row) => row.selectable)?.key ?? null;
});

const visibleCount = computed(() => {
  const start = Math.max(0, Math.floor(scrollTop.value / LAZY_ROW_HEIGHT) - 6);
  const count = Math.ceil(viewportHeight.value / LAZY_ROW_HEIGHT) + 12;
  return { start, end: Math.min(rows.value.length, start + count) };
});
const visibleRows = computed(() =>
  rows.value.slice(visibleCount.value.start, visibleCount.value.end).map((row, offset) => ({
    row,
    index: visibleCount.value.start + offset,
  })),
);
const canvasHeight = computed(() => rows.value.length * LAZY_ROW_HEIGHT + 8);
const rootCount = computed(() => directories.value[""]?.total ?? null);
const countLabel = computed(() => {
  if (trimmedQuery.value) return searching.value ? "…" : String(hits.value?.entries.length ?? 0);
  if (initializing.value) return "—";
  return rootCount.value === null ? "—" : String(rootCount.value);
});
const countTitle = computed(() => {
  if (trimmedQuery.value) {
    const scanned = hits.value?.scanned ?? 0;
    return `${hits.value?.entries.length ?? 0} 个匹配文件，检查 ${scanned} 个文件${hits.value?.truncated ? "，项目很大，结果可能不完整" : ""}`;
  }
  return `项目根目录共有 ${rootCount.value ?? 0} 项`;
});
const footText = computed(() => {
  if (notice.value) return notice.value;
  if (failed.value) return failed.value;
  if (trimmedQuery.value && hits.value) {
    return hits.value.truncated
      ? `已检查 ${hits.value.scanned} 个文件，项目很大，结果可能不完整`
      : `已在 ${hits.value.scanned} 个文件中找到 ${hits.value.entries.length} 个路径`;
  }
  if (trimmedQuery.value && searchError.value) return searchError.value;
  const active = rows.value.find((row) => row.key === activeKey.value);
  if (active && active.kind !== "empty" && active.kind !== "error") return active.path || "项目根目录";
  if (state.selectedPath) return state.selectedPath;
  return "项目根目录";
});

function isSelected(row: TreeRow): boolean {
  if (row.kind !== "file") return false;
  const primary =
    navigation.view.value === "docs"
      ? state.theoryPath
      : navigation.view.value === "experiments"
        ? state.experimentPath
        : state.selectedPath;
  return primary === row.path || state.theoryPath === row.path;
}

function openFile(path: string): void {
  if (extensionOf(path) === "pdf") {
    notice.value = null;
    navigation.openTheory(path);
    return;
  }
  if (!isTextPath(path) && !isImagePath(path)) {
    notice.value = `${basename(path)} 不是可预览的文本文件`;
    return;
  }
  notice.value = null;
  activeKey.value = `file:${path}`;
  if (path.startsWith("theory/") && path.toLowerCase().endsWith(".md")) {
    navigation.openTheory(path);
  } else if (path.startsWith("experiments/")) {
    navigation.openExperiment(path);
  } else {
    navigation.openCode(path);
  }
}

function activateRow(row: TreeRow): void {
  if (!row.selectable) return;
  activeKey.value = row.key;
  if (row.kind === "more") {
    loadMore(row.path);
    return;
  }
  if (row.kind === "dir") {
    toggleDirectory(row.path);
    return;
  }
  if (row.kind === "file") openFile(row.path);
}

function scrollTree(event: Event): void {
  scrollTop.value = (event.currentTarget as HTMLElement).scrollTop;
}

function revealRowIndex(index: number, focus = false): void {
  const top = index * LAZY_ROW_HEIGHT;
  const viewport = treeEl.value;
  if (!viewport) return;
  if (top < viewport.scrollTop) viewport.scrollTop = top;
  else if (top + LAZY_ROW_HEIGHT > viewport.scrollTop + viewport.clientHeight) {
    viewport.scrollTop = Math.max(0, top + LAZY_ROW_HEIGHT - viewport.clientHeight);
  }
  if (focus) {
    void nextTick(() => {
      treeEl.value
        ?.querySelector<HTMLElement>(`[data-index="${index}"]`)
        ?.focus({ preventScroll: true });
    });
  }
}

function focusRow(index: number): void {
  const row = rows.value[index];
  if (!row?.selectable) return;
  activeKey.value = row.key;
  scrollTop.value = treeEl.value?.scrollTop ?? scrollTop.value;
  revealRowIndex(index, true);
}

function stepRow(delta: number): void {
  if (!rows.value.length) return;
  const current = rows.value.findIndex((row) => row.selectable && row.key === focusableKey.value);
  if (current < 0) {
    const first = rows.value.findIndex((row) => row.selectable);
    if (first >= 0) focusRow(first);
    return;
  }
  let index = current + delta;
  while (index >= 0 && index < rows.value.length && !rows.value[index].selectable) {
    index += delta;
  }
  if (index >= 0 && index < rows.value.length) focusRow(index);
}

function focusBoundary(last: boolean): void {
  const indexes = rows.value.map((row, index) => (row.selectable ? index : -1)).filter((index) => index >= 0);
  if (!indexes.length) return;
  focusRow(last ? indexes[indexes.length - 1] : indexes[0]);
}

function onTreeKeydown(event: KeyboardEvent): void {
  const row = rows.value.find((item) => item.selectable && item.key === focusableKey.value);
  if (!row) return;
  if (event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey)) {
    event.preventDefault();
    const target = treeEl.value?.querySelector<HTMLElement>(
      `.deep-row[data-index="${rows.value.indexOf(row)}"]`,
    ) ?? null;
    const bounds = target?.getBoundingClientRect();
    openRowContextMenu(
      row,
      new MouseEvent("contextmenu", {
        clientX: bounds?.left ?? 0,
        clientY: bounds?.bottom ?? 0,
      }),
      target,
    );
    return;
  }
  if (event.key === "ArrowDown") {
    event.preventDefault();
    stepRow(1);
  } else if (event.key === "ArrowUp") {
    event.preventDefault();
    stepRow(-1);
  } else if (event.key === "Home") {
    event.preventDefault();
    focusBoundary(false);
  } else if (event.key === "End") {
    event.preventDefault();
    focusBoundary(true);
  } else if (event.key === "ArrowRight") {
    event.preventDefault();
    if (row.kind !== "dir") return;
    if (!isExpanded(row.path)) {
      toggleDirectory(row.path);
    } else {
      const childIndex = rows.value.findIndex(
        (item, index) => index > rows.value.indexOf(row) && item.selectable,
      );
      if (childIndex >= 0) focusRow(childIndex);
    }
  } else if (event.key === "ArrowLeft") {
    event.preventDefault();
    if (row.kind === "dir" && isExpanded(row.path)) {
      toggleDirectory(row.path);
      return;
    }
    if (!row.parentPath) return;
    const parentIndex = rows.value.findIndex(
      (item) => item.kind === "dir" && item.path === row.parentPath,
    );
    if (parentIndex >= 0) focusRow(parentIndex);
  } else if (event.key === "Enter" || event.key === " ") {
    event.preventDefault();
    activateRow(row);
  }
}

async function revealPath(path: string): Promise<void> {
  if (!path) return;
  const parts = path.split("/");
  if (parts.length < 2) return;
  const token = epoch;
  const next = new Set(expanded.value);
  let changed = false;
  for (let index = 1; index < parts.length; index += 1) {
    const directory = parts.slice(0, index).join("/");
    if (!next.has(directory)) {
      next.add(directory);
      changed = true;
      if (!directories.value[directory]) {
        await readDirectory(directory, false, token);
        if (token !== epoch) return;
      }
    }
  }
  if (changed) expanded.value = next;
  await nextTick();
  const index = rows.value.findIndex((row) => row.kind === "file" && row.path === path);
  if (index >= 0) {
    scrollTop.value = treeEl.value?.scrollTop ?? scrollTop.value;
    revealRowIndex(index);
  }
}

async function runPathSearch(): Promise<void> {
  const search = bridge.searchProjectPaths;
  const needle = trimmedQuery.value;
  const ticket = ++searchEpoch;
  if (!search || !needle) {
    hits.value = null;
    searching.value = false;
    searchError.value = null;
    return;
  }
  searching.value = true;
  searchError.value = null;
  try {
    const found = await search.call(bridge, needle, null, 80);
    if (ticket !== searchEpoch || needle !== trimmedQuery.value) return;
    hits.value = {
      entries: found.entries,
      scanned: found.scanned,
      truncated: found.truncated,
    };
  } catch (cause) {
    if (ticket === searchEpoch && needle === trimmedQuery.value) {
      searchError.value = errorMessage(cause);
      hits.value = { entries: [], scanned: 0, truncated: false };
    }
  } finally {
    if (ticket === searchEpoch) searching.value = false;
  }
}

function clearQuery(): void {
  query.value = "";
  notice.value = null;
  void nextTick(() => searchInput.value?.focus());
}

watch(query, () => {
  window.clearTimeout(searchTimer);
  contextMenu.value = null;
  searchEpoch += 1;
  hits.value = null;
  searchError.value = null;
  searching.value = false;
  if (!trimmedQuery.value || !bridge.searchProjectPaths) return;
  searching.value = true;
  searchTimer = window.setTimeout(() => void runPathSearch(), 110);
});

watch(
  () => [state.project?.root ?? null, state.tree] as const,
  ([root], previous) => {
    if (previous && root !== previous[0]) {
      query.value = "";
      activeKey.value = null;
    }
    refresh();
  },
  { immediate: true },
);

watch(
  () => state.selectedPath,
  (path) => {
    if (!path) return;
    activeKey.value = `file:${path}`;
    void revealPath(path);
  },
  { immediate: true },
);

onMounted(() => {
  const viewport = treeEl.value;
  if (viewport) viewportHeight.value = viewport.clientHeight || 520;
  if (viewport && typeof ResizeObserver !== "undefined") {
    resizeObserver = new ResizeObserver((entries) => {
      viewportHeight.value = Math.max(80, entries[0]?.contentRect.height ?? 520);
    });
    resizeObserver.observe(viewport);
  }
});

onBeforeUnmount(() => {
  epoch += 1;
  searchEpoch += 1;
  window.clearTimeout(searchTimer);
  resizeObserver?.disconnect();
});
</script>

<template>
  <div class="panel explorer-panel deep-explorer">
    <div class="explorer-toolbar">
      <div class="explorer-search">
        <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor"
          stroke-width="1.7" stroke-linecap="round" aria-hidden="true">
          <circle cx="10.5" cy="10.5" r="5.5" />
          <path d="m15 15 4 4" />
        </svg>
        <input ref="searchInput" v-model="query" type="search" placeholder="搜索文件…"
          aria-label="搜索全部文件" spellcheck="false" @keydown.esc="query = ''" />
        <button v-if="query" class="explorer-clear" type="button" title="清除搜索"
          aria-label="清除搜索" @click="clearQuery">
          <svg viewBox="0 0 24 24" width="11" height="11" fill="none" stroke="currentColor"
            stroke-width="2" stroke-linecap="round" aria-hidden="true">
            <path d="m6.5 6.5 11 11M17.5 6.5l-11 11" />
          </svg>
        </button>
      </div>
      <button v-if="sourceActions" class="explorer-new" title="新建源码文件" aria-label="新建源码文件"
        type="button" @click="sourceActions.create">
        <svg width="15" height="15" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6"
          stroke-linecap="round" aria-hidden="true"><path d="M10 3.5V16.5M3.5 10h13" /></svg>
      </button>
      <span class="explorer-count" :title="countTitle">{{ countLabel }}</span>
    </div>

    <div v-if="trimmedQuery" class="deep-search" role="listbox" aria-label="全部文件的搜索结果">
      <p v-if="searchError" class="deep-message is-error" role="alert">{{ searchError }}</p>
      <p v-else-if="searching && !hits" class="deep-message" role="status">正在按文件名查找…</p>
      <p v-else-if="hits && hits.entries.length === 0" class="deep-message">
        没有匹配“{{ trimmedQuery }}”的文件。
      </p>
      <button v-for="entry in hits?.entries ?? []" :key="entry.path" type="button" role="option"
        class="deep-search-hit" :class="{ 'is-selected': state.selectedPath === entry.path || state.theoryPath === entry.path }"
        :title="entry.path" @click="openFile(entry.path)">
        <span class="deep-search-name">{{ basename(entry.path) }}</span>
        <span class="deep-search-dir">{{ entry.path.slice(0, Math.max(0, entry.path.lastIndexOf("/"))) || "项目根目录" }}</span>
      </button>
      <div v-if="hits && hits.entries.length" class="deep-search-end">
        已检查 {{ hits.scanned }} 个文件{{ hits.truncated ? "后达到上限，结果可能不完整" : "" }}
      </div>
    </div>

    <div v-else-if="initializing && !directories['']" class="explorer-skeleton" role="status">
      <span class="sr-only">正在读取目录…</span>
      <span v-for="(width, index) in ['68%', '54%', '61%', '42%', '57%']" :key="index" aria-hidden="true"
        :style="{ width, marginLeft: `${(index % 3) * 9}px` }" />
    </div>
    <div v-else-if="failed" class="deep-message is-error" role="alert">
      <p>{{ failed }}</p>
      <button type="button" class="secondary-button" @click="refresh">重新读取</button>
    </div>
    <div v-else-if="!rows.length" class="deep-message" role="status">项目中还没有可显示的文件。</div>
    <div v-else ref="treeEl" class="explorer-tree deep-tree" role="tree" aria-label="项目文件"
      @scroll.passive="scrollTree" @keydown="onTreeKeydown">
      <div class="deep-tree-canvas" :style="{ height: `${canvasHeight}px` }">
        <div v-for="{ row, index } in visibleRows" :key="row.key" class="explorer-row deep-row"
          :class="{
            'is-directory': row.kind === 'dir',
            'is-open': row.kind === 'dir' && row.expanded,
            'is-selected': isSelected(row),
            'is-active': row.key === activeKey,
            'is-more': row.kind === 'more',
            'is-message': row.kind === 'empty' || row.kind === 'error',
            'is-error': row.kind === 'error',
          }" role="treeitem" :aria-level="row.depth + 1"
          :aria-expanded="row.kind === 'dir' ? row.expanded : undefined"
          :aria-selected="isSelected(row)"
          :tabindex="row.selectable && row.key === focusableKey ? 0 : -1"
          :title="row.kind === 'more' || row.kind === 'empty' || row.kind === 'error' ? row.name : row.path"
          :data-index="index" :data-path="row.path" :data-key="row.key"
          :style="{ transform: `translateY(${index * LAZY_ROW_HEIGHT + 4}px)`, paddingLeft: `${6 + row.depth * 14}px` }"
          @click="activateRow(row)" @focus="activeKey = row.key"
          @contextmenu="openRowContextMenu(row, $event, $event.currentTarget as HTMLElement)">
          <span v-if="row.depth" class="deep-guides" aria-hidden="true">
            <i v-for="level in row.depth" :key="level" :style="{ left: `${8 + (level - 1) * 14}px` }" />
          </span>
          <button v-if="row.kind === 'dir'" type="button" class="deep-twist"
            :aria-label="row.expanded ? `收起 ${row.path}` : `展开 ${row.path}`" :aria-expanded="row.expanded"
            tabindex="-1" @click.stop="toggleDirectory(row.path)">
            <svg class="explorer-chevron" :class="{ 'is-open': row.expanded }" viewBox="0 0 24 24" width="10"
              height="10" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"
              stroke-linejoin="round" aria-hidden="true"><path d="m9 6 6 6-6 6" /></svg>
          </button>
          <span v-else class="deep-spacer" aria-hidden="true" />
          <ExplorerIcon v-if="row.kind === 'dir'" category="folder" :expanded="row.expanded" />
          <ExplorerIcon v-else-if="row.kind === 'file'" :category="row.category" />
          <span v-if="row.kind === 'dir' || row.kind === 'file'" class="deep-name"
            :class="{ 'is-dir-name': row.kind === 'dir' }">{{ decodedName(row.name) }}</span>
          <span v-else class="deep-name is-message-name">{{ row.name }}</span>
          <span v-if="row.kind === 'dir' && row.loading" class="deep-pending" aria-label="正在读取" />
        </div>
      </div>
    </div>

    <SourceFolders v-if="bridge.chooseSourceFolder && state.project" :key="state.project.root" />
    <p class="explorer-foot deep-foot" :class="{ 'is-notice': notice || failed || searchError }"
      :title="footText" role="status">{{ footText }}</p>
    <ContextMenu v-if="contextMenu" :state="contextMenu" @close="contextMenu = null" />
  </div>
</template>

<style scoped>
.deep-explorer { min-width: 0; background: var(--canvas); display: flex; flex-direction: column; min-height: 0; }
.explorer-toolbar { flex: none; height: 44px; display: flex; align-items: center; gap: 7px; padding: 0 10px;
  border-bottom: 1px solid var(--line); background: var(--canvas); }
.explorer-new { display: grid; place-items: center; width: var(--control-default); height: var(--control-default);
  border: 0; background: transparent; color: var(--body); cursor: pointer; border-radius: var(--radius-control); padding: 0; }
.explorer-new:hover { background: var(--accent-soft); color: var(--pair-action, var(--accent)); }
.explorer-search { min-width: 0; flex: 1; height: 28px; display: flex; align-items: center; gap: 6px; padding: 0 8px;
  border: 1px solid var(--line-strong); border-radius: 6px; background: var(--shell); color: var(--muted);
  transition: background-color var(--duration-select) ease, border-color var(--duration-select) ease,
    box-shadow var(--duration-select) ease; }
.explorer-search:hover { background: var(--shell-strong); }
.explorer-search:focus-within { border-color: var(--accent); background: var(--shell-strong);
  box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 13%, transparent); }
.explorer-search input { min-width: 0; flex: 1; border: 0; outline: none; background: transparent; color: var(--body);
  font-size: var(--type-ui); }
.explorer-search input::placeholder { color: var(--muted); }
.explorer-search input::-webkit-search-cancel-button { display: none; }
.explorer-clear { width: 16px; height: 16px; display: grid; place-items: center; flex: none; padding: 0; border: 0;
  border-radius: 3px; background: transparent; color: var(--muted); }
.explorer-clear:hover { background: var(--shell-strong); color: var(--ink); }
.explorer-count { flex: none; min-width: 18px; color: var(--muted); font: var(--type-meta) var(--mono); text-align: right; }
.deep-search { flex: 1; min-height: 0; overflow: auto; padding: 5px 6px 12px; }
.deep-message { margin: 0; padding: 13px 9px; font-size: var(--type-meta); line-height: 1.6; color: var(--muted); }
.deep-message.is-error { color: var(--danger); }
.deep-search-hit { width: 100%; display: grid; gap: 1px; padding: 6px 8px; border: 0; border-radius: var(--radius-control);
  background: transparent; text-align: left; cursor: pointer; color: var(--body);
  transition: background-color var(--duration-select) ease, color var(--duration-select) ease; }
.deep-search-hit:hover, .deep-search-hit.is-selected { background: var(--accent-soft); }
.deep-search-hit:active { background: var(--shell-strong); }
.deep-search-hit.is-selected .deep-search-name { color: var(--accent-strong); }
.deep-search-name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--type-ui); font-weight: 550; }
.deep-search-dir { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font: var(--type-meta)/1.45 var(--mono); color: var(--muted); }
.deep-search-end { padding: 10px 8px 0; color: var(--muted); font: var(--type-meta)/1.5 var(--mono); }
.deep-tree { flex: 1; min-height: 0; overflow: auto; overscroll-behavior: contain; padding: 2px 6px; }
.deep-tree-canvas { position: relative; min-width: 100%; }
.deep-row { position: absolute; inset: 0 0 auto 0; width: 100%; height: 28px; display: flex; align-items: center; gap: 4px;
  padding-right: 8px; background: transparent; color: var(--body); font-size: var(--type-ui); line-height: 20px;
  text-align: left; cursor: pointer; user-select: none; white-space: nowrap; border-radius: var(--radius-control);
  transition: background-color var(--duration-select) ease, color var(--duration-select) ease,
    box-shadow var(--duration-select) ease; }
@media (hover:hover) and (pointer:fine) { .deep-row:hover { background: var(--shell); color: var(--ink); } }
.deep-row:active { background: var(--shell-strong); }
.deep-row:focus-visible { outline: 1px solid var(--accent-line); outline-offset: -1px; background: var(--shell); }
.deep-row.is-selected, .deep-row.is-active:not(.is-directory) { background: var(--rail-active, var(--accent-soft)); color: var(--accent-strong); box-shadow: inset 2px 0 0 var(--accent-strong); }
.deep-row.is-active.is-directory { background: var(--shell); color: var(--ink); }
.deep-row.is-active.is-directory .deep-name { font-weight: 550; }
.deep-row.is-selected:focus-visible, .deep-row.is-active:focus-visible { background: var(--rail-active, var(--accent-soft)); }
.deep-row.is-selected .deep-name { color: var(--accent-strong); font-weight: 500; }
.deep-guides { position: absolute; inset: 0; pointer-events: none; }
.deep-guides i { position: absolute; top: 0; bottom: 0; width: 1px; background: var(--line); opacity: .7; }
.deep-spacer { width: 15px; height: 22px; flex: none; }
.deep-twist { width: 15px; height: 22px; display: grid; place-items: center; flex: none; padding: 0; border: 0;
  background: transparent; color: var(--muted); cursor: pointer; border-radius: 4px;
  transition: transform var(--duration-tap) var(--ease-settle), background-color var(--duration-tap) ease,
    color var(--duration-tap) ease; }
@media (hover:hover) and (pointer:fine) { .deep-twist:hover { background: var(--shell-strong); color: var(--ink); } }
.deep-twist .explorer-chevron { transition: transform var(--duration-select, 155ms) var(--ease-settle, ease); }
.deep-twist .explorer-chevron.is-open { transform: rotate(90deg); }
.deep-name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; position: relative; z-index: 1;
  transition: color var(--duration-select) ease; }
.deep-name.is-dir-name { color: var(--ink); }
.deep-row.is-open .deep-name.is-dir-name { font-weight: 550; }
.deep-row.is-directory :deep(.explorer-icon) { position: relative; z-index: 1;
  transition: color var(--duration-select) ease, transform var(--duration-select) var(--ease-settle); }
.deep-row.is-directory :deep(.explorer-icon.is-folder) { color: #6f7f95; }
.deep-row.is-open :deep(.explorer-icon.is-folder) { color: var(--accent); }
.deep-row.is-directory:active :deep(.explorer-icon.is-folder) { transform: scale(0.92); }
.deep-row.is-message { padding-left: 28px !important; color: var(--muted); font-size: var(--type-meta); font-style: italic; cursor: default; }
.deep-row.is-message:hover { background: transparent; color: var(--muted); }
.deep-row.is-error { color: var(--danger); }
.deep-row.is-more { color: var(--accent); font-size: var(--type-meta); }
.deep-row.is-more:hover { background: var(--shell); color: var(--accent-strong); }
.deep-pending { width: 10px; height: 10px; margin-left: auto; border: 1.5px solid var(--line-strong); border-top-color: var(--accent);
  border-radius: 50%; flex: none; animation: deep-spin .65s linear infinite; }
.deep-foot { flex: none; height: 24px; margin: 0; padding: 0 9px; overflow: hidden; border-top: 1px solid var(--line);
  color: var(--muted); font: var(--type-meta)/24px var(--mono); white-space: nowrap; text-overflow: ellipsis;
  transition: color var(--duration-select) ease; }
.deep-foot.is-notice { color: var(--danger); }
.explorer-skeleton { padding: 10px 9px; flex: 1; min-height: 0; overflow: hidden; }
.explorer-skeleton > span:not(.sr-only) { display: block; height: 9px; margin-bottom: 11px; border-radius: 3px;
  background: linear-gradient(90deg, var(--shell) 0%, var(--shell-strong) 45%, var(--shell) 100%);
  background-size: 200% 100%; animation: deep-shimmer 1.2s ease-in-out infinite; }
.sr-only { position: absolute; width: 1px; height: 1px; margin: -1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; border: 0; }
@keyframes deep-shimmer { 0% { background-position: 100% 0; } 100% { background-position: -100% 0; } }
@keyframes deep-spin { to { transform: rotate(360deg); } }
@media (prefers-reduced-motion: reduce) {
  .deep-pending { animation: none; }
  .deep-twist .explorer-chevron { transition: none; }
}
</style>
