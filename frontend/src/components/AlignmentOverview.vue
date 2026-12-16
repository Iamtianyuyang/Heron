<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import ContextMenu, {
  type ContextMenuEntry,
  type ContextMenuState,
} from "./ContextMenu.vue";
import { buildAlignmentOverview } from "../lib/alignmentOverview";
import { reviewBuckets } from "../lib/reviewLinks";
import { regionTone } from "../lib/regionColors";
import type { TheoryLink, TheoryLinksFile } from "../lib/types";

const props = defineProps<{
  file: TheoryLinksFile;
  paths: string[];
  codePaths?: string[];
}>();
const emit = defineEmits<{
  close: [];
  select: [payload: { path: string; regionId: string | null }];
  "select-code": [payload: { path: string; line: number | null }];
  restore: [id: string];
  remove: [id: string];
  review: [payload: { path: string; linkId: string }];
  toggle: [id: string];
}>();

const overview = computed(() =>
  buildAlignmentOverview(props.file, props.paths, props.codePaths ?? []),
);
const hasContent = computed(
  () => overview.value.regions > 0 || overview.value.links > 0,
);
const tab = ref<"theory" | "code" | "review">("theory");
const CODE_LIMIT = 200;
const review = computed(() => reviewBuckets(props.file));
const pendingRemove = ref<string | null>(null);
const contextMenu = ref<ContextMenuState | null>(null);
const contextMenuLinkId = ref<string | null>(null);
const reviewRows = computed(() => [
  ...review.value.muted.map((link) => ({ link, kind: "muted" as const })),
  ...review.value.loose.map((link) => ({ link, kind: "loose" as const })),
]);

function quoteSnippet(text: string): string {
  return text.replace(/\s+/g, " ").trim().slice(0, 80);
}

const codeRows = computed(() => overview.value.code.slice(0, CODE_LIMIT));
const closeButton = ref<HTMLButtonElement | null>(null);

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    event.preventDefault();
    emit("close");
  }
}

function pick(path: string, regionId: string | null) {
  emit("select", { path, regionId });
}

function pickCode(path: string, line: number | null) {
  emit("select-code", { path, line });
}

function pointerAnchor(event: MouseEvent): { x: number; y: number } {
  return { x: event.clientX, y: event.clientY };
}

function elementAnchor(element: HTMLElement): { x: number; y: number } {
  const bounds = element.getBoundingClientRect();
  return { x: bounds.left, y: bounds.bottom };
}

function isContextMenuKey(event: KeyboardEvent): boolean {
  return event.key === "ContextMenu" || (event.shiftKey && event.key === "F10");
}

function reviewMenuItems(row: { link: TheoryLink; kind: "muted" | "loose" }): ContextMenuEntry[] {
  return [
    {
      id: `overview:${row.link.id}:code`,
      label: "打开代码",
      select: () => pickCode(row.link.code.path, row.link.code.start),
    },
    {
      id: `overview:${row.link.id}:review`,
      label: "打开复核",
      select: () => emit("review", {
        path: row.link.theory.path,
        linkId: row.link.id,
      }),
    },
    { kind: "separator", id: `overview:${row.link.id}:separator` },
    {
      id: `overview:${row.link.id}:toggle`,
      label: row.kind === "muted" ? "恢复提醒" : "忽略",
      select: () => emit("toggle", row.link.id),
    },
    {
      id: `overview:${row.link.id}:delete`,
      label: pendingRemove.value === row.link.id ? "确认删除" : "删除",
      danger: true,
      select: () => {
        if (pendingRemove.value === row.link.id) {
          emit("remove", row.link.id);
        } else {
          pendingRemove.value = row.link.id;
        }
      },
    },
  ];
}

function openReviewContextMenu(
  row: { link: TheoryLink; kind: "muted" | "loose" },
  anchor: { x: number; y: number },
  returnFocus: HTMLElement | null,
): void {
  contextMenuLinkId.value = row.link.id;
  contextMenu.value = {
    anchor,
    items: reviewMenuItems(row),
    returnFocus,
    ariaLabel: `${row.link.code.path} 的关联操作`,
  };
}

function onReviewContextMenu(
  row: { link: TheoryLink; kind: "muted" | "loose" },
  event: MouseEvent,
): void {
  if (event.target instanceof Element && event.target.closest("input, textarea, select, [contenteditable=true]")) {
    return;
  }
  event.preventDefault();
  event.stopPropagation();
  const element = event.currentTarget as HTMLElement;
  const focused = event.target instanceof Element
    ? event.target.closest<HTMLElement>("button")
    : null;
  openReviewContextMenu(
    row,
    pointerAnchor(event),
    focused ?? element.querySelector<HTMLElement>("button") ?? element,
  );
}

