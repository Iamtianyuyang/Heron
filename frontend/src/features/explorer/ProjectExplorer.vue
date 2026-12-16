<script setup lang="ts">
import { computed, inject, nextTick, ref, watch } from "vue";
import { NavigationKey } from "../../composables/useNavigation";
import { SourceActionsKey } from "../../composables/sourceActions";
import { WorkspaceKey } from "../../composables/useWorkspace";
import ContextMenu, {
  type ContextMenuEntry,
  type ContextMenuState,
} from "../../components/ContextMenu.vue";
import { BridgeKey } from "../../lib/bridge";
import { errorMessage } from "../../lib/errors";
import { basename, extensionOf, isImagePath, isOpenablePath, isTextPath } from "../../lib/files";
import ExplorerIcon from "./ExplorerIcon.vue";
import SourceFolders from "../../components/SourceFolders.vue";
import {
  ancestorPaths,
  buildTree,
  firstChildIndex,
  firstSelectableIndex,
  lastSelectableIndex,
  parentIndex,
  retainExpanded,
  searchTree,
  stepSelectableIndex,
  treePaths,
  visibleRows,
  type ExplorerRow,
} from "./tree";

const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const bridge = inject(BridgeKey)!;
const state = workspace.state;

const query = ref("");
const sourceActions=inject(SourceActionsKey);
const expanded = ref<Set<string>>(new Set());
const activePath = ref<string | null>(null);
const notice = ref<string | null>(null);
const treeEl = ref<HTMLElement | null>(null);
const searchInput = ref<HTMLInputElement | null>(null);
const contextMenu = ref<ContextMenuState | null>(null);
let treeRoot: string | null = null;

const skeletonWidths = ["68%", "54%", "61%", "42%", "57%", "48%", "63%"];

const nodes = computed(() =>
  state.tree ? buildTree(state.tree.entries, isOpenablePath) : [],
);
const trimmedQuery = computed(() => query.value.trim());
const search = computed(() => searchTree(nodes.value, query.value));
const rows = computed(() =>
  visibleRows(
    search.value.tree,
    expanded.value,
    Boolean(trimmedQuery.value),
  ),
);
const paths = computed(() => treePaths(nodes.value));
const fileCount = computed(
  () =>
    state.tree?.entries.filter((entry) => entry.kind === "file").length ?? 0,
);
const activeIndex = computed(() =>
  rows.value.findIndex(
    (row) => row.selectable && row.path === activePath.value,
  ),
);
const activeRow = computed(() =>
  activeIndex.value >= 0 ? rows.value[activeIndex.value] : null,
);
const primaryPath = computed(() => {
  if (navigation.view.value === "docs") {
    return state.theoryPath;
  }
  if (navigation.view.value === "experiments") {
    return state.experimentPath;
  }
  return state.selectedPath;
});
const countLabel = computed(() => {
  if (!state.tree) {
    return "—";
  }
  return String(trimmedQuery.value ? search.value.matches : fileCount.value);
});
const countTitle = computed(() =>
  trimmedQuery.value
    ? `${search.value.matches} 个匹配的文件或目录`
    : `${fileCount.value} 个项目文件`,
);
const treeLabel = computed(() =>
  trimmedQuery.value
    ? `搜索“${trimmedQuery.value}”的项目文件结果`
    : "项目文件树",
);
const failure = computed(() => {
  const path = primaryPath.value;
  if (!path) {
    return null;
  }
  if (path === state.selectedPath && state.fileError) {
    return state.fileError;
  }
  if (path === state.theoryPath && state.theoryError) {
    return state.theoryError;
  }
  if (path === state.experimentPath && state.experimentError) {
    return state.experimentError;
  }
  return null;
});
const refreshing = computed(() => state.treeLoading || state.busy);
const footText = computed(() => {
  if (notice.value) {
    return notice.value;
  }
  if (failure.value) {
    return failure.value;
  }
  if (activeRow.value) {
    return activeRow.value.path;
  }
  if (state.tree?.truncated) {
    return "目录超出上限，已截断";
  }
  return "项目相对路径";
});

