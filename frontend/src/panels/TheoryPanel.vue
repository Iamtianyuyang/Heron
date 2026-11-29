<script lang="ts">
const scrollMemory = new Map<string, number>();
</script>

<script setup lang="ts">
import {
  computed,
  inject,
  nextTick,
  onActivated,
  onBeforeUnmount,
  onDeactivated,
  ref,
  watch,
} from "vue";
import DocReader from "../components/DocReader.vue";
import { NavigationKey } from "../composables/useNavigation";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { errorMessage } from "../lib/errors";
import { basename } from "../lib/files";
import { monaco } from "../lib/monaco";
import type { TheoryLinksView, TheoryRegion } from "../lib/types";
import {
  codeAssociations,
  lineRangeLabel,
  renderDocument,
  type CodeAssociation,
  type DocLink,
} from "../lib/markdown";

const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const bridge = inject(BridgeKey)!;

const scrollEl = ref<HTMLDivElement | null>(null);
const reader = ref<InstanceType<typeof DocReader> | null>(null);
const tocOpen = ref(false);
const linkNotice = ref<string | null>(null);
const linksView = ref<TheoryLinksView | null>(null);
const linksError = ref<string | null>(null);

const currentRegions = computed(() => {
  const path = workspace.state.theoryPath;
  if (!path) {
    return [];
  }
  return (linksView.value?.file.regions ?? []).filter(
    (region) => region.theory.path === path && !region.muted,
  );
});

async function refreshLinks() {
  const load = bridge.loadTheoryLinks;
  if (!load) {
    linksView.value = null;
    return;
  }
  linksError.value = null;
  try {
    linksView.value = await load();
  } catch (cause) {
    linksError.value = errorMessage(cause);
    linksView.value = null;
  }
}

function regionLinks(region: TheoryRegion) {
  return (linksView.value?.file.links ?? []).filter(
    (link) =>
      link.regionId === region.id &&
      link.theory.path === region.theory.path &&
      !link.muted,
  );
}

function regionKindLabel(kind: TheoryRegion["kind"]): string {
  switch (kind) {
    case "assumption":
      return "假设";
    case "definition":
      return "定义";
    case "derivation":
      return "推导";
    case "objective":
      return "目标";
    case "algorithm":
      return "算法";
    case "experiment":
      return "实验";
    case "caveat":
      return "注意";
    default:
      return "区域";
  }
}

function regionTitle(region: TheoryRegion): string {
  const links = regionLinks(region);
  return links.length
    ? `${region.label}：${links.map((link) => link.code.path).join("、")}`
    : `${region.label}：尚未绑定代码`;
}

function openRegion(region: TheoryRegion) {
  if (!reader.value?.scrollToQuote(region.theory.start)) {
    linkNotice.value = `区域文字已变化，暂时无法定位：${region.label}`;
  }
}

watch(
  () => workspace.state.project?.root,
  () => void refreshLinks(),
  { immediate: true },
);

const knownPaths = computed(() =>
  (workspace.state.tree?.entries ?? [])
    .filter((entry) => entry.kind === "file")
    .map((entry) => entry.path),
);

const rendered = computed(() => {
  const path = workspace.state.theoryPath;
  const file = workspace.state.theoryFile;
  if (!path || !file || file.path !== path) {
    return null;
  }
  return renderDocument(file.content, path, knownPaths.value);
});

const tocHeadings = computed(() =>
  (rendered.value?.headings ?? []).filter(
    (heading) => heading.level >= 2 && heading.level <= 3,
  ),
);

const associations = computed(() =>
  codeAssociations(rendered.value?.links ?? []),
);

let currentKey: string | null = null;
let suppressSave = false;
let pendingRestore: number | null = null;
let pendingAnchor: string | null = null;
let pendingAnchorPath: string | null = null;
let pendingJump: {
  path: string;
  line: number;
  previousEditors: Set<unknown>;
} | null = null;
let restoreToken = 0;

function memoryKey(path: string): string {
  return `${workspace.state.project?.root ?? ""}::${path}`;
}