function onReviewRowKeydown(
  row: { link: TheoryLink; kind: "muted" | "loose" },
  event: KeyboardEvent,
): void {
  if (
    !isContextMenuKey(event) ||
    event.defaultPrevented ||
    (event.target instanceof Element && event.target.closest("input, textarea, select, [contenteditable=true]"))
  ) {
    return;
  }
  event.preventDefault();
  const element = event.currentTarget as HTMLElement;
  const focused = event.target instanceof Element
    ? event.target.closest<HTMLElement>("button")
    : null;
  openReviewContextMenu(row, elementAnchor(element), focused ?? element.querySelector<HTMLElement>("button") ?? element);
}

function closeContextMenu(): void {
  const linkId = contextMenuLinkId.value;
  contextMenu.value = null;
  contextMenuLinkId.value = null;
  void nextTick(() => {
    const row = [...document.querySelectorAll<HTMLElement>(".overview-review-item")]
      .find((element) => element.dataset.reviewLinkId === linkId);
    const target = row?.querySelector<HTMLElement>(".overview-review-row")
      ?? document.querySelector<HTMLElement>(".overview-tab[aria-selected='true']");
    target?.focus();
  });
}

watch(tab, () => {
  contextMenu.value = null;
  contextMenuLinkId.value = null;
});

onMounted(() => {
  window.addEventListener("keydown", onKeydown);
  closeButton.value?.focus();
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKeydown);
});
</script>

