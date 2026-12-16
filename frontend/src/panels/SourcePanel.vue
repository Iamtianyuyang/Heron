<script setup lang="ts">
import type { Bounds } from "../lib/blockDrawing";
import type { EditorPosition } from "../composables/useReadingHistory";
type BoxAnchor = Pick<CodeAnchor, "startColumn" | "endColumn">;
import { vRevealTab } from "../lib/revealTab";
import {
  computed,
  defineAsyncComponent,
  inject,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
} from "vue";
import { BridgeKey } from "../lib/bridge";
import { WorkspaceKey } from "../composables/useWorkspace";
import { NavigationKey, type CodeJump } from "../composables/useNavigation";
import { useSourceDrafts } from "../composables/useSourceDrafts";
import {
  DEFAULT_SPLIT_RATIO,
  MIN_CODE_WIDTH,
  MIN_SPLIT_WIDTH,
  MIN_THEORY_WIDTH,
  SPLIT_HANDLE_WIDTH,
  clampSplitRatio,
  resolveEditorLayout,
} from "../lib/editorLayout";
import { readEditorView, writeEditorView } from "../lib/editorSession";
import { regionTone } from "../lib/regionColors";
import { resolveCodeRange } from "../lib/codeAnchors";
import type { LineAnchor } from "../lib/connectorGeometry";
import type { CodeRangeAnchor } from "../lib/regionFrames";
import { regionsOnLine, type LineRegion } from "../lib/codeLineRegions";
import type { CodeAnchor, CodeSelection, TheoryLinksView } from "../lib/types";
import { basename, imageMime, languageLabel, sourceLabels } from "../lib/files";
import { displaySource, folderFrom } from "../lib/sourceFolders";
import ReferenceStatus from "../components/ReferenceStatus.vue";
import TheoryPanel from "./TheoryPanel.vue";
import SourceStart from "../components/SourceStart.vue";
import CodeContextMenu from "../components/CodeContextMenu.vue";
import ContextMenu, {
  type ContextMenuEntry,
  type ContextMenuState,
} from "../components/ContextMenu.vue";

const SourceEditor = defineAsyncComponent(
  () => import("../components/SourceEditor.vue"),
);

const props = withDefaults(defineProps<{
  embedded?: boolean;
  revealTarget?: Pick<CodeAnchor, "path" | "start" | "startColumn"> | null;
}>(), {
  embedded: false,
});
const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey, null);
const pendingJump = computed(() => {
  const target = navigation?.codeJump?.value;
  const { file, fileLoading, selectedPath } = workspace.state;
  return target && !fileLoading && target.path === selectedPath && target.path === file?.path ? target : null;
});
function finishJump(target: CodeJump) {
  if (navigation?.codeJump?.value === target) navigation.consumeCodeJump();
}
const bridge = inject(BridgeKey)!;
const { editable, dirty, drafts, messages, pending, discardPath, change, save, discard } = useSourceDrafts(workspace, bridge,()=>linksView.value?.file);
const emit = defineEmits<{ scroll: []; editorReady: [] }>();
const projectRoot = workspace.state.project?.root ?? "";
const storedView = readEditorView(projectRoot);

const wrapKey = `heron.wrap-lines:${projectRoot}`;
const wrapLines = ref(true);
try { wrapLines.value = window.localStorage.getItem(wrapKey) !== "off"; } catch { /* session only */ }
watch(wrapLines, enabled => {
  try { window.localStorage.setItem(wrapKey, enabled ? "on" : "off"); } catch { /* session only */ }
});
const splitRequested = ref(storedView?.split ?? false);
const ratio = ref(storedView?.ratio ?? DEFAULT_SPLIT_RATIO);
const narrowView = ref<"code" | "theory">("code");
const dragging = ref(false);
const bodyEl = ref<HTMLDivElement | null>(null);
const codeContextMenu = ref<{ open: (position: { x: number; y: number }) => void } | null>(null);
const headMenu = ref<ContextMenuState | null>(null);
const headMore = ref<HTMLButtonElement | null>(null);
const bodyWidth = ref(0);
const editorRef = ref<{
  relayout: () => void;
  getLineAnchor: (line: number) => LineAnchor | null;
  getRangeAnchor: (start: number, end: number, code?: BoxAnchor) => CodeRangeAnchor | null;
  selectionForBox: (box: Bounds, precise?: boolean) => CodeSelection | null;
  wordAtPoint: (x:number, y:number) => CodeSelection | null;
  primarySelection: () => CodeSelection | null;
  readingPosition: () => EditorPosition | undefined;
  restoreReadingPosition: (state: EditorPosition) => boolean;
} | null>(null);
// The first lazy editor may mount after the file and link are already
// current. A short implementation has no scroll event to refresh its frame.
watch(editorRef, editor => {
  if (editor) emit("editorReady");
}, { flush: "post" });
const linksView = ref<TheoryLinksView | null>(null);
let resizeObserver: ResizeObserver | null = null;