function saveScroll() {
  if (suppressSave || !currentKey || !scrollEl.value) {
    return;
  }
  scrollMemory.set(currentKey, scrollEl.value.scrollTop);
}

function scrollToAnchor(anchor: string): boolean {
  return reader.value?.scrollToAnchor(anchor) ?? false;
}

function jumpToHeading(id: string) {
  tocOpen.value = false;
  if (!scrollToAnchor(id)) {
    linkNotice.value = `未找到锚点：#${id}`;
  }
}

async function applyPendingScroll() {
  const token = ++restoreToken;
  await nextTick();
  await new Promise<void>((resolve) =>
    window.requestAnimationFrame(() => resolve()),
  );
  if (token !== restoreToken) {
    return;
  }
  const anchor = pendingAnchor;
  const target = pendingRestore;
  pendingAnchor = null;
  pendingAnchorPath = null;
  pendingRestore = null;
  if (anchor) {
    if (!scrollToAnchor(anchor)) {
      linkNotice.value = `未找到锚点：#${anchor}`;
    }
  } else if (scrollEl.value && target !== null) {
    scrollEl.value.scrollTop = target;
  }
  suppressSave = false;
}

function beginPathChange(nextPath: string | null) {
  const nextKey = nextPath ? memoryKey(nextPath) : null;
  if (nextKey === currentKey) {
    return;
  }
  saveScroll();
  currentKey = nextKey;
  suppressSave = true;
  if (pendingAnchorPath !== nextPath) {
    pendingAnchor = null;
    pendingAnchorPath = null;
  }
  if (!pendingAnchor && nextKey) {
    pendingRestore = scrollMemory.get(nextKey) ?? 0;
  } else if (!nextKey) {
    pendingRestore = null;
  }
  tocOpen.value = false;
  linkNotice.value = null;
}

function selectDoc(path: string, anchor: string | null = null) {
  if (path === workspace.state.theoryPath) {
    if (anchor) {
      jumpToHeading(anchor);
    }
    return;
  }
  saveScroll();
  pendingAnchor = anchor;
  pendingAnchorPath = anchor ? path : null;
  pendingRestore = null;
  workspace.selectTheory(path);
}

function revealInSource(
  line: number,
  previousEditors: Set<unknown>,
  expectedContent: string,
) {
  let attempts = 0;
  const tryReveal = () => {
    // SourceEditor has no target-line API; use Monaco's registry and scope it
    // to the source pane so the read-only diff viewer stays put. A same-file
    // reload keeps its editor; a different file waits for the new instance.
    const editor = monaco.editor.getEditors().find((candidate) => {
      if (!candidate.getDomNode()?.closest(".source-code")) {
        return false;
      }
      if (!previousEditors.has(candidate)) {
        return true;
      }
      const model = candidate.getModel();
      return Boolean(
        model &&
          model.getValueLength() === expectedContent.length &&
          model.getValue() === expectedContent,
      );
    });
    if (editor) {
      editor.revealLineInCenter(line);
      editor.setPosition({ lineNumber: line, column: 1 });
      editor.focus();
      return;
    }
    attempts += 1;
    if (attempts < 90) {
      window.requestAnimationFrame(tryReveal);
    }
  };
  tryReveal();
}

function openCode(path: string, line: number | null) {
  saveScroll();
  pendingJump =
    line === null
      ? null
      : {
          path,
          line,
          previousEditors: new Set(monaco.editor.getEditors()),
        };
  navigation.openCode(path);
  if (line !== null) {
    workspace.setActiveLine(line);
  }
}

function openAssociation(association: CodeAssociation) {
  if (association.missing) {
    linkNotice.value = `关联目标不存在：${association.path}`;
    return;
  }
  openCode(association.path, association.startLine);
}

function associationTitle(association: CodeAssociation): string {
  const range = lineRangeLabel(association);
  return range ? `${association.path} · ${range}` : association.path;
}