function isSelected(row: ExplorerRow): boolean {
  return row.kind === "file" && (primaryPath.value === row.path || row.path === state.theoryPath);
}

function toggleDirectory(path: string) {
  const next = new Set(expanded.value);
  if (next.has(path)) {
    next.delete(path);
  } else {
    next.add(path);
  }
  expanded.value = next;
}

function expandPath(path: string) {
  const next = new Set(expanded.value);
  for (const ancestor of ancestorPaths(path)) {
    next.add(ancestor);
  }
  next.add(path);
  expanded.value = next;
}

function escapeFilter(event: KeyboardEvent) {
  if (!query.value) return;
  event.preventDefault();
  clearSearch();
}

function clearSearch() {
  query.value = "";
  notice.value = null;
  searchInput.value?.focus();
}

function focusIndex(index: number) {
  const row = rows.value[index];
  if (!row?.selectable) {
    return;
  }
  activePath.value = row.path;
  void nextTick(() => {
    treeEl.value
      ?.querySelector<HTMLElement>(`[data-index="${index}"]`)
      ?.focus();
  });
}

function focusPath(path: string) {
  const index = rows.value.findIndex(
    (row) => row.selectable && row.path === path,
  );
  if (index >= 0) {
    focusIndex(index);
  }
}

function focusFirstRow() {
  const index = firstSelectableIndex(rows.value);
  if (index >= 0) {
    focusIndex(index);
  }
}

function openFile(path: string) {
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
  if (path.startsWith("theory/") && path.toLowerCase().endsWith(".md")) {
    navigation.openTheory(path);
  } else if (path.startsWith("experiments/")) {
    navigation.openExperiment(path);
  } else {
    navigation.openCode(path);
  }
}

function pointerAnchor(event: MouseEvent): { x: number; y: number } {
  return { x: event.clientX, y: event.clientY };
}

function elementAnchor(element: HTMLElement): { x: number; y: number } {
  const bounds = element.getBoundingClientRect();
  return { x: bounds.left, y: bounds.bottom };
}

async function copyProjectPath(path: string): Promise<void> {
  const copy = bridge.copyText;
  if (!copy) {
    notice.value = "当前环境不支持复制项目路径";
    return;
  }
  try {
    await copy(path);
    notice.value = `已复制项目路径：${path}`;
  } catch (cause) {
    notice.value = `复制失败：${errorMessage(cause)}`;
  }
}

function refreshProject(root: string | null): void {
  if (state.project?.root !== root) {
    return;
  }
  retry();
}

function setDirectoryExpanded(path: string, open: boolean): void {
  const next = new Set(expanded.value);
  if (open) {
    next.add(path);
  } else {
    next.delete(path);
  }
  expanded.value = next;
}

function openFileContextMenu(
  row: ExplorerRow,
  anchor: { x: number; y: number },
  returnFocus: HTMLElement | null,
): void {
  const path = row.path;
  const name = row.name;
  const canOpen = row.previewable || extensionOf(path) === "pdf";
  const canCopy = Boolean(bridge.copyText);
  const items: ContextMenuEntry[] = [
    {
      id: `open:${path}`,
      label: "打开",
      shortcut: "Enter",
      disabledReason: canOpen
        ? undefined
        : `${name} 不是可预览的文本文件`,
      select: () => openFile(path),
    },
    { kind: "separator", id: `separator:${path}:open` },
    {
      id: `copy-path:${path}`,
      label: "复制项目路径",
      disabledReason: canCopy ? undefined : "当前环境不支持复制项目路径",
      select: () => copyProjectPath(path),
    },
  ];
  contextMenu.value = {
    anchor,
    items,
    returnFocus,
    ariaLabel: `${name} 的操作`,
  };
}

