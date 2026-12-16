<script setup lang="ts">
import { computed, inject, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import { startPreference } from "../lib/readingPreferences";
import { readSuggestion, type Suggestion } from "../lib/researchResume";
import { basename, sourceLabels } from "../lib/files";
import { displaySource, folderFrom } from "../lib/sourceFolders";
import { useLibraryChanges } from "../composables/useLibraryChanges";
import { usePaperTitles } from "../composables/usePaperTitles";
import type { CodeBlock, TheoryRegion } from "../lib/types";
import type { ReadingPair } from "./PairNavigator.vue";
import { regionTone } from "../lib/regionColors";
import { readReadingPin, type ReadingPin } from "../lib/theorySession";
import { storeReadingPosition } from "../lib/researchPins";
import { useResizableSections } from "../composables/useResizableSections";

const props = defineProps<{
  cards: { region: TheoryRegion; page?: number; depth: number; pairs: ReadingPair[] }[];
  sources: string[];
  loose?: CodeBlock[];
  activeBlock?: string;
  current?: string | null;
  currentLink?: string;
  pinVersion?: number;
  outline?: {
    page:number;
    count:number;
    sections:{title:string; page:number|null; current:boolean; depth:number}[];
  };
}>();
const emit = defineEmits<{ document: [path: string]; trace: [link: string]; card: [id: string, link?: string, resume?: boolean]; source: [path: string]; block: [block: CodeBlock]; files: []; visit: [target: {page:number}|{section:number}] }>();
const { state } = inject(WorkspaceKey)!;
const paperTitles=usePaperTitles(state);
const {count:sharedChanges,error:shareIssue,compare:compareShared}=useLibraryChanges();
const cardList = ref<HTMLElement>();
const docsBody = ref<HTMLElement>();
const looseBody = ref<HTMLElement>();
const sourcesBody = ref<HTMLElement>();
const sections = useResizableSections("heron.nav.sections");
const sectionActive = sections.active;
function startSectionResize(
  id: string,
  event: PointerEvent,
  body: HTMLElement | undefined,
  options: { min?: number } = {},
) {
  sections.start(id, event, body, options);
}
function sectionResizeKeydown(
  id: string,
  event: KeyboardEvent,
  body: HTMLElement | undefined,
  options: { min?: number } = {},
) {
  if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
  event.preventDefault();
  const step = event.shiftKey ? 40 : 12;
  sections.nudge(id, event.key === "ArrowDown" ? step : -step, body, options);
}
const cardGroup = ref<HTMLDetailsElement>();
const filterButton = ref<HTMLButtonElement>();
const filterField = ref<HTMLInputElement>();
const manualOutline = ref<boolean>();
const outlineOpen = computed({
  get: () => manualOutline.value ?? false,
  set: value => { manualOutline.value = value; },
});
const outlineList=ref<HTMLElement>();
const pageGroup=ref(0);
const pagesPerGroup = 25;
const fullIndex = ref(false);
const showGrid = computed(() => fullIndex.value || !props.outline?.sections.length);
const nearby = computed(() => {
  const total = props.outline?.count ?? 0;
  const size = Math.min(total, total > 999 ? 3 : 5);
  const start = Math.max(1, Math.min((props.outline?.page ?? 1) - Math.floor(size / 2), total - size + 1));
  return Array.from({ length: size }, (_, i) => start + i);
});
function visitPage(page: number) {
  fullIndex.value = false;
  emit("visit", { page });
}
const pages=computed(()=>{
  const start=pageGroup.value*pagesPerGroup;
  const count=Math.max(0,Math.min(pagesPerGroup,(props.outline?.count??0)-start));
  return Array.from({length:count},(_,i)=>start+i+1);
});
watch(() => state.theoryPath, () => {
  manualOutline.value = undefined;
  fullIndex.value = false;
  pageGroup.value = 0;
});
watch([() => props.outline?.page, outlineOpen, fullIndex, outlineList,
  () => props.outline?.sections.findIndex(section => section.current)], ([page, open]) => {
  if (!open) return;
  pageGroup.value=Math.floor(Math.max(0,(page??1)-1)/pagesPerGroup);
  void nextTick(()=>{
    const list=outlineList.value, current=list?.querySelector<HTMLElement>('[aria-current]');
    if (list && current) list.scrollTop += current.getBoundingClientRect().top - list.getBoundingClientRect().top;
  });
});
const filtering = ref(false);
const query = ref("");
const selected = computed(() => props.cards.find(card => card.region.id === props.current));
const pinKey = computed(() => state.project && state.theoryPath
  ? state.project.root + "::" + state.theoryPath : null);
const pin = ref<ReadingPin | null>(null);
const pinError = ref(false);
const showReturn=ref(true);
const pinned = computed(() => props.cards.find(card => card.region.id === pin.value?.card));
const suggestion=ref<Suggestion>();
function updateSuggestion(){suggestion.value=pinKey.value?readSuggestion(pinKey.value):undefined;}
window.addEventListener("heron:suggested-pin",updateSuggestion);
onBeforeUnmount(()=>window.removeEventListener("heron:suggested-pin",updateSuggestion));
const suggested=computed(()=>!pin.value?props.cards.find(c=>c.region.id===suggestion.value?.card && c.pairs.some(p=>p.link.id===suggestion.value?.link)):undefined);
const target = computed(() => pinned.value ?? suggested.value ?? selected.value);
const pinLabel = computed(() => pinned.value ? "取消固定研究位置" : "固定为研究位置");

watch([pinKey, () => props.pinVersion], ([key]) => {
  pin.value = key ? readReadingPin(key) : null;
  updateSuggestion();
  showReturn.value=!!state.project && startPreference(state.project.root)!=="last";
  pinError.value = false;
}, { immediate: true });

const savingPin = ref(false);
async function togglePin() {
  const root=state.project?.root, paper=state.theoryPath;
  if (!root || !paper || !target.value || savingPin.value) return;
  const key=pinKey.value;
  const next = pinned.value ? null : { card: target.value.region.id, link: suggested.value?suggestion.value?.link:props.currentLink };
  savingPin.value=true;
  try {
    await storeReadingPosition(root,paper,next);
    if (pinKey.value===key) {
      pin.value=next;
      pinError.value=false;
      updateSuggestion();
    }
  } catch { if (pinKey.value===key) pinError.value=true; }
  finally { savingPin.value=false; }
}
function returnToCard() {
  if (!target.value) return;
  clearFilter();
  emit("card", target.value.region.id, pinned.value ? pin.value?.link : suggested.value?suggestion.value?.link:undefined, !!(pinned.value||suggested.value));
}

const fileLabel = (path:string) => displaySource(path,state.sourceFolders);
const folded = ref(false);
watch([() => props.current, () => props.currentLink, () => state.theoryPath], () => { folded.value = false; });
// Identical function names under the same passage need a visible file qualifier.
const qualifiers = computed(() => {
  const pairs = selected.value?.pairs ?? [];
  const grouped = new Map<string, Set<string>>();
  for (const { link: { code } } of pairs) {
    const label = code.symbol || basename(code.path);
    if (!grouped.has(label)) grouped.set(label, new Set());
    grouped.get(label)!.add(fileLabel(code.path));
  }
  return sourceLabels(Array.from(grouped.values()).filter(group => group.size > 1).flatMap(group => [...group]));
});
function sourceTitle(pair: ReadingPair) {
  return pair.link.code.symbol || basename(pair.link.code.path);
}
function sourceLocation(pair: ReadingPair) {
  const { start, end } = pair.link.code;
  return pair.stale ? "需复核" : pair.range || (start === end ? "L" + start : `L${start}–L${end}`);
}
function sourceCaption(pair: ReadingPair) {
  return sourceTitle(pair) + " " + sourceLocation(pair);
}
// A line number or symbol query can select a second implementation directly.
// Terms shared by the whole card (its page or title) do not disambiguate a file.
function chooseCard(id: string, pairs: ReadingPair[], event?: MouseEvent) {
  folded.value = false;
  const words = query.value.trim().toLocaleLowerCase().split(/\s+/).filter(Boolean);
  const details = pairs.map(pair => (fileLabel(pair.link.code.path) + " " + sourceCaption(pair)).toLocaleLowerCase());
  const specific = words.filter(term => details.some(detail => detail.includes(term)));
  const match = specific.length ? pairs.find((_, i) => specific.every(term => details[i].includes(term))) : null;
  const link = match?.link.id ?? (id === props.current ? props.currentLink : undefined);
  emit("card", id, link);
  const visible = link ?? pairs.find(pair => pair.link.code.path === state.selectedPath)?.link.id ?? pairs[0]?.link.id;
  if (event?.detail && visible) emit("trace", visible);
}
const pageMarks = computed(() => {
  const counts = new Map<number, number>();
  for (const card of props.cards) if (card.page) counts.set(card.page, (counts.get(card.page) ?? 0) + 1);
  return counts;
});
function moveInIndex(event: KeyboardEvent) {
  const list = cardList.value;
  const node = event.target;
  if (!list || !(node instanceof HTMLButtonElement) || event.altKey || event.ctrlKey ||
    event.metaKey || event.shiftKey || event.isComposing) return;
  const branch = node.closest<HTMLElement>(".index-branch");
  if (!branch) return;
  const buttons = Array.from(list.querySelectorAll<HTMLButtonElement>(".index-card, .index-target"));
  const pos = buttons.indexOf(node);
  if (pos < 0) return;
  const targets = Array.from(branch.querySelectorAll<HTMLButtonElement>(".index-target"));
  const child = targets.includes(node);
  let next: HTMLButtonElement | null | undefined;
  switch (event.key) {
    case "ArrowDown": next = buttons[pos+1]; break;
    case "ArrowUp": next = buttons[pos-1]; break;
    case "Home": next = child ? targets[0] : buttons[0]; break;
    case "End": next = child ? targets.at(-1) : buttons.at(-1); break;
    case "ArrowLeft":
      if (child) next = branch.querySelector<HTMLButtonElement>(".index-card");
      else if (targets.length) folded.value = true;
      else return;
      break;
    case "ArrowRight":
      if (child || !node.hasAttribute("data-multiple")) return;
      if (!targets.length) {
        if (node.hasAttribute("aria-current")) folded.value = false;
      else node.click();
        void nextTick(() => {
          if (node === document.activeElement) {
            const current = branch.querySelector<HTMLButtonElement>(".index-target[aria-current]");
            (current ?? branch.querySelector<HTMLButtonElement>(".index-target"))?.focus();
          }
        });
      } else next = targets.find(b => b.hasAttribute("aria-current")) ?? targets[0];
      break;
    default: return;
  }
  event.preventDefault();
  event.stopPropagation();
  next?.focus();
}
const results = computed(() => {
  const terms = query.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (!terms.length) return props.cards;
  return props.cards.filter(({ region, page, pairs }) => {
    const text = [region.label, region.summary, region.theory.start.text, page,
      ...pairs.map(p => fileLabel(p.link.code.path) + " " + sourceCaption(p))].join(" ").toLowerCase();
    return terms.every(term => text.includes(term));
  });
});

function clearFilter() {
  query.value = "";
  filtering.value = false;
}
function closeFilter() {
  clearFilter();
  filterButton.value?.focus({ preventScroll: true });
}
function toggleFilter() {
  if (filtering.value) return closeFilter();
  if (cardGroup.value) cardGroup.value.open = true;
  filtering.value = true;
  void nextTick(() => filterField.value?.focus());
}
function onEscape(event: KeyboardEvent) {
  if (!filtering.value || event.isComposing) return;
  event.stopPropagation();
  closeFilter();
}
function chooseFirst(event: KeyboardEvent) {
  if (event.isComposing || !results.value.length || !query.value.trim()) return;
  cardList.value?.querySelector("button")?.focus();
  chooseCard(results.value[0].region.id, results.value[0].pairs);
}
watch(() => state.theoryPath, () => {
  clearFilter();
  cardList.value?.scrollTo({ top: 0 });
});
watch([() => props.current, () => props.currentLink, outlineOpen, fullIndex], () => {
  const list = cardList.value;
  if (!list || list.scrollHeight <= list.clientHeight) return;
  const active = list.querySelector<HTMLElement>('[aria-current="location"]');
  if (!active) return;
  const edge = list.getBoundingClientRect();
  const branch = active.closest(".index-branch");
  const row = (branch && branch.clientHeight <= list.clientHeight ? branch :
    branch?.querySelector(".index-target[aria-current]") ?? active).getBoundingClientRect();
  if (row.top < edge.top) list.scrollTop += row.top - edge.top;
  else if (row.bottom > edge.bottom) list.scrollTop += row.bottom - edge.bottom;
}, { flush: "post" });

function fileRows(paths: string[]) {
  const seen = new Map<string, number>();
  for (const path of paths) seen.set(basename(path), (seen.get(basename(path)) ?? 0) + 1);
  return paths.map(path => {
    const name = basename(path);
    return { path, name, folder: seen.get(name)! > 1 || folderFrom(path) ? fileLabel(path).slice(0, -name.length) : "" };
  });
}
const documents = computed(() => fileRows([...new Set([
  ...state.theoryPaths, ...(state.theoryPath ? [state.theoryPath] : []),
])]));
const code = computed(() => fileRows(props.sources));
function title(card: TheoryRegion, page?: number) {
  const label = page ? card.label.replace(/^第\s*\d+\s*页\s*[·•]\s*/, "") : card.label;
  return label || card.theory.start.text;
}
</script>

<template>
  <nav class="reading-index" aria-label="阅读导航">
    <div class="index-scroll">
      <details class="index-docs" open>
        <summary>论文 <span>{{ documents.length }}</span></summary>
        <div ref="docsBody" class="index-body" :style="sections.style('docs')">
        <button v-for="file in documents" :key="file.path" class="index-row index-document" :class="{'is-pdf':file.name.toLowerCase().endsWith('.pdf')}"
          :aria-current="state.theoryPath === file.path ? 'page' : undefined" :title="file.path"
          @click="$emit('document', file.path)">
          <span class="format-icon" aria-hidden="true">
            <svg v-if="file.name.toLowerCase().endsWith('.pdf')" viewBox="0 0 24 24">
              <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8zM14 2v6h6" />
              <path d="M8 17q6-11 3-10c-2 1 2 10 5 8 1-2-9-1-9 2q0 1 1 0z"/>
            </svg>
            <svg v-else viewBox="0 0 24 24"><rect x="2" y="5" width="20" height="14" rx="2"/><path d="M5 15V9l3 3 3-3v6M16 9v6m-2-2 2 2 2-2"/></svg>
          </span>
          <span><strong>{{ paperTitles.get(file.path) || file.name }}</strong><small v-if="file.folder">{{ file.folder }}</small></span>
        </button>
        <button v-if="sharedChanges||shareIssue" type="button" class="index-row browse" @click="compareShared">
          {{shareIssue?"核对论文库连接":sharedChanges+" 张共享卡片有变化"}} ↗
        </button>
        <div v-if="outline && (outline.count || outline.sections.length)" class="paper-index">
          <button type="button" class="outline-trigger" :aria-expanded="outlineOpen" @click="outlineOpen=!outlineOpen">
            <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M3 5h1m3 0h10M3 10h1m3 0h10M3 15h1m3 0h10"/></svg>
            {{ outline.count ? "论文目录" : "文档目录" }}
            <span v-if="outline.count">{{ outline.page }} / {{ outline.count }} 页</span>
            <svg class="outline-arrow" viewBox="0 0 20 20" aria-hidden="true"><path d="m6 8 4 4 4-4"/></svg>
          </button>
          <div v-if="outlineOpen" class="paper-browse">
            <div v-if="!showGrid" ref="outlineList" class="paper-sections" :style="sections.style('outline')">
              <button v-for="(item,i) of outline.sections" :key="i" type="button" :title="item.title"
                :style="{paddingInlineStart:(1+Math.min(item.depth,3))*8+'px'}"
                :aria-current="item.current?'location':undefined" @click="$emit('visit',{section:i})">
                <strong>{{ item.title }}</strong><small v-if="item.page">{{item.page}}</small>
              </button>
            </div>
            <div
              v-if="!showGrid && outline.sections.length"
              class="section-resize-handle is-compact"
              :class="{ 'is-active': sectionActive === 'outline' }"
              role="separator"
              aria-orientation="horizontal"
              aria-label="调整论文目录高度"
              title="拖动调整论文目录高度 · 双击恢复默认"
              tabindex="0"
              @pointerdown="startSectionResize('outline', $event, outlineList, { min: 60 })"
              @keydown="sectionResizeKeydown('outline', $event, outlineList, { min: 60 })"
              @dblclick="sections.reset('outline')"
            />
            <template v-if="outline.count">
              <div v-if="showGrid" class="paper-paging">
                <button v-if="outline.sections.length" type="button" aria-label="返回章节目录" title="返回章节目录" @click="fullIndex=false">
                  <svg viewBox="0 0 20 20" aria-hidden="true"><path d="m12 5-5 5 5 5"/></svg>
                </button>
                <span>页码索引</span>
                <template v-if="outline.count>pagesPerGroup">
                  <button type="button" aria-label="上一组页码" :disabled="pageGroup===0" @click="pageGroup--">
                    <svg viewBox="0 0 20 20" aria-hidden="true"><path d="m12 5-5 5 5 5"/></svg>
                  </button>
                  <button type="button" aria-label="下一组页码" :disabled="pages.at(-1)===outline.count" @click="pageGroup++">
                    <svg viewBox="0 0 20 20" aria-hidden="true"><path d="m8 5 5 5-5 5"/></svg>
                  </button>
                </template>
              </div>
              <div class="page-index" :class="{'is-compact': !showGrid}" aria-label="页码索引">
                <button v-for="n of (showGrid ? pages : nearby)" :class="{'has-blocks':pageMarks.has(n)}"
                  :title="pageMarks.has(n) ? '第 '+n+' 页 · '+pageMarks.get(n)+' 个原理块' : undefined" :key="n" type="button" :aria-current="n===outline.page?'page':undefined"
                  :aria-label="'前往第 '+n+' 页'" @click="visitPage(n)">{{ n }}</button>
                <button v-if="!showGrid" type="button" class="page-grid" aria-label="展开页码索引" title="展开页码索引" @click="fullIndex=true">
                  <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M3 3h5v5H3zm9 0h5v5h-5zM3 12h5v5H3zm9 0h5v5h-5z"/></svg>
                </button>
              </div>
            </template>
          </div>
        </div>
        <button v-if="!documents.length" class="index-row browse" @click="$emit('files')">从全部文件中打开 →</button>
        </div>
        <div
          class="section-resize-handle"
          :class="{ 'is-active': sectionActive === 'docs' }"
          role="separator"
          aria-orientation="horizontal"
          aria-label="调整论文与文档区域高度"
          title="拖动调整高度 · 双击恢复默认"
          tabindex="0"
          @pointerdown="startSectionResize('docs', $event, docsBody, { min: 96 })"
          @keydown="sectionResizeKeydown('docs', $event, docsBody, { min: 96 })"
          @dblclick="sections.reset('docs')"
        />
      </details>

      <div v-if="cards.length" class="card-section" @keydown.esc="onEscape">
        <button v-if="cards.length || filtering" ref="filterButton" type="button" class="filter-trigger"
          title="筛选文中卡片" aria-label="筛选文中卡片" :aria-expanded="filtering" @click="toggleFilter">
          <svg viewBox="0 0 20 20" aria-hidden="true">
            <path v-if="filtering" d="m5 5 10 10M15 5 5 15"/>
            <path v-else d="M2 5h16M5 10h10M8 15h4"/>
          </svg>
        </button>
        <details ref="cardGroup" open @toggle="!cardGroup?.open && clearFilter()">
          <summary>批注卡片 <span aria-live="polite">{{ query.trim() ? results.length + ' / ' : '' }}{{ cards.length }}</span></summary>
          <input v-if="filtering" ref="filterField" v-model="query" class="card-filter" aria-label="筛选当前文档的卡片"
            placeholder="原理、函数或页码" @keydown.enter="chooseFirst" />
          <div ref="cardList" class="index-cards" :style="sections.style('cards')" @keydown="moveInIndex">
            <div v-for="{region, page, depth, pairs} in results" :key="region.id"
              class="index-branch" :class="{'is-current':current === region.id,'is-child':depth>0}"
              :style="{'--level':Math.min(depth,5), '--marker':'var(--region-'+regionTone(region.id,region.color)+')'}">
              <button type="button" class="index-row index-card" :class="{'is-child':depth>0}"
                :aria-current="current === region.id ? 'location' : undefined"
                :data-multiple="pairs.length>1 || undefined"
                :title="[region.label, ...pairs.map(sourceCaption), region.summary].filter(Boolean).join('\n')"
                @click="chooseCard(region.id, pairs, $event)">
                <i class="index-color" aria-hidden="true" />
                <span class="index-pair">
                  <strong>{{ title(region, page) }}</strong>
                  <small v-if="pairs.length === 1" class="index-symbol">
                    <bdi>{{ sourceTitle(pairs[0]) }}</bdi>
                    <span>{{ sourceLocation(pairs[0]) }}</span>
                  </small>
                  <small v-else-if="!pairs.length">{{ region.summary || "未连线" }}</small>
                  <small v-else-if="current !== region.id || folded" class="index-summary">
                    <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3 2v8q0 2 2 2h4M3 5h6"/><circle cx="11" cy="5" r="1.6"/><circle cx="11" cy="12" r="1.6"/></svg>
                    {{ pairs.length }} 处实现
                  </small>
                </span>
                <span v-if="page" class="index-page" :aria-label="'第 ' + page + ' 页'">P{{ page }}</span>
              </button>
              <button v-if="current === region.id && pairs.length > 1" type="button" class="index-fold"
                :aria-expanded="!folded" :aria-label="folded ? '展开对应实现' : '收起对应实现'"
                @click="folded=!folded">
                <svg viewBox="0 0 16 16" aria-hidden="true"><path d="m4 6 4 4 4-4" /></svg>
              </button>
              <div v-if="current === region.id && pairs.length > 1 && !folded" class="index-branches" role="group" :aria-label="title(region, page)+' 的实现'">
                <button type="button" v-for="pair in pairs" :key="pair.link.id"
                  class="index-target" :class="{'is-stale':pair.stale}" :data-link-id="pair.link.id"
                  :aria-current="pair.link.id === currentLink || undefined"
                  :title="fileLabel(pair.link.code.path) + ' · ' + sourceCaption(pair)"
                  @click="$emit('card',region.id,pair.link.id); if ($event.detail) $emit('trace',pair.link.id)">
                  <i aria-hidden="true"/>
                  <bdi>{{ sourceTitle(pair) }}<small v-if="qualifiers.has(fileLabel(pair.link.code.path))">{{ qualifiers.get(fileLabel(pair.link.code.path)) }}</small></bdi>
                  <span>{{ sourceLocation(pair) }}</span>
                </button>
              </div>
            </div>
          </div>
          <p v-if="!results.length">没有匹配的卡片</p>
          <div
            class="section-resize-handle"
            :class="{ 'is-active': sectionActive === 'cards' }"
            role="separator"
            aria-orientation="horizontal"
            aria-label="调整原理与实现区域高度"
            title="拖动调整高度 · 双击恢复默认"
            tabindex="0"
            @pointerdown="startSectionResize('cards', $event, cardList, { min: 96 })"
            @keydown="sectionResizeKeydown('cards', $event, cardList, { min: 96 })"
            @dblclick="sections.reset('cards')"
          />
        </details>
      </div>

      <details v-if="loose?.length" open>
        <summary>待连线的代码块 <span>{{ loose.length }}</span></summary>
        <div ref="looseBody" class="index-body" :style="sections.style('loose')">
        <button v-for="block in loose" :key="block.id" class="index-row index-loose"
          :style="{ '--marker': 'var(--region-' + block.color + ')' }"
          :aria-current="activeBlock === block.id ? 'location' : undefined"
          :title="fileLabel(block.code.path) + ' · ' + block.code.snippet.slice(0,180)" @click="$emit('block', block)">
          <i class="index-color" aria-hidden="true" />
          <span class="index-pair">
            <strong>{{ block.code.snippet.trim().split('\n')[0] }}</strong>
            <small>{{ basename(block.code.path) }} · L{{ block.code.start }}{{ block.code.end === block.code.start ? '' : '–' + block.code.end }}</small>
          </span>
        </button>
        </div>
        <div
          class="section-resize-handle"
          :class="{ 'is-active': sectionActive === 'loose' }"
          role="separator"
          aria-orientation="horizontal"
          aria-label="调整待连线代码块区域高度"
          title="拖动调整高度 · 双击恢复默认"
          tabindex="0"
          @pointerdown="startSectionResize('loose', $event, looseBody, { min: 72 })"
          @keydown="sectionResizeKeydown('loose', $event, looseBody, { min: 72 })"
          @dblclick="sections.reset('loose')"
        />
      </details>
      <details v-if="code.length">
        <summary>相关源码 <span>{{ code.length }}</span></summary>
        <div ref="sourcesBody" class="index-body" :style="sections.style('sources')">
        <button v-for="file in code" :key="file.path" class="index-row index-source"
          :aria-current="state.selectedPath === file.path ? 'true' : undefined" :title="fileLabel(file.path)"
          @click="$emit('source', file.path)">
          <svg viewBox="0 0 20 20" aria-hidden="true"><path d="m6 6-4 4 4 4m8-8 4 4-4 4M12 3 8 17"/></svg>
          <span><strong>{{ file.name }}</strong><small v-if="file.folder" dir="rtl"><bdi>{{ file.folder }}</bdi></small></span>
        </button>
        </div>
        <div
          class="section-resize-handle"
          :class="{ 'is-active': sectionActive === 'sources' }"
          role="separator"
          aria-orientation="horizontal"
          aria-label="调整关联源码区域高度"
          title="拖动调整高度 · 双击恢复默认"
          tabindex="0"
          @pointerdown="startSectionResize('sources', $event, sourcesBody, { min: 72 })"
          @keydown="sectionResizeKeydown('sources', $event, sourcesBody, { min: 72 })"
          @dblclick="sections.reset('sources')"
        />
      </details>
    </div>

    <div v-if="target && showReturn && (pinned || suggested || pin)" class="return-panel" :class="{'is-pinned':!!pinned}">
      <button class="index-return" type="button" :title="target.region.summary" @click="returnToCard">
        <span>
          <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M2.5 4v5h5M3 9a7 7 0 1 1 1.6 5.6M10 6v4l3 2"/></svg>
          {{ pinned ? "继续研究" : suggested && suggestion?.recovered ? "继续研究记录" : suggested ? "继续最近修改" : "回到当前卡片" }}{{ target.page ? " · 第 " + target.page + " 页" : "" }}</span>
        <strong>{{ title(target.region, target.page) }}</strong>
        <small v-if="target.region.summary">{{ target.region.summary }}</small>
      </button>
      <button class="pin-action" type="button" :disabled="savingPin" :title="pinLabel" :aria-label="pinLabel" :aria-pressed="!!pinned" @click="togglePin">
        <svg viewBox="0 0 20 20" aria-hidden="true">
          <path d="M5 3h10v14l-5-3-5 3z" :fill="pinned ? 'currentColor' : 'none'"/>
        </svg>
      </button>
      <p v-if="pinError" role="alert">本机无法保存研究位置。</p>
    </div>
  </nav>
</template>

<style scoped>
.reading-index { display: flex; flex: 1; min-height: 0; flex-direction: column; }
.index-body { min-height: 0; overflow-y: auto; scrollbar-width: thin; scrollbar-color: var(--line-strong) transparent; }
.section-resize-handle {
  position: relative; flex: none; height: 12px; margin: -2px 0 -4px; border-radius: 4px;
  cursor: row-resize; touch-action: none; outline: none;
}
.section-resize-handle.is-compact { height: 8px; margin: 0; }
.section-resize-handle::after {
  content: ""; position: absolute; left: 50%; top: 50%; width: 44px; height: 2px; border-radius: 2px;
  background: var(--line-strong); opacity: .55;
  transform: translate(-50%, -50%) scaleX(.64);
  transition: opacity var(--duration-select) ease, transform var(--duration-select) var(--ease-settle),
    background-color var(--duration-select) ease, box-shadow var(--duration-select) ease;
}
.section-resize-handle:hover::after, .section-resize-handle:focus-visible::after,
.section-resize-handle.is-active::after {
  opacity: 1; transform: translate(-50%, -50%) scaleX(1); background: var(--accent);
  box-shadow: 0 0 0 1px color-mix(in srgb, var(--accent) 16%, transparent);
}
.section-resize-handle:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
.index-scroll, .index-cards {
  overflow-y: auto;
  scrollbar-width: thin;
  scrollbar-color: var(--line-strong) transparent;
}
.index-scroll {
  display: flex; flex-direction: column; padding: var(--space-4) var(--space-3);
  overscroll-behavior: contain;
}
.index-scroll > details { flex: none; }
.index-scroll details[open] > summary::before {color:var(--faint);}
@media (prefers-reduced-motion: no-preference) {
  .reading-index details { interpolate-size: allow-keywords; }
  .reading-index details::details-content {
    block-size: 0;
    overflow: clip;
    transition: block-size var(--duration-confirm) var(--ease-settle),
      content-visibility var(--duration-confirm) allow-discrete;
  }
  .reading-index details[open]::details-content { block-size: auto; }
  .reading-index details:has(.section-resize-handle.is-active)::details-content { transition: none; }
}
.card-section details[open], .card-section details[open]::details-content {
  display: flex; flex-direction: column; min-height: 0;
}
.card-section:has(details[open] .index-branch:nth-child(3)) { flex-shrink: 1; min-height: 152px; }
.card-section:has(.card-filter):has(.index-branch:nth-child(3)) { min-height: 192px; }
.card-section summary, .card-filter { flex: none; }
.index-cards { max-height: 44vh; }
.index-scroll > * + * {
  margin-top:var(--space-4); border-top:1px solid var(--line); padding-top:var(--space-4);
}
summary, button {
  display: flex; width: 100%; align-items: center; gap: var(--space-2); cursor: pointer;
  background: none; text-align: left; border: 0; font: inherit; color: var(--body);
  border-radius: var(--radius-control); font-size: var(--type-ui); line-height: var(--line-ui);
}
summary, .index-row, .outline-trigger, .index-target, .index-fold, .pin-action, .index-return {
  transition: transform var(--duration-tap) var(--ease-settle),
    background-color var(--duration-select) ease, color var(--duration-select) ease,
    box-shadow var(--duration-select) ease, border-color var(--duration-select) ease;
}
summary:active, .index-row:active { background: var(--shell-strong); }
summary::before, .outline-trigger .outline-arrow, .index-fold svg {
  transition: transform var(--duration-select) var(--ease-settle), color var(--duration-select) ease;
}
.index-color { transition: background-color var(--duration-select) ease, border-color var(--duration-select) ease; }
.index-branch { transition: background-color var(--duration-select) ease, box-shadow var(--duration-select) ease; }
summary {
  list-style: none; padding: var(--space-1) var(--space-2); margin-bottom: var(--space-1);
  color: var(--muted); font-size: var(--type-ui); font-weight: 600;
}
summary::before {
  content: ""; width: 5px; height: 5px; border: solid currentColor; border-width: 0 1.5px 1.5px 0;
  margin: 0 4px 0 2px; transform: rotate(-45deg);
}
details[open] summary::before { transform: translateY(-2px) rotate(45deg); }
summary span, .index-page { color: var(--faint); font-size: var(--type-meta); font-weight: 400; font-variant-numeric: tabular-nums; }
.index-row { position:relative; min-height:var(--control-default); padding:var(--space-1) var(--space-2); }
svg { flex: none; width: 16px; height: 16px; fill: none; stroke: currentColor; stroke-width: 1.5; stroke-linecap: round; stroke-linejoin: round; }
.index-row svg { color: var(--muted); }
.index-row > span:not(.index-page,.format-icon) { flex: 1; min-width: 0; }
.index-document {gap:var(--space-2);}
.index-row.index-document.is-pdf svg {color:var(--region-4);}
.format-icon {display:grid; place-items:center; flex:none; width:var(--target-min);}
.format-icon svg {width:16px; height:16px;}
.paper-index {margin-top:var(--space-1);}
.outline-trigger {
  color:var(--accent); padding-inline:var(--space-3); gap:var(--space-2);
  min-height:var(--control-default); background:var(--rail-field);
}
.outline-trigger > svg:first-child {width:var(--target-min);}
.outline-trigger span {margin-left:auto; font-size:var(--type-meta); font-variant-numeric:tabular-nums;}
.outline-trigger .outline-arrow {width:14px;}
.outline-trigger[aria-expanded=true] .outline-arrow {transform:rotate(180deg);}
.paper-browse {padding-top:var(--space-2);}
.paper-sections {
  position:relative; max-height:calc(3 * var(--control-default)); overflow:auto;
  scrollbar-width:thin; scrollbar-color:transparent transparent;
  scroll-snap-type:y mandatory;
}
.paper-sections:is(:hover,:focus-within) {scrollbar-color:var(--line-strong) transparent;}
@media (min-height: 1200px) {
  .paper-sections {max-height:calc(6 * var(--control-default));}
}
.paper-sections button {
  min-height:var(--control-default); padding-right:var(--space-2); scroll-snap-align:start;
}
.paper-sections small {flex:none; margin:0 0 0 auto;}
.paper-sections button[aria-current] {color:var(--ink); background:var(--shell-strong);}
.paper-paging {display:flex; align-items:center; min-height:var(--control-dense); padding-left:var(--space-2);}
.paper-paging span {margin-right:auto; font-size:var(--type-meta); color:var(--muted);}
.paper-paging button {width:var(--control-dense); height:var(--control-dense); justify-content:center;}
.paper-paging button:disabled {opacity:.4;cursor:default;}
.page-index {display:grid;gap:var(--space-1);grid-template-columns:repeat(5,minmax(0,1fr));}
.page-index.is-compact {
  margin-top:var(--space-2); grid-template-columns:none; grid-auto-flow:column; grid-auto-columns:1fr;
}
.page-index .page-grid {color:var(--accent); background:var(--rail-field);}
.page-index button {height:var(--control-dense); justify-content:center; font-variant-numeric:tabular-nums; font-size:var(--type-meta); padding:0;}
.page-index button[aria-current] {background:var(--rail-key); color:var(--surface); font-weight:600;}
.page-index button.has-blocks {position:relative;}
.page-index button.has-blocks::after {
  content:""; position:absolute; left:calc(50% - 3px); bottom:2px; width:6px; height:2px;
  border-radius:1px; background:var(--accent);
}
.page-index button.has-blocks[aria-current]::after {background:currentColor;}
strong, small { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 400; }
small { margin-top: var(--space-1); color: var(--muted); font-size: var(--type-meta); line-height: var(--line-meta); }
.index-loose { display: flex; align-items: flex-start; padding: 6px var(--space-2); gap: var(--space-2); }
.index-loose strong { font-family: var(--mono); font-size: var(--type-meta); }
.index-source strong { font-family:var(--mono); font-size:var(--type-meta); }
.index-document strong,.index-card strong { font-size:var(--type-label); }
.index-branch {
  position:relative; border-radius:var(--radius-group);
  margin:2px 0; margin-left:calc(var(--level) * 10px);
}
.index-branch:has(.index-fold) {
  display: grid; grid-template-columns: minmax(0,1fr) var(--control-default); align-items: start;
}
.index-fold { height:var(--control-default); justify-content:center; padding:0; color:var(--muted); }
.index-fold[aria-expanded=false] svg { transform:rotate(-90deg); }
.index-fold svg { width:14px; height:14px; }
.index-branch.is-child::before {
  content:""; position:absolute; top:-3px; left:-4px; width:8px; height:18px;
  border:solid var(--line-strong); border-width:0 0 1px 1px; border-radius:0 0 0 4px;
}
.index-branch.is-current {
  background:var(--surface);
  box-shadow:inset 0 0 0 1px color-mix(in srgb, var(--marker) 27%,var(--line)), var(--elevation-low);
}
.index-card {
  display:flex; align-items:flex-start; padding:6px var(--space-2);
  gap:var(--space-2); min-height:var(--control-default); border-radius:inherit;
}
.index-color { flex:none; width:10px; height:10px; margin-top:4px; border-radius:3px;
  background:color-mix(in srgb,var(--marker) 16%,var(--surface)); border:1.5px solid var(--marker); }
.is-current .index-color, .index-loose[aria-current] .index-color { background:var(--marker); }
.index-card > .index-page { flex:none; margin-left:auto; font-family:var(--mono); }
.index-card strong {text-overflow:ellipsis; min-width:0;}
.index-card small {margin-top:1px;}
.index-symbol, .index-summary { display:flex; align-items:center; gap:var(--space-1); }
.index-summary svg { width:14px; height:14px; }
.index-symbol { font-family:var(--mono); }
.index-symbol bdi, .index-target bdi { min-width:0; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
.index-symbol span, .index-target span { flex:none; font-variant-numeric:tabular-nums; }
.index-loose[aria-current] { background:var(--rail-active); }
.index-branches { grid-column:1 / -1; position:relative; padding:0 var(--space-1) var(--space-1); }
.index-target {
  position:relative; display:flex; align-items:center; gap:var(--space-1); height:var(--control-default);
  padding:0 var(--space-1) 0 23px; color:var(--muted); font:var(--type-meta)/var(--line-meta) var(--mono);
}
.index-target:has(small) { height:auto; padding-block:var(--space-1); }
.index-target small { display:block; color:var(--muted); font:inherit; overflow:hidden; text-overflow:ellipsis; }
.index-target span {margin-left:auto;}
.index-target::before, .index-target::after {
  content:""; position:absolute; left:9px; top:0; width:9px; height:50%;
  border-left:1px solid color-mix(in srgb,var(--marker) 42%,var(--line));
}
.index-target::before {border-bottom:1px solid color-mix(in srgb,var(--marker) 42%,var(--line));border-bottom-left-radius:4px;}
.index-target::after {top:50%;}
.index-target:last-child::after {display:none;}
.index-target:first-child::before {top:-8px; height:calc(50% + 8px);}
.index-target > i {
  position:absolute; left:16px; width:5px; height:5px; border:1px solid var(--marker); border-radius:50%;
  background:var(--surface);
}
.index-target[aria-current] > i {background:var(--marker);}
.index-target.is-stale span {font-family:inherit;color:var(--warning, #925201);}
summary:hover, button:hover {background-color:var(--shell);color:var(--ink);}
.index-row[aria-current], .index-branch.is-current .index-card {color:var(--ink);}
.index-branch.is-current .index-card:hover {background-color:transparent;}
.index-target[aria-current] {
  background:color-mix(in srgb, var(--marker) 9%, var(--surface)); color:var(--ink); font-weight:500;
}
.index-card[aria-current] strong {font-weight:600;}
.index-card[aria-current] .index-page {color:var(--body);}
.index-cards button:focus-visible {outline:2px solid var(--accent); outline-offset:-2px;}
.index-document[aria-current],.index-source[aria-current] {background:var(--rail-choice);}
.index-document[aria-current] strong,.index-source[aria-current] strong {color:var(--ink);}
.index-row[aria-current] svg, .browse { color: var(--accent); }
.index-row:not(.index-card)[aria-current] strong, .index-return strong {font-weight:500;}
p { font-size: var(--type-meta); color: var(--muted); line-height: var(--line-ui); margin: var(--space-1) var(--space-3); }
.card-section { position: relative; display: flex; flex-direction: column; flex: none; }
.card-section summary { width: calc(100% - var(--control-default)); }
.filter-trigger {
  position: absolute; top: var(--space-4); right: 0; color: var(--muted); justify-content: center;
  width: var(--control-dense); height: var(--control-dense);
}
.filter-trigger[aria-expanded=true] { color: var(--accent); background: var(--shell); }
.card-filter {
  font: inherit; color: var(--ink); width: 100%; background: var(--shell); height: var(--control-default);
  border-radius: var(--radius-control); padding: 0 var(--space-3); border: 1px solid var(--line-strong); margin-bottom: var(--space-2);
}
.card-filter::placeholder { color: var(--muted); }
.card-filter:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
.return-panel {
  position: relative; margin-top:auto; flex:none; background:var(--rail-deep); border-top:1px solid var(--line);
}
.index-return {display:block; padding:var(--space-3) var(--space-4); border-radius:0;}
.index-return span {
  display:flex; align-items:center; gap:var(--space-2); padding-right:var(--space-6); margin-bottom:var(--space-2);
  font-size:var(--type-meta); color:var(--accent);
}
.index-return strong { font-size:var(--type-label); color:var(--ink); }
.index-return small { display: -webkit-box; white-space: normal; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow-wrap: anywhere; }
.index-return:hover, .pin-action:hover { background: var(--shell-strong); }
.pin-action {
  position:absolute; right:var(--space-3); top:var(--space-2); width:var(--control-default);
  height: var(--control-default); justify-content: center; color: var(--muted);
}
.pin-action[aria-pressed=true] { color: var(--accent); }
.index-scroll {padding:var(--space-2) var(--space-3);}
.index-scroll > * + * {margin-top:var(--space-3); padding-top:var(--space-3);}
.filter-trigger {top:var(--space-3);}
@media (max-height: 740px) {
  .index-scroll > * + * {margin-top:var(--space-2); padding-top:var(--space-2);}
  .filter-trigger {top:var(--space-2);}
  .index-card {padding-block:var(--space-1);}
  .index-return {padding-block:var(--space-2);}
  .index-return span {margin-bottom:0;}
  .index-return small {display:none;}
}
</style>