<template>
  <Teleport to="body">
    <div class="overview-backdrop" @mousedown.self="emit('close')">
      <section
        class="overview-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="overview-title"
      >
        <header class="overview-header">
          <div>
            <h2 id="overview-title">对齐总览</h2>
            <p class="overview-totals">
              {{ overview.docs.length }} 个文档 · {{ overview.regions }} 个区域 ·
              {{ overview.links }} 条关联
              <template v-if="overview.unbound">
                · {{ overview.unbound }} 个未绑定
              </template>
              <template v-if="overview.loose">
                · {{ overview.loose }} 条未归入区域
              </template>
            </p>
          </div>
          <button
            ref="closeButton"
            class="overview-close"
            type="button"
            aria-label="关闭对齐总览"
            @click="emit('close')"
          >
            ×
          </button>
        </header>
        <div class="overview-tabs" role="tablist" aria-label="总览视图">
          <button
            class="overview-tab"
            :class="{ 'is-active': tab === 'theory' }"
            type="button"
            role="tab"
            :aria-selected="tab === 'theory'"
            @click="tab = 'theory'"
          >
            原理
          </button>
          <button
            class="overview-tab"
            :class="{ 'is-active': tab === 'code' }"
            type="button"
            role="tab"
            :aria-selected="tab === 'code'"
            @click="tab = 'code'"
          >
            代码
            <span class="overview-tab-count">{{ overview.code.length }}</span>
          </button>
          <button
            v-if="reviewRows.length"
            class="overview-tab"
            :class="{ 'is-active': tab === 'review' }"
            type="button"
            role="tab"
            :aria-selected="tab === 'review'"
            @click="tab = 'review'"
          >
            复核
            <span class="overview-tab-count">{{ reviewRows.length }}</span>
          </button>
        </div>
        <div v-if="tab === 'theory'" class="overview-body">
          <p v-if="!hasContent" class="overview-empty">
            还没有分区和关联。先在理论文档中建立区域，再用 AI
            分区或全部找实现。
          </p>
          <div
            v-for="doc in overview.docs"
            :key="doc.path"
            class="overview-doc"
          >
            <button
              class="overview-doc-head"
              type="button"
              :title="`打开 ${doc.path}`"
              @click="pick(doc.path, null)"
            >
              <span class="overview-doc-path">{{ doc.path }}</span>
              <span class="overview-doc-count">
                {{ doc.regions.length }} 个区域 · {{ doc.links }} 条关联
                <template v-if="doc.loose">· {{ doc.loose }} 条脱离区域</template>
              </span>
            </button>
            <p v-if="!doc.regions.length" class="overview-doc-empty">
              尚无区域
            </p>
            <ul v-else class="overview-regions">
              <li v-for="region in doc.regions" :key="region.id">
                <button
                  class="overview-region"
                  type="button"
                  :aria-label="`打开区域：${region.label}`"
                  @click="pick(doc.path, region.id)"
                >
                  <span
                    class="doc-region-tone"
                    :class="`tone-${regionTone(region.id, region.color)}`"
                  />
                  <span class="overview-region-label">{{ region.label }}</span>
                  <span
                    class="overview-region-count"
                    :class="{ 'is-unbound': region.links === 0 }"
                  >
                    {{
                      region.links === 0 ? "未绑定" : `${region.links} 条关联`
                    }}
                    <template v-if="region.evidence">
                      · {{ region.evidence }} 个证据
                    </template>
                  </span>
                </button>
              </li>
            </ul>
          </div>
        </div>
        <div v-else-if="tab === 'code'" class="overview-body">
          <p class="overview-code-summary">
            {{ overview.code.length }} 个代码文件 · {{ overview.linkedCode }}
            个已关联 · {{ overview.unlinkedCode }} 个未关联
          </p>
          <p v-if="!overview.code.length" class="overview-empty">
            项目里还没有可统计的代码文件。
          </p>
          <ul v-else class="overview-regions overview-code-list">
            <li v-for="file in codeRows" :key="file.path">
              <button
                class="overview-region overview-code-row"
                type="button"
                :aria-label="`打开代码：${file.path}`"
                :title="`打开 ${file.path}`"
                @click="pickCode(file.path, file.firstLine)"
              >
                <span class="overview-doc-path">{{ file.path }}</span>
                <span
                  class="overview-region-count"
                  :class="{ 'is-unbound': file.links === 0 }"
                >
                  {{
                    file.links === 0
                      ? "未关联"
                      : `${file.links} 条关联 · ${file.regions} 个区域`
                  }}
                </span>
              </button>
            </li>
          </ul>
          <p
            v-if="overview.code.length > codeRows.length"
            class="overview-doc-empty"
          >
            仅显示前 {{ CODE_LIMIT }} 个文件，共 {{ overview.code.length }} 个。
          </p>
        </div>
        <div v-else class="overview-body">
          <p class="overview-code-summary">
            {{ review.muted.length }} 条已忽略 · {{ review.loose.length }} 条未归入区域
          </p>
          <p v-if="!reviewRows.length" class="overview-empty">
            没有需要复核的关联。
          </p>
          <ul v-else class="overview-regions overview-review-list">
            <li
              v-for="row in reviewRows"
              :key="row.link.id"
              class="overview-review-item"
              :data-review-link-id="row.link.id"
              @contextmenu="onReviewContextMenu(row, $event)"
              @keydown="onReviewRowKeydown(row, $event)"
            >
              <button
                class="overview-region overview-review-row"
                type="button"
                :title="row.link.theory.quote.text"
                @click="pick(row.link.theory.path, row.link.regionId)"
              >
                <span class="overview-review-text">
                  {{ quoteSnippet(row.link.theory.quote.text) }}
                </span>
                <span class="overview-review-meta">
                  {{ row.link.code.path }} L{{ row.link.code.start }}–L{{ row.link.code.end }}
                </span>
                <span
                  class="overview-region-count"
                  :class="{ 'is-unbound': row.kind === 'muted' }"
                >
                  {{ row.kind === "muted" ? "已忽略" : "未归入区域" }}
                </span>
              </button>
              <button
                v-if="row.kind === 'muted'"
                class="overview-review-action"
                type="button"
                title="恢复这条关联的提醒"
                @click="emit('restore', row.link.id)"
              >
                恢复
              </button>
              <button
                v-else
                class="overview-review-action is-danger"
                type="button"
                :title="
                  pendingRemove === row.link.id
                    ? '再次点击确认删除这条关联'
                    : '删除这条没有区域的关联'
                "
                @click="
                  pendingRemove === row.link.id
                    ? emit('remove', row.link.id)
                    : (pendingRemove = row.link.id)
                "
              >
                {{ pendingRemove === row.link.id ? "确认删除" : "删除" }}
              </button>
            </li>
          </ul>
        </div>
        <footer class="overview-footer">
          {{
            tab === "theory"
              ? "点击区域打开对应文档并定位到该段原文。"
              : tab === "code"
                ? "点击文件打开源码；有对应关系时跳到第一条关联所在行。"
                : "点击一条打开对应文档；已忽略的关联在文档复核抽屉里恢复。"
          }}
        </footer>
      </section>
    </div>
  </Teleport>
  <ContextMenu
    v-if="contextMenu"
    :state="contextMenu"
    @close="closeContextMenu"
  />
</template>

<style scoped>
.overview-backdrop {
  position: fixed;
  inset: 0;
  z-index: 58;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgb(20 32 38 / 45%);
}