const hasTheory = computed(() => workspace.state.theoryPaths.length > 0);
const splitActive = computed(
  () => splitRequested.value && hasTheory.value && Boolean(workspace.state.selectedPath),
);
const mode = computed(() => resolveEditorLayout(splitActive.value, bodyWidth.value));
const activeRatio = computed(() => clampSplitRatio(ratio.value, bodyWidth.value));
const splitPercent = computed(() => Math.round(activeRatio.value * 100));
const splitMinPercent = computed(() =>
  Math.round(clampSplitRatio(0, bodyWidth.value) * 100),
);
const splitMaxPercent = computed(() =>
  Math.round(clampSplitRatio(1, bodyWidth.value) * 100),
);

const splitStyle = computed(() => {
  if (mode.value !== "split") {
    return undefined;
  }
  const percent = (activeRatio.value * 100).toFixed(2);
  return {
    gridTemplateColumns: `minmax(${MIN_CODE_WIDTH}px, ${percent}%) ${SPLIT_HANDLE_WIDTH}px minmax(${MIN_THEORY_WIDTH}px, 1fr)`,
  };
});

const splitTitle = computed(() => {
  if (!hasTheory.value) {
    return "theory/ 中没有可并排阅读的 Markdown 文档";
  }
  if (splitRequested.value && mode.value === "narrow") {
    return `当前内容宽度不足以并排阅读（至少 ${MIN_SPLIT_WIDTH}px），已改为标签切换；收起左侧或 Agent 面板后可并排。`;
  }
  return splitRequested.value ? "关闭分栏" : "与数学原理分栏阅读";
});

const codeLabel = computed(() =>
  workspace.state.selectedPath ? basename(workspace.state.selectedPath) : "当前源码",
);
const theoryLabel = computed(() =>
  workspace.state.theoryPath ? basename(workspace.state.theoryPath) : "理论文档",
);

const sourceName = (path: string) => displaySource(path,workspace.state.sourceFolders);
const tabLabels = computed(() => sourceLabels(workspace.state.openPaths.map(sourceName)));
function tabLabel(path: string) {
  return tabLabels.value.get(sourceName(path)) ?? basename(path);
}

const selectionLabel = computed(() => {
  const selection = workspace.state.codeSelection;
  if (!selection || !selection.text.trim()) {
    return "";
  }
  return `已选 ${selection.endLine - selection.startLine + 1} 行`;
});

const codeMarks = computed(() => {
  const path = workspace.state.file?.path;
  const content = workspace.state.file?.content;
  const view = linksView.value;
  if (!path || !view) {
    return [];
  }
  const regions = new Map(
    view.file.regions.map((region) => [region.id, region]),
  );
  return view.file.links
    .filter((link) => !link.muted && link.code.path === path && !(link.regionId && regions.get(link.regionId)?.muted))
    .flatMap((link) => {
      const located = content === undefined ? null : resolveCodeRange(content, link.code);
      if (!located || located.status === "stale") return [];
      const region = link.regionId ? regions.get(link.regionId) : undefined;
      if (props.embedded && region && region.theory.path !== workspace.state.theoryPath) return [];
      const tone = regionTone(region?.id ?? link.regionId ?? link.id, region?.color ?? null);
      return [{
        id: link.id,
        path: link.code.path,
        start: located.start,
        end: located.end,
        tone,
        region: region
          ? { id: region.id, label: region.label, path: region.theory.path, tone }
          : null,
      }];
    });
});