function openDirectoryContextMenu(
  row: ExplorerRow,
  anchor: { x: number; y: number },
  returnFocus: HTMLElement | null,
): void {
  const path = row.path;
  const name = row.name;
  const wasExpanded = expanded.value.has(path);
  const searching = Boolean(trimmedQuery.value);
  const targetOpen = searching ? true : !wasExpanded;
  const root = state.project?.root ?? null;
  const refreshReason = refreshing.value ? "正在读取项目资源" : undefined;
  const items: ContextMenuEntry[] = [
    {
      id: `toggle:${path}`,
      label: searching ? "展开" : wasExpanded ? "收起" : "展开",
      shortcut: searching ? undefined : wasExpanded ? "←" : "→",
      select: () => {
        if (searching) {
          query.value = "";
          expandPath(path);
          focusPath(path);
          return;
        }
        setDirectoryExpanded(path, targetOpen);
      },
    },
    {
      id: `copy-path:${path}`,
      label: "复制路径",
      disabledReason: bridge.copyText
        ? undefined
        : "当前环境不支持复制项目路径",
      select: () => copyProjectPath(path),
    },
    { kind: "separator", id: `separator:${path}:refresh` },
    {
      id: `refresh:${path}`,
      label: "刷新",
      disabledReason: refreshReason,
      select: () => refreshProject(root),
    },
  ];
  contextMenu.value = {
    anchor,
    items,
    returnFocus,
    ariaLabel: `${name} 的操作`,
  };
}

function openRowContextMenu(
  row: ExplorerRow,
  anchor: { x: number; y: number },
  returnFocus: HTMLElement | null,
): void {
  activePath.value = row.path;
  returnFocus?.focus();
  if (row.kind === "dir") {
    openDirectoryContextMenu(row, anchor, returnFocus);
  } else {
    openFileContextMenu(row, anchor, returnFocus);
  }
}

function openBlankContextMenu(
  anchor: { x: number; y: number },
  returnFocus: HTMLElement | null,
): void {
  const root = state.project?.root ?? null;
  const loading = refreshing.value;
  const noResults = Boolean(trimmedQuery.value) && rows.value.length === 0;
  const failed = !state.tree && Boolean(state.error);
  const items: ContextMenuEntry[] = [];

  if (!loading) {
    if (noResults) {
      items.push(
        {
          id: "clear-search",
          label: "清除搜索",
          select: clearSearch,
        },
        { kind: "separator", id: "separator:blank:search" },
      );
    }
    items.push({
      id: "refresh-project",
      label: failed ? "重试" : "刷新",
      select: () => refreshProject(root),
    });
  } else {
    items.push({
      id: "refresh-project",
      label: "刷新",
      disabledReason: "正在读取项目资源",
      select: () => refreshProject(root),
    });
  }

  contextMenu.value = {
    anchor,
    items,
    returnFocus,
    ariaLabel: "项目资源操作",
  };
}

function onTreeContextMenu(event: MouseEvent): void {
  const target = event.target;
  const rowElement =
    target instanceof Element
      ? target.closest<HTMLElement>(".explorer-row")
      : null;
  if (rowElement) {
    const index = Number(rowElement.dataset.index);
    const row = rows.value[index];
    if (row?.selectable) {
      openRowContextMenu(row, pointerAnchor(event), rowElement);
      return;
    }
  }
  openBlankContextMenu(pointerAnchor(event), searchInput.value);
}

function onBlankContextMenu(event: MouseEvent): void {
  openBlankContextMenu(pointerAnchor(event), searchInput.value);
}

function isContextMenuKey(event: KeyboardEvent): boolean {
  return (
    event.key === "ContextMenu" ||
    (event.shiftKey && event.key === "F10")
  );
}

function activeRowElement(): HTMLElement | null {
  if (activeIndex.value < 0) {
    return null;
  }
  return (
    treeEl.value?.querySelector<HTMLElement>(
      `[data-index="${activeIndex.value}"]`,
    ) ?? null
  );
}

function isInteractivePanelTarget(target: EventTarget | null): boolean {
  return (
    target instanceof Element &&
    Boolean(
      target.closest(
        "button, a[href], input, textarea, select, [contenteditable=true], [role=button], [role=link]",
      ),
    )
  );
}