.overview-dialog {
  display: flex;
  flex-direction: column;
  width: min(92vw, 720px);
  max-height: 86vh;
  border: 1px solid var(--line-strong);
  border-radius: 10px;
  background: var(--canvas);
  box-shadow: 0 18px 48px rgb(20 32 38 / 24%);
}

.overview-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 14px 16px 10px;
}

.overview-header h2 {
  margin: 0;
  color: var(--muted);
  font-size: var(--type-meta);
  font-weight: 600;
  letter-spacing: 0.02em;
}

.overview-totals {
  margin: 4px 0 0;
  color: var(--muted);
  font-size: var(--type-meta);
}

.overview-close {
  flex: none;
  width: 24px;
  height: 24px;
  border: none;
  border-radius: 4px;
  background: none;
  color: var(--muted);
  cursor: pointer;
  font-size: var(--type-prose);
  line-height: 1;
}

.overview-close:hover,
.overview-close:focus-visible {
  background: var(--shell);
  color: var(--ink, inherit);
}

.overview-tabs {
  display: flex;
  gap: 4px;
  padding: 0 12px 8px;
  border-bottom: 1px solid var(--line);
}

.overview-tab {
  padding: 4px 10px;
  border: none;
  border-radius: 6px;
  background: none;
  color: var(--muted);
  cursor: pointer;
  font-size: var(--type-meta);
}

.overview-tab.is-active {
  background: var(--shell);
  color: var(--ink, inherit);
  font-weight: 600;
}

.overview-tab-count {
  margin-left: 4px;
  color: var(--muted);
  font-weight: 400;
}

.overview-body {
  flex: 1;
  min-height: 0;
  padding: 8px 10px;
  overflow-y: auto;
}

.overview-empty {
  margin: 20px 8px;
  color: var(--muted);
  font-size: var(--type-meta);
  text-align: center;
}

.overview-code-summary {
  margin: 2px 6px 8px;
  color: var(--muted);
  font-size: var(--type-meta);
}

.overview-doc + .overview-doc {
  margin-top: 6px;
  border-top: 1px solid var(--line);
}

.overview-doc-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
  width: 100%;
  padding: 8px 6px;
  border: none;
  border-radius: 6px;
  background: none;
  cursor: pointer;
  text-align: left;
}

.overview-doc-head:hover,
.overview-doc-head:focus-visible {
  background: var(--shell);
}

.overview-doc-path {
  flex: 1;
  overflow: hidden;
  color: inherit;
  font-size: var(--type-ui);
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.overview-doc-count {
  flex: none;
  color: var(--muted);
  font-size: var(--type-meta);
}

.overview-doc-empty {
  margin: 0;
  padding: 0 6px 8px 22px;
  color: var(--muted);
  font-size: var(--type-meta);
}

.overview-regions {
  margin: 0 0 6px;
  padding: 0;
  list-style: none;
}

.overview-region {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 5px 6px 5px 22px;
  border: none;
  border-radius: 6px;
  background: none;
  cursor: pointer;
  text-align: left;
}

.overview-region:hover,
.overview-region:focus-visible {
  background: var(--shell);
}

.overview-review-item {
  display: flex;
  align-items: center;
  gap: 4px;
}

.overview-review-item .overview-review-row {
  flex: 1;
  min-width: 0;
}

.overview-review-action {
  flex: none;
  padding: 3px 6px;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--canvas);
  color: var(--muted);
  cursor: pointer;
  font-size: var(--type-meta);
}

.overview-review-action:hover,
.overview-review-action:focus-visible {
  border-color: var(--accent-line);
  color: var(--accent);
}

.overview-review-action.is-danger {
  color: var(--danger);
}

.overview-review-text {
  flex: 1;
  overflow: hidden;
  font-size: var(--type-meta);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.overview-review-meta {
  flex: none;
  color: var(--muted);
  font-size: var(--type-meta);
}

.overview-region-label {
  flex: 1;
  overflow: hidden;
  font-size: var(--type-meta);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.overview-region-count {
  flex: none;
  color: var(--muted);
  font-size: var(--type-meta);
}

.overview-region-count.is-unbound {
  color: var(--warn, #b26a00);
}

.overview-code-list {
  margin: 0;
}

.overview-code-row {
  padding-left: 6px;
}

.overview-code-row .overview-doc-path {
  font-size: var(--type-meta);
  font-weight: 500;
}

.overview-footer {
  padding: 8px 16px 10px;
  border-top: 1px solid var(--line);
  color: var(--muted);
  font-size: var(--type-meta);
}
</style>