const lineRegions = computed(() => regionsOnLine(codeMarks.value, workspace.state.activeLine));

function focusRegion(region: LineRegion) {
  window.dispatchEvent(
    new CustomEvent("heron-focus-region", {
      detail: { path: region.path, regionId: region.id },
    }),
  );
}

let linksGeneration = 0;
watch(() => workspace.state.project?.root, () => {
  linksGeneration++;
  linksView.value = null;
  void loadCodeLinks();
}, { flush: "sync" });

async function loadCodeLinks() {
  const load = bridge.loadTheoryLinks;
  if (!load) {
    return;
  }
  const request = ++linksGeneration;
  const root = workspace.state.project?.root;
  try {
    const view = await load();
    if (request === linksGeneration && root === workspace.state.project?.root) linksView.value = view;
  } catch {
    if (request === linksGeneration && root === workspace.state.project?.root) linksView.value = null;
  }
}

const selectionTitle = computed(() => {
  const selection = workspace.state.codeSelection;
  if (!selection || !selection.text.trim()) {
    return "";
  }
  return `${selection.path} · L${selection.startLine}–L${selection.endLine} · ${selection.text.length} 字符`;
});

const narrowTitle = computed(
  () =>
    `并排阅读需要至少 ${MIN_SPLIT_WIDTH}px 的内容宽度；当前 ${Math.round(bodyWidth.value)}px。收起左侧或 Agent 面板后可恢复分栏。`,
);

const copyContextGeneration = ref(0);
watch(
  () => [
    workspace.state.project?.root,
    workspace.state.selectedPath,
    workspace.state.file,
    workspace.state.fileLoading,
    workspace.state.treeLoading,
  ] as const,
  () => { copyContextGeneration.value++; },
  { flush: "sync" },
);

function getPrimarySelection(): CodeSelection | null {
  return editorRef.value?.primarySelection() ?? null;
}

function getCopyContextGeneration(): number {
  return copyContextGeneration.value;
}

function getCopyContextIdentity(): readonly [string | undefined, string | null] {
  return [workspace.state.project?.root, workspace.state.selectedPath];
}

function canCopyLocation(path: string, root: string): boolean {
  const state = workspace.state;
  return state.project?.root === root && state.selectedPath === path &&
    state.file?.path === path && !state.fileLoading && !state.treeLoading;
}

function retry() {
  if (workspace.state.selectedPath) {
    workspace.selectCode(workspace.state.selectedPath);
  }
}

function persistView() {
  writeEditorView(projectRoot, {
    split: splitRequested.value,
    ratio: ratio.value,
  });
}

function toggleSplit() {
  if (!hasTheory.value) {
    return;
  }
  splitRequested.value = !splitRequested.value;
  persistView();
}

function openHeadMenu() {
  const button = headMore.value;
  const path = workspace.state.selectedPath;
  if (!button || !path) {
    return;
  }
  const rect = button.getBoundingClientRect();
  const items: ContextMenuEntry[] = [
    {
      id: "source:readonly",
      label: editable.value ? "保存文件" : "只读文件",
      title: "Ctrl+S",
      disabledReason: !editable.value ? "项目元数据或只读文件" : dirty.value ? undefined : "没有未保存的修改",
      select: save,
    },
    {
      id: "source:language",
      label: languageLabel(path),
      disabledReason: "当前文件语言",
    },
    {
      id: "source:line",
      label: `第 ${workspace.state.activeLine} 行`,
      disabledReason: "当前光标位置",
    },
  ];
  if (selectionLabel.value) {
    items.push({
      id: "source:selection",
      label: selectionTitle.value,
      disabledReason: "当前选区",
    });
  }
  if (codeMarks.value.length) {
    items.push({
      id: "source:associations",
      label: `关联代码 ${codeMarks.value.length} 段`,
      disabledReason: "当前文件中的原理关联",
    });
  }
  if (lineRegions.value.length) {
    items.push({ kind: "separator", id: "source:regions-separator" });
    for (const region of lineRegions.value.slice(0, 5)) {
      items.push({
        id: `source:region:${region.id}`,
        label: `定位原文：${region.label}`,
        select: () => focusRegion(region),
      });
    }
  }
  items.push(
    { kind: "separator", id: "source:actions-separator" },
    {
      id: "source:copy-path",
      label: "复制文件路径",
      select: async () => {
        await bridge.copyText?.(path);
      },
    },
  );
  if (!props.embedded) {
    items.push({
      id: "source:split",
      label: splitRequested.value ? "关闭分栏" : "与数学原理分栏",
      title: splitTitle.value,
      disabledReason: hasTheory.value ? undefined : splitTitle.value,
      select: toggleSplit,
    });
  }
  headMenu.value = {
    anchor: { x: Math.max(8, rect.right - 220), y: rect.bottom + 4 },
    items,
    returnFocus: button,
    ariaLabel: "文件信息与操作",
  };
}