function onPanelKeydown(event: KeyboardEvent): void {
  if (!isContextMenuKey(event) || event.defaultPrevented) {
    return;
  }
  if (isInteractivePanelTarget(event.target)) {
    return;
  }
  event.preventDefault();
  const row = activeRow.value;
  const rowElement = activeRowElement();
  if (row && rowElement) {
    openRowContextMenu(row, elementAnchor(rowElement), rowElement);
    return;
  }
  const anchorElement =
    treeEl.value ??
    (event.currentTarget instanceof HTMLElement
      ? event.currentTarget
      : null);
  if (anchorElement) {
    openBlankContextMenu(elementAnchor(anchorElement), searchInput.value);
  }
}

function activateRow(row: ExplorerRow) {
  if (!row.selectable) {
    return;
  }
  activePath.value = row.path;
  notice.value = null;
  if (row.kind === "dir") {
    if (trimmedQuery.value) {
      query.value = "";
      expandPath(row.path);
      focusPath(row.path);
    } else {
      toggleDirectory(row.path);
    }
    return;
  }
  openFile(row.path);
}

function onTreeKeydown(event: KeyboardEvent) {
  if (isContextMenuKey(event)) {
    event.preventDefault();
    const row = activeRow.value;
    const rowElement = activeRowElement();
    if (row && rowElement) {
      openRowContextMenu(row, elementAnchor(rowElement), rowElement);
    } else if (treeEl.value) {
      openBlankContextMenu(elementAnchor(treeEl.value), searchInput.value);
    }
    return;
  }
  const index = activeIndex.value;
  const row = activeRow.value;
  if (index < 0 || !row) {
    return;
  }
  if (event.key === "ArrowDown") {
    event.preventDefault();
    focusIndex(stepSelectableIndex(rows.value, index, 1));
  } else if (event.key === "ArrowUp") {
    event.preventDefault();
    focusIndex(stepSelectableIndex(rows.value, index, -1));
  } else if (event.key === "Home") {
    event.preventDefault();
    focusIndex(firstSelectableIndex(rows.value));
  } else if (event.key === "End") {
    event.preventDefault();
    focusIndex(lastSelectableIndex(rows.value));
  } else if (event.key === "ArrowRight") {
    event.preventDefault();
    if (row.kind !== "dir" || trimmedQuery.value) {
      return;
    }
    if (!expanded.value.has(row.path)) {
      toggleDirectory(row.path);
    } else {
      focusIndex(firstChildIndex(rows.value, index));
    }
  } else if (event.key === "ArrowLeft") {
    event.preventDefault();
    if (
      row.kind === "dir" &&
      expanded.value.has(row.path) &&
      !trimmedQuery.value
    ) {
      toggleDirectory(row.path);
    } else {
      focusIndex(parentIndex(rows.value, index));
    }
  } else if (event.key === "Enter" || event.key === " ") {
    event.preventDefault();
    activateRow(row);
  }
}

function retry() {
  void workspace.refresh();
}

function closeContextMenu(): void {
  const menu = contextMenu.value;
  if (!menu) {
    return;
  }
  const active = document.activeElement;
  if (active instanceof HTMLElement && active.closest(".context-menu")) {
    const target = menu.returnFocus;
    if (target?.isConnected) {
      target.focus();
    }
  }
  contextMenu.value = null;
}