function handleNavigate(link: DocLink) {
  if (link.kind === "anchor") {
    if (!link.anchor || !scrollToAnchor(link.anchor)) {
      linkNotice.value = `未找到锚点：#${link.anchor ?? ""}`;
    }
    return;
  }
  if (link.kind === "external") {
    return;
  }
  if (!link.path) {
    linkNotice.value = "链接目标不存在。";
    return;
  }
  if (link.missing) {
    linkNotice.value = `未找到${link.kind === "doc" ? "文档" : "文件"}：${link.path}`;
    return;
  }
  if (link.kind === "doc") {
    selectDoc(link.path, link.anchor);
    return;
  }
  if (link.kind === "code" || link.kind === "project") {
    openCode(link.path, link.startLine);
    return;
  }
  linkNotice.value = `链接目标不可用：${link.href}`;
}

watch(
  () => workspace.state.theoryPath,
  (next) => beginPathChange(next),
  { immediate: true },
);

watch(
  () =>
    [
      workspace.state.theoryFile?.path ?? null,
      workspace.state.theoryFile?.content ?? "",
    ] as const,
  async ([filePath]) => {
    if (workspace.state.theoryPath && filePath === workspace.state.theoryPath) {
      await applyPendingScroll();
    } else if (!workspace.state.theoryLoading) {
      suppressSave = false;
    }
  },
  { immediate: true },
);

watch(
  () => workspace.state.file,
  async (file) => {
    if (!pendingJump || file?.path !== pendingJump.path) {
      return;
    }
    const jump = pendingJump;
    pendingJump = null;
    await nextTick();
    await new Promise<void>((resolve) =>
      window.requestAnimationFrame(() => resolve()),
    );
    revealInSource(jump.line, jump.previousEditors, file.content);
  },
);

onActivated(() => {
  if (!currentKey) {
    return;
  }
  suppressSave = true;
  pendingAnchor = null;
  pendingAnchorPath = null;
  pendingRestore = scrollMemory.get(currentKey) ?? 0;
  void applyPendingScroll();
});

onDeactivated(saveScroll);
onBeforeUnmount(saveScroll);
</script>