function showNarrow(view: "code" | "theory") {
  narrowView.value = view;
  if (view === "code") {
    void nextTick(() => editorRef.value?.relayout());
  }
}

function startDrag(event: PointerEvent) {
  dragging.value = true;
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
}

function onDrag(event: PointerEvent) {
  if (!dragging.value || !bodyEl.value) {
    return;
  }
  const rect = bodyEl.value.getBoundingClientRect();
  if (rect.width <= 0) {
    return;
  }
  ratio.value = clampSplitRatio(
    (event.clientX - rect.left) / rect.width,
    rect.width,
  );
}

function endDrag() {
  if (!dragging.value) {
    return;
  }
  dragging.value = false;
  persistView();
}

function nudge(delta: number) {
  ratio.value = clampSplitRatio(ratio.value + delta, bodyWidth.value);
  persistView();
}

function resetRatio() {
  ratio.value = DEFAULT_SPLIT_RATIO;
  persistView();
}

function getLineAnchor(line: number): LineAnchor | null {
  return editorRef.value?.getLineAnchor(line) ?? null;
}

function getRangeAnchor(start: number, end: number, code?: BoxAnchor): CodeRangeAnchor | null {
  return editorRef.value?.getRangeAnchor(start, end, code) ?? null;
}

defineExpose({
  getLineAnchor,
  getRangeAnchor,
  selectionForBox: (box: Bounds, precise?: boolean) => editorRef.value?.selectionForBox(box, precise) ?? null,
  wordAtPoint: (x:number, y:number) => editorRef.value?.wordAtPoint(x, y) ?? null,
  readingPosition: () => editorRef.value?.readingPosition?.(),
  restoreReadingPosition: (state: EditorPosition) => editorRef.value?.restoreReadingPosition?.(state),
  draftText: (path: string) => drafts.get(path)?.text,
  relayout: () => editorRef.value?.relayout(),
});

watch(mode, () => {
  void nextTick(() => editorRef.value?.relayout());
});

onMounted(() => {
  void loadCodeLinks();
  window.addEventListener("heron-links-changed", loadCodeLinks);
  if (!bodyEl.value) {
    return;
  }
  bodyWidth.value = bodyEl.value.getBoundingClientRect().width;
  resizeObserver = new ResizeObserver((entries) => {
    bodyWidth.value = entries[0]?.contentRect.width ?? 0;
  });
  resizeObserver.observe(bodyEl.value);
});

onBeforeUnmount(() => {
  linksGeneration++;
  window.removeEventListener("heron-links-changed", loadCodeLinks);
  resizeObserver?.disconnect();
  resizeObserver = null;
});
</script>