watch(
  () => [state.project?.root ?? null, state.tree, state.treeLoading] as const,
  ([root, tree, loading]) => {
    if (loading) {
      return;
    }
    if (root !== treeRoot) {
      treeRoot = root;
      query.value = "";
      notice.value = null;
      expanded.value = new Set();
      activePath.value = null;
    }
    if (!tree) {
      expanded.value = new Set();
      activePath.value = null;
      return;
    }
    const next = retainExpanded(expanded.value, nodes.value);
    if (state.theoryPath && paths.value.has(state.theoryPath)) {
      for (const ancestor of ancestorPaths(state.theoryPath)) next.add(ancestor);
    }
    if (primaryPath.value && paths.value.has(primaryPath.value)) {
      for (const ancestor of ancestorPaths(primaryPath.value)) {
        next.add(ancestor);
      }
    }
    expanded.value = next;
    if (!activePath.value || !paths.value.has(activePath.value)) {
      activePath.value =
        primaryPath.value && paths.value.has(primaryPath.value)
          ? primaryPath.value
          : (rows.value.find((row) => row.selectable)?.path ?? null);
    }
  },
  { immediate: true },
);

watch(() => state.theoryPath, (path) => {
  if (path) expanded.value = new Set([...expanded.value, ...ancestorPaths(path)]);
});

watch(primaryPath, (path) => {
  if (!path || !paths.value.has(path)) {
    return;
  }
  const next = new Set(expanded.value);
  for (const ancestor of ancestorPaths(path)) {
    next.add(ancestor);
  }
  expanded.value = next;
  activePath.value = path;
});

watch(rows, (next) => {
  if (
    !next.some(
      (row) => row.selectable && row.path === activePath.value,
    )
  ) {
    activePath.value = next.find((row) => row.selectable)?.path ?? null;
  }
});

watch(trimmedQuery, () => {
  notice.value = null;
});

watch(
  () => [state.project?.root ?? null, state.tree] as const,
  () => {
    closeContextMenu();
  },
);
</script>