<template>
  <div
    class="panel theory-panel"
    @keydown.esc="tocOpen = false"
  >
    <div
      v-if="workspace.state.theoryPaths.length"
      class="file-tabs"
      role="tablist"
      aria-label="理论文档"
    >
      <button
        v-for="path in workspace.state.theoryPaths"
        :key="path"
        class="file-tab-main is-standalone"
        :class="{ 'is-active': path === workspace.state.theoryPath }"
        type="button"
        role="tab"
        :aria-selected="path === workspace.state.theoryPath"
        :title="path"
        @click="selectDoc(path)"
      >
        {{ basename(path) }}
      </button>
    </div>

    <div v-if="workspace.state.theoryPath" class="doc-header">
      <div class="source-path-row doc-path-row">
        <span class="source-path-text" :title="workspace.state.theoryPath">
          {{ workspace.state.theoryPath }}
        </span>
        <button
          v-if="tocHeadings.length"
          class="doc-tool"
          :class="{ 'is-active': tocOpen }"
          type="button"
          aria-haspopup="true"
          :aria-expanded="tocOpen"
          aria-controls="doc-toc"
          title="文档目录"
          @click="tocOpen = !tocOpen"
        >
          目录
          <span class="doc-tool-count">{{ tocHeadings.length }}</span>
        </button>
      </div>
      <div v-if="tocOpen" class="doc-toc-backdrop" @click="tocOpen = false" />
      <div
        v-show="tocOpen"
        id="doc-toc"
        class="doc-toc"
        aria-label="文档目录"
      >
        <button
          v-for="heading in tocHeadings"
          :key="heading.id"
          class="doc-toc-item"
          type="button"
          :style="{ paddingLeft: `${12 + (heading.level - 2) * 14}px` }"
          @click="jumpToHeading(heading.id)"
        >
          {{ heading.text }}
        </button>
      </div>
    </div>

    <div v-if="linkNotice" class="doc-link-notice" role="status">
      <span>{{ linkNotice }}</span>
      <button class="text-button" type="button" @click="linkNotice = null">
        关闭
      </button>
    </div>

    <div
      ref="scrollEl"
      class="theory-scroll"
      tabindex="0"
      aria-label="文档正文"
      @scroll.passive="saveScroll"
    >
      <p
        v-if="workspace.state.theoryPaths.length === 0"
        class="panel-empty-small"
      >
        theory/ 中没有 Markdown 文档。
      </p>
      <p
        v-else-if="workspace.state.theoryLoading"
        class="panel-loading"
      >
        正在读取理论文档…
      </p>
      <div
        v-else-if="workspace.state.theoryError"
        class="panel-error"
        role="alert"
      >
        <p>{{ workspace.state.theoryError }}</p>
        <button
          class="secondary-button"
          type="button"
          @click="
            workspace.state.theoryPath &&
              workspace.selectTheory(workspace.state.theoryPath)
          "
        >
          重新读取
        </button>
      </div>
      <DocReader
        v-else-if="rendered"
        ref="reader"
        :html="rendered.html"
        @navigate="handleNavigate"
      />
      <p v-else class="panel-empty-small">选择一个理论文档开始阅读。</p>
    </div>

    <footer
      v-if="rendered && (currentRegions.length || linksError)"
      class="doc-regions"
      aria-label="原理区域"
    >
      <span class="doc-associations-label">原理区域</span>
      <div v-if="currentRegions.length" class="doc-region-list">
        <button
          v-for="region in currentRegions"
          :key="region.id"
          class="doc-region"
          :class="{ 'is-draft': region.review === 'draft' }"
          type="button"
          :title="regionTitle(region)"
          @click="openRegion(region)"
        >
          <span class="doc-region-kind">{{ regionKindLabel(region.kind) }}</span>
          <span class="doc-region-label">{{ region.label }}</span>
          <span v-if="regionLinks(region).length" class="doc-region-count">
            {{ regionLinks(region).length }} 处代码
          </span>
          <span v-else class="doc-region-unbound">未绑定</span>
        </button>
      </div>
      <span v-if="linksError" class="inline-error">{{ linksError }}</span>
    </footer>

    <footer
      v-if="rendered"
      class="doc-associations"
      aria-label="理论到代码的关联"
    >
      <span class="doc-associations-label">关联代码</span>
      <div v-if="associations.length" class="doc-association-list">
        <button
          v-for="association in associations"
          :key="`${association.path}:${association.startLine}:${association.endLine}`"
          class="doc-association"
          :class="{ 'is-missing': association.missing }"
          type="button"
          :title="associationTitle(association)"
          @click="openAssociation(association)"
        >
          <span class="doc-association-path">{{ association.path }}</span>
          <span
            v-if="lineRangeLabel(association)"
            class="doc-association-lines"
          >
            {{ lineRangeLabel(association) }}
          </span>
          <span
            v-if="association.count > 1"
            class="doc-association-count"
          >
            ×{{ association.count }}
          </span>
          <span
            v-if="association.missing"
            class="doc-association-missing"
          >
            缺失
          </span>
        </button>
      </div>
      <template v-else>
        <span class="doc-association-empty">尚未建立关联</span>
        <span class="doc-association-hint">
          在文档中链接 code/ 文件后显示
        </span>
      </template>
    </footer>
  </div>
</template>

<style scoped>
.theory-panel {
  position: relative;
  container-type: inline-size;
}

.doc-header {
  position: relative;
  flex: none;
  z-index: 20;
}

.doc-path-row {
  background: var(--canvas);
}

.doc-tool {
  height: 22px;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  flex: none;
  padding: 0 8px;
  border: 1px solid var(--line);
  border-radius: 5px;
  background: var(--canvas);
  color: var(--muted);
  font-size: 10.5px;
}

.doc-tool:hover {
  border-color: var(--accent-line);
  color: var(--accent);
}

.doc-tool.is-active {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: var(--accent);
}

.doc-tool-count {
  color: var(--faint);
  font: 9.5px var(--mono);
}

.doc-toc-backdrop {
  position: fixed;
  inset: 0;
  z-index: 30;
  cursor: default;
}