<template>
  <div class="panel source-panel">
    <div v-if="workspace.state.selectedPath" class="source-path-row panel-head">
      <div
        v-if="workspace.state.openPaths.length > 1"
        v-reveal-tab="workspace.state.selectedPath + ':' + workspace.state.openPaths.length"
        class="file-tabs"
        role="tablist"
        aria-label="打开的源码文件"
      >
        <div
          v-for="path in workspace.state.openPaths"
          :key="path"
          class="file-tab"
          :class="{ 'is-active': path === workspace.state.selectedPath }"
        >
          <button
            class="file-tab-main"
            type="button"
            role="tab"
            :aria-selected="path === workspace.state.selectedPath"
            :title="sourceName(path)"
            @click="workspace.selectCode(path)"
          >
            {{ drafts.has(path) ? "● " : "" }}{{ tabLabel(path) }}
          </button>
          <button
            class="file-tab-close"
            type="button"
            :aria-label="`关闭 ${sourceName(path)}`"
            title="关闭"
            @click="workspace.closeCode(path)"
          >
            <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
              <path d="m6.5 6.5 11 11M17.5 6.5l-11 11" />
            </svg>
          </button>
        </div>
      </div>
      <span class="source-path-text" :class="{ 'sr-only': workspace.state.openPaths.length > 1 }" :title="sourceName(workspace.state.selectedPath)">
        {{ sourceName(workspace.state.selectedPath) }}
      </span>
      <ReferenceStatus v-if="folderFrom(workspace.state.selectedPath)" :key="workspace.state.selectedPath" :path="workspace.state.selectedPath" />
      <template v-else-if="editable">
        <button v-if="dirty" class="doc-tool draft-reset" type="button" :disabled="pending.has(workspace.state.selectedPath)"
          title="放弃本地草稿，重新载入磁盘版本" @click="discard">
          {{ discardPath === workspace.state.selectedPath ? "确认放弃" : "还原" }}
        </button>
        <button class="doc-tool save-source" type="button" title="保存到项目文件 (Ctrl+S)"
          :disabled="!dirty || pending.has(workspace.state.selectedPath)" @click="save">
          {{ pending.has(workspace.state.selectedPath) ? "保存中…" : dirty ? "保存" : messages.get(workspace.state.selectedPath) === "已保存" ? "已保存" : "可编辑" }}
        </button>
      </template>
      <button type="button" class="doc-tool source-wrap" :aria-pressed="wrapLines" aria-label="自动换行"
        :title="wrapLines ? '关闭自动换行，横向浏览长行' : '自动换行'" @click="wrapLines = !wrapLines">
        <svg width="16" height="16" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M2 4h16M2 9h12a3 3 0 0 1 0 6h-4m2.5-2.5L10 15l2.5 2.5M2 15h4" />
        </svg>
      </button>
      <button
        v-if="!props.embedded"
        class="split-toggle panel-action"
        :class="{ 'is-active': splitRequested }"
        type="button"
        :aria-pressed="splitRequested"
        :disabled="!hasTheory"
        :title="splitTitle"
        @click="toggleSplit"
      >
        分栏
      </button>
      <button
        ref="headMore"
        class="doc-tool panel-more"
        type="button"
        title="文件信息与操作"
        aria-haspopup="menu"
        :aria-expanded="Boolean(headMenu)"
        @click="openHeadMenu"
      >
        <span class="panel-more-label">更多</span>
      </button>
    </div>

    <div v-if="dirty && workspace.state.selectedPath && messages.get(workspace.state.selectedPath)" class="source-notice" role="status">
      {{ messages.get(workspace.state.selectedPath) }}
    </div>
    <div
      v-if="!props.embedded && mode === 'narrow'"
      class="source-narrow-bar"
    >
      <div
        class="source-narrow-tabs"
        role="tablist"
        aria-label="源码与数学原理切换"
      >
        <button
          class="source-narrow-tab"
          :class="{ 'is-active': narrowView === 'code' }"
          type="button"
          role="tab"
          :aria-selected="narrowView === 'code'"
          @click="showNarrow('code')"
        >
          源码
        </button>
        <button
          class="source-narrow-tab"
          :class="{ 'is-active': narrowView === 'theory' }"
          type="button"
          role="tab"
          :aria-selected="narrowView === 'theory'"
          @click="showNarrow('theory')"
        >
          数学原理
        </button>
      </div>
      <span class="source-narrow-note" :title="narrowTitle">
        宽度不足，已用标签切换，避免挤压公式
      </span>
    </div>

    <div
      ref="bodyEl"
      class="source-body"
      :class="{ 'is-split': !props.embedded && mode === 'split', 'is-narrow': !props.embedded && mode === 'narrow' }"
      :style="props.embedded ? undefined : splitStyle"
    >
      <div
        class="source-code"
        v-show="props.embedded || mode !== 'narrow' || narrowView === 'code'"
      >
        <SourceStart v-if="!workspace.state.selectedPath && props.embedded && bridge?.mode==='tauri'"/>
        <p v-else-if="!workspace.state.selectedPath" class="panel-empty-small">
          从左侧项目导航选择一个文件开始阅读。
        </p>
        <template v-else>
          <div
            v-if="workspace.state.fileBinary?.path === workspace.state.selectedPath"
            class="source-image-frame"
          >
            <img
              :src="`data:${imageMime(workspace.state.selectedPath)};base64,${workspace.state.fileBinary.base64}`"
              :alt="basename(workspace.state.selectedPath)"
            />
            <div v-if="workspace.state.fileLoading" class="source-loading-pill" role="status">
              正在读取 {{ basename(workspace.state.selectedPath) }}…
            </div>
          </div>
          <div v-else-if="workspace.state.file" class="source-editor-frame">
            <CodeContextMenu ref="codeContextMenu" :links="linksView" />
            <Suspense>
              <SourceEditor
                :key="workspace.state.project?.root"
                ref="editorRef"
                :path="workspace.state.file.path"
                :content="workspace.state.file.content"
                :editable="editable"
                @change="change"
                @save="save"
                :open-paths="workspace.state.openPaths"
                :project-root="workspace.state.project?.root ?? ''"
                :can-copy-location="canCopyLocation"
                :copy-context-generation="getCopyContextGeneration"
                :copy-context-identity="getCopyContextIdentity"
                :primary-selection="getPrimarySelection"
                :marks="codeMarks"
                :wrap-lines="wrapLines"
                :reveal-target="props.revealTarget"
                :jump="pendingJump"
                @jumped="finishJump"
                @line="workspace.setActiveLine"
                @contextmenu="codeContextMenu?.open($event)"
                @selection="workspace.setCodeSelection"
                @scroll="emit('scroll')"
              />
              <template #fallback>
                <p class="panel-loading">正在加载代码视图…</p>
              </template>
            </Suspense>
            <div
              v-if="workspace.state.fileLoading"
              class="source-loading-pill"
              role="status"
            >
              正在读取 {{ basename(workspace.state.selectedPath) }}…
            </div>
          </div>
          <p v-else-if="workspace.state.fileLoading" class="panel-loading">
            正在读取 {{ basename(workspace.state.selectedPath) }}…
          </p>
          <div v-else-if="workspace.state.fileError" class="panel-error" role="alert">
            <p><strong>无法读取 {{ basename(workspace.state.selectedPath) }}</strong></p>
            <p>{{ workspace.state.fileError }}</p>
            <p class="source-error-hint">
        请确认文件存在且有读取权限；文本文件上限为 16 MiB，支持 UTF-8、UTF-16 与常见旧编码。
            </p>
            <button class="secondary-button" type="button" @click="retry">重新读取</button>
          </div>
          <p v-else class="panel-empty-small">此文件没有可显示的内容。</p>
        </template>
      </div>

      <template v-if="!props.embedded && mode === 'split'">
        <div
          class="split-handle"
          :class="{ 'is-active': dragging }"
          role="separator"
          aria-orientation="vertical"
          aria-label="调整源码与数学原理宽度"
          :aria-valuemin="splitMinPercent"
          :aria-valuemax="splitMaxPercent"
          :aria-valuenow="splitPercent"
          :aria-valuetext="`源码 ${splitPercent}%，数学原理 ${100 - splitPercent}%`"
          tabindex="0"
          title="拖动调整宽度；双击恢复默认比例"
          @pointerdown="startDrag"
          @pointermove="onDrag"
          @pointerup="endDrag"
          @pointercancel="endDrag"
          @dblclick="resetRatio"
          @keydown.left.prevent="nudge(-0.04)"
          @keydown.right.prevent="nudge(0.04)"
        />
      </template>

      <div
        v-if="!props.embedded && mode !== 'code'"
        v-show="mode === 'split' || narrowView === 'theory'"
        class="source-theory"
      >
        <div
          class="theory-map-note"
          :title="`Heron 不会根据源码自动推断数学原理；${theoryLabel} 由你手动打开。`"
        >
          <span class="theory-map-badge">未建立理论映射</span>
          <span class="theory-map-copy">
            手动打开 {{ theoryLabel }}，与 {{ codeLabel }} 没有已保存的对应关系。
          </span>
        </div>
        <TheoryPanel />
      </div>
    </div>
    <ContextMenu v-if="headMenu" :state="headMenu" @close="headMenu = null" />
  </div>