<template>
  <div class="panel explorer-panel" @keydown="onPanelKeydown">
    <div class="explorer-toolbar">
      <div class="explorer-search">
        <svg
          viewBox="0 0 24 24"
          width="13"
          height="13"
          fill="none"
          stroke="currentColor"
          stroke-width="1.7"
          stroke-linecap="round"
          aria-hidden="true"
        >
          <circle cx="10.5" cy="10.5" r="5.5" />
          <path d="m15 15 4 4" />
        </svg>
        <input
          ref="searchInput"
          v-model="query"
          type="search"
          placeholder="筛选文件名…"
          aria-label="筛选文件名"
          spellcheck="false"
          @keydown.down.prevent="focusFirstRow"
          @keydown.esc="escapeFilter"
        />
        <button
          v-if="query"
          class="explorer-clear"
          type="button"
          title="清除搜索"
          aria-label="清除搜索"
          @click="clearSearch"
        >
          <svg
            viewBox="0 0 24 24"
            width="11"
            height="11"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            aria-hidden="true"
          >
            <path d="m6.5 6.5 11 11M17.5 6.5l-11 11" />
          </svg>
        </button>
      </div>
      <button v-if="sourceActions" class="explorer-new" title="新建源码文件" aria-label="新建源码文件" type="button" @click="sourceActions.create">
        <svg width="15" height="15" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true">
          <path d="M10 3.5V16.5M3.5 10h13"/>
        </svg>
      </button>
      <span class="explorer-count" :title="countTitle">{{ countLabel }}</span>
      <span
        v-if="state.tree?.truncated"
        class="explorer-truncated"
        title="目录超过 4000 项或 8 层深度，仅显示已读取部分"
      >
        截断
      </span>
    </div>

    <div
      v-if="state.treeLoading && !state.tree"
      class="explorer-skeleton"
      role="status"
      @contextmenu.prevent="onBlankContextMenu"
    >
      <span class="sr-only">正在读取项目资源…</span>
      <span
        v-for="(width, index) in skeletonWidths"
        :key="index"
        aria-hidden="true"
        :style="{ width, marginLeft: `${(index % 3) * 12}px` }"
      />
    </div>

    <div
      v-else-if="!state.tree && state.error"
      class="explorer-message is-error"
      role="alert"
      @contextmenu.prevent="onBlankContextMenu"
    >
      <p>{{ state.error }}</p>
      <button class="secondary-button" type="button" @click="retry">
        重新读取
      </button>
    </div>

    <p
      v-else-if="!state.tree"
      class="explorer-message"
      @contextmenu.prevent="onBlankContextMenu"
    >
      项目资源尚未加载。
    </p>

    <p
      v-else-if="nodes.length === 0"
      class="explorer-message"
      @contextmenu.prevent="onBlankContextMenu"
    >
      项目中没有可显示的文件或目录。
    </p>

    <p
      v-else-if="trimmedQuery && rows.length === 0"
      class="explorer-message"
      role="status"
      @contextmenu.prevent="onBlankContextMenu"
    >
      没有匹配“{{ trimmedQuery }}”的文件或目录。
    </p>

    <div
      v-else
      ref="treeEl"
      class="explorer-tree"
      role="tree"
      aria-multiselectable="true"
      :aria-label="treeLabel"
      :aria-busy="state.treeLoading"
      @keydown="onTreeKeydown"
      @contextmenu.prevent="onTreeContextMenu"
    >
      <template v-for="(row, index) in rows" :key="row.key">
        <div
          v-if="row.kind === 'empty'"
          class="explorer-empty-row"
          :style="{ paddingLeft: `${8 + row.depth * 13}px` }"
          role="none"
        >
          空目录
        </div>
        <div
          v-else
          class="explorer-row"
          :class="{
            'is-directory': row.kind === 'dir',
            'is-selected': isSelected(row),
            'is-binary': row.kind === 'file' && !row.previewable,
          }"
          role="treeitem"
          :aria-level="row.depth + 1"
          :aria-expanded="row.kind === 'dir' ? row.expanded : undefined"
          :aria-selected="isSelected(row)"
          :tabindex="row.path === activePath && row.selectable ? 0 : -1"
          :title="row.path"
          :data-index="index"
          :data-path="row.path"
          :style="{ paddingLeft: `${6 + row.depth * 13}px` }"
          @click="activateRow(row)"
          @focus="activePath = row.path"
        >
          <span class="explorer-twist">
            <svg
              v-if="row.kind === 'dir'"
              class="explorer-chevron"
              :class="{ 'is-open': row.expanded }"
              viewBox="0 0 24 24"
              width="10"
              height="10"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path d="m9 6 6 6-6 6" />
            </svg>
          </span>
          <ExplorerIcon
            :category="row.category"
            :expanded="row.kind === 'dir' ? row.expanded : undefined"
          />
          <span class="explorer-name">{{ row.name }}</span>
        </div>
      </template>
    </div>

    <SourceFolders v-if="bridge.chooseSourceFolder && state.project" :key="state.project.root" />
    <p
      class="explorer-foot"
      :class="{ 'is-notice': notice || failure }"
      :title="notice ?? failure ?? activeRow?.path ?? ''"
      role="status"
    >
      {{ footText }}
    </p>
  </div>

  <ContextMenu
    v-if="contextMenu"
    :state="contextMenu"
    @close="contextMenu = null"
  />
</template>

<style scoped>
.explorer-panel {
  min-width: 0;
}

.explorer-toolbar {
  flex: none;
  height: 46px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 12px;
  border-bottom: 1px solid var(--line);
  background: var(--canvas);
}

.explorer-new {
  display:grid; place-items:center; width:var(--control-default); height:var(--control-default);
  border:0; background:transparent; color:var(--body); cursor:pointer; border-radius:var(--radius-control); padding:0;
}
.explorer-new:hover { background:var(--accent-soft); color:var(--pair-action); }

.explorer-search {
  min-width: 0;
  flex: 1;
  height: 28px;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0 8px;
  border: 1px solid var(--line-strong);
  border-radius: 6px;
  background: var(--shell);
  color: var(--muted);
}

.explorer-search:hover {
  background: var(--shell-strong);
}

.explorer-search:focus-within {
  border-color: var(--accent);
  background: var(--shell-strong);
}

.explorer-search input {
  min-width: 0;
  flex: 1;
  border: 0;
  outline: none;
  background: transparent;
  color: var(--body);
  font-size: var(--type-ui);
}