.doc-toc {
  position: absolute;
  top: calc(100% + 4px);
  right: 8px;
  z-index: 31;
  width: min(320px, calc(100% - 16px));
  max-height: min(60vh, 420px);
  overflow: auto;
  padding: 6px;
  border: 1px solid var(--line);
  border-radius: 6px;
  background: var(--canvas);
  box-shadow: 0 10px 28px rgba(20, 32, 38, 0.14);
}

.doc-toc-item {
  display: block;
  width: 100%;
  padding: 6px 10px;
  overflow: hidden;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--body);
  font-size: 11.5px;
  line-height: 1.45;
  text-align: left;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.doc-toc-item:hover {
  background: var(--accent-soft);
  color: var(--accent);
}

.doc-link-notice {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 10px;
  border-bottom: 1px solid var(--line);
  background: var(--danger-soft);
  color: var(--danger);
  font-size: 11px;
  line-height: 1.5;
}

.doc-link-notice span {
  flex: 1;
  min-width: 0;
}

.theory-scroll {
  padding: 20px 24px 28px;
}

.theory-scroll :deep(.doc-markdown) {
  max-width: 800px;
  margin: 0 auto;
}

.theory-scroll :deep(.doc-state) {
  max-width: 800px;
  margin: 0 auto;
}

.doc-associations {
  flex: none;
  min-height: 32px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 5px 10px;
  overflow: hidden;
  border-top: 1px solid var(--line);
  background: var(--canvas);
}

.doc-regions {
  flex: none;
  min-height: 32px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 5px 10px;
  overflow: hidden;
  border-top: 1px solid var(--line);
  background: var(--shell);
}

.doc-region-list {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 6px;
  overflow-x: auto;
}

.doc-region {
  height: 23px;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  flex: none;
  padding: 0 7px;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--canvas);
  color: var(--body);
  font-size: 10.5px;
  white-space: nowrap;
}

.doc-region:hover {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: var(--accent);
}

.doc-region.is-draft {
  border-style: dashed;
}

.doc-region-kind {
  color: var(--muted);
  font: 9px var(--mono);
}

.doc-region-label {
  font-weight: 600;
}

.doc-region-count {
  color: var(--accent);
  font: 9.5px var(--mono);
}

.doc-region-unbound {
  color: var(--faint);
  font: 9.5px var(--mono);
}

.doc-associations-label {
  flex: none;
  color: var(--muted);
  font: 9.5px var(--mono);
  letter-spacing: 0.04em;
  text-transform: uppercase;
}

.doc-association-list {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 1px 0;
  overflow-x: auto;
}

.doc-association {
  height: 23px;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  flex: none;
  padding: 0 7px;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--shell);
  color: var(--body);
  font: 10.5px var(--mono);
  white-space: nowrap;
}

.doc-association:hover {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: var(--accent);
}

.doc-association.is-missing {
  border-color: var(--danger);
  background: var(--danger-soft);
  color: var(--danger);
}

.doc-association-path {
  max-width: 220px;
  overflow: hidden;
  text-overflow: ellipsis;
}

.doc-association-lines {
  color: var(--muted);
}

.doc-association.is-missing .doc-association-lines {
  color: var(--danger);
}

.doc-association-count {
  color: var(--faint);
  font-size: 9.5px;
}

.doc-association-missing {
  color: var(--danger);
  font-size: 9.5px;
}

.doc-association-empty {
  color: var(--muted);
  font-size: 11px;
  white-space: nowrap;
}

.doc-association-hint {
  min-width: 0;
  overflow: hidden;
  color: var(--faint);
  font-size: 9.5px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

@container (max-width: 560px) {
  .theory-scroll {
    padding: 16px 14px 24px;
  }

  .doc-associations-label {
    font-size: 9px;
  }

  .doc-association-path {
    max-width: 150px;
  }

  .doc-association-hint {
    display: none;
  }
}

@media (prefers-reduced-motion: no-preference) {
  .theory-scroll {
    scroll-behavior: smooth;
  }
}
</style>