</template>

<style scoped>
.source-notice { background: #fff7e6; color: #785421; font-size: var(--type-meta); padding: 8px 14px; }
.save-source:not(:disabled) { background: var(--accent); color: white; }
.save-source:disabled { opacity: 1; color: var(--muted); }
.draft-reset { color: var(--muted); }
.source-panel {
  container-type: inline-size;
}

.source-chip {
  flex: none;
  height: 22px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 0 7px;
  border: 1px solid transparent;
  border-radius: 5px;
  background: var(--shell);
  color: var(--muted);
  font-size: var(--type-meta);
  white-space: nowrap;
}

.source-chip.is-readonly {
  background: var(--shell);
  color: var(--body);
}

.source-chip.is-selection {
  background: var(--accent-soft);
  color: var(--accent);
}

.source-chip.is-region {
  border-color: var(--line);
  background: var(--canvas);
  color: var(--body);
  cursor: pointer;
}

.source-chip.is-region:hover,
.source-chip.is-region:focus-visible {
  border-color: var(--accent-line);
  background: var(--accent-soft);
}

.source-chip.is-region .doc-region-tone {
  width: 7px;
  height: 7px;
}

.source-editor-frame {
  position: relative;
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
}

.source-image-frame {
  position: relative;
  flex: 1;
  min-width: 0;
  min-height: 0;
  overflow: auto;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: var(--space-4);
  background: var(--canvas);
}

.source-image-frame img {
  max-width: 100%;
  max-height: 100%;
  object-fit: contain;
  image-rendering: auto;
}

.source-loading-pill {
  position: absolute;
  top: 10px;
  right: 14px;
  z-index: 6;
  padding: 3px 8px;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--canvas);
  color: var(--muted);
  font-size: var(--type-meta);
  pointer-events: none;
}