.explorer-search input::placeholder {
  color: var(--muted);
}

.explorer-search input::-webkit-search-cancel-button {
  display: none;
}

.explorer-clear {
  width: 16px;
  height: 16px;
  display: grid;
  place-items: center;
  flex: none;
  padding: 0;
  border: 0;
  border-radius: 3px;
  background: transparent;
  color: var(--muted);
}

.explorer-clear:hover {
  background: var(--shell-strong);
  color: var(--ink);
}

.explorer-count {
  flex: none;
  min-width: 14px;
  color: var(--muted);
  font: var(--type-meta) var(--mono);
  text-align: right;
}

.explorer-truncated {
  flex: none;
  padding: 1px 4px;
  border: 1px solid var(--line);
  border-radius: 3px;
  color: var(--muted);
  font-size: var(--type-meta);
  white-space: nowrap;
}

.explorer-tree {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 6px 0 10px;
}

.explorer-row {
  width: 100%;
  height: 28px;
  display: flex;
  align-items: center;
  gap: 6px;
  padding-right: 10px;
  background: transparent;
  color: var(--body);
  font-size: var(--type-ui);
  text-align: left;
  cursor: pointer;
  user-select: none;
}

.explorer-row.is-directory {
  color: var(--ink);
  font-weight: 500;
}

.explorer-row:hover {
  background: var(--shell);
  color: var(--ink);
}

.explorer-row.is-selected {
  background: var(--accent-soft);
  color: var(--accent);
  box-shadow: inset 2px 0 0 var(--accent);
}

.explorer-row.is-selected .explorer-icon,
.explorer-row.is-selected .explorer-twist {
  color: var(--accent);
}

.explorer-row.is-binary {
  color: var(--muted);
}

.explorer-row:focus-visible {
  outline: 1px solid var(--accent-line);
  outline-offset: -1px;
  background: var(--shell);
}

.explorer-row.is-selected:focus-visible {
  background: var(--accent-soft);
}

.explorer-twist {
  width: 10px;
  height: 10px;
  display: grid;
  place-items: center;
  flex: none;
  color: var(--muted);
}

.explorer-chevron {
  transition: transform var(--motion-hover, 160ms) var(--ease-out, ease);
}

.explorer-chevron.is-open {
  transform: rotate(90deg);
}

.explorer-name {
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.explorer-empty-row {
  height: 22px;
  display: flex;
  align-items: center;
  color: var(--faint);
  font-size: var(--type-meta);
  font-style: italic;
}

.explorer-message {
  flex: 1;
  margin: 0;
  padding: 16px 12px;
  color: var(--muted);
  font-size: var(--type-meta);
  line-height: 1.65;
}

.explorer-message.is-error {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 9px;
}

.explorer-message.is-error p {
  margin: 0;
  color: var(--danger);
}

.explorer-foot {
  flex: none;
  height: 24px;
  margin: 0;
  padding: 0 9px;
  overflow: hidden;
  border-top: 1px solid var(--line);
  color: #5f666f;
  font: var(--type-meta) var(--mono);
  line-height: 24px;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.explorer-foot.is-notice {
  color: var(--danger);
}

.explorer-skeleton {
  flex: 1;
  min-height: 0;
  padding: 10px 9px;
  overflow: hidden;
}

.explorer-skeleton > span:not(.sr-only) {
  display: block;
  height: 9px;
  margin-bottom: 11px;
  border-radius: 3px;
  background: linear-gradient(
    90deg,
    var(--shell) 0%,
    var(--shell-strong) 45%,
    var(--shell) 100%
  );
  background-size: 200% 100%;
  animation: explorer-shimmer 1.4s ease-in-out infinite;
}

@keyframes explorer-shimmer {
  0% {
    background-position: 100% 0;
  }
  100% {
    background-position: -100% 0;
  }
}

.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  margin: -1px;
  padding: 0;
  overflow: hidden;
  clip: rect(0 0 0 0);
  white-space: nowrap;
  border: 0;
}
</style>