.source-error-hint {
  color: var(--muted);
  font-size: var(--type-meta);
}

.source-body.is-narrow {
  flex-direction: column;
  overflow: hidden;
}

.source-body.is-narrow .source-code,
.source-body.is-narrow .source-theory {
  flex: 1;
  min-height: 0;
}

.source-narrow-bar {
  flex: none;
  height: 30px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 10px;
  border-bottom: 1px solid var(--line);
  background: var(--shell);
}

.source-narrow-tabs {
  flex: none;
  display: flex;
  align-items: stretch;
  gap: 2px;
}

.source-narrow-tab {
  height: 22px;
  padding: 0 10px;
  border: 1px solid transparent;
  border-radius: 4px;
  background: transparent;
  color: var(--muted);
  font-size: var(--type-meta);
}

.source-narrow-tab:hover {
  color: var(--ink);
}

.source-narrow-tab.is-active {
  border-color: var(--accent-line);
  background: var(--canvas);
  color: var(--accent);
}

.source-narrow-note {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  color: var(--faint);
  font-size: var(--type-meta);
  text-align: right;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.source-theory {
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  background: var(--canvas);
}

.source-theory :deep(.panel) {
  flex: 1;
  min-height: 0;
}

.theory-map-note {
  flex: none;
  display: flex;
  align-items: baseline;
  gap: 7px;
  padding: 5px 10px;
  overflow: hidden;
  border-bottom: 1px solid var(--line);
  background: var(--shell);
  color: var(--muted);
  font-size: var(--type-meta);
  line-height: 1.45;
}

.theory-map-badge {
  flex: none;
  padding: 1px 5px;
  border: 1px solid var(--accent-line);
  border-radius: 3px;
  background: var(--accent-soft);
  color: var(--accent);
  font-size: var(--type-meta);
  font-weight: 600;
  white-space: nowrap;
}

.theory-map-copy {
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.source-theory :deep(.theory-scroll) {
  overflow: auto;
}

.source-theory :deep(.math-block) {
  max-width: 100%;
  overflow-x: auto;
  overflow-y: hidden;
}

@container (max-width: 640px) {
  .source-chip.is-soft {
    display: none;
  }
}
</style>
