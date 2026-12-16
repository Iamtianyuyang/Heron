<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { linkRoleLabel } from "../lib/linkRoles";
import { sourceLabels } from "../lib/files";
import { displaySource } from "../lib/sourceFolders";
import type { SourceFolder } from "../lib/types";
import type { TheoryLink, TheoryRegion } from "../lib/types";

export interface ReadingPair {
  link: TheoryLink;
  region: TheoryRegion;
  tone: number;
  range?: string;
  stale: boolean;
}

const props = defineProps<{
  pairs: ReadingPair[];
  sourceFolders?: SourceFolder[];
  activeId: string | null;
  unlinkedCard?: TheoryRegion;
  documentPath?: string | null;
  notice: string;
  unresolvedId?: string;
}>();
const emit = defineEmits<{
  locate: [pair: ReadingPair, side: "code" | "theory", pointer:boolean];
  inspectFile: [pair: ReadingPair];
}>();
const index = computed(() => Math.max(0, props.pairs.findIndex(p => p.link.id === props.activeId)));
const current = computed(() => props.pairs[index.value]);
const fileLabel = (path:string) => displaySource(path,props.sourceFolders);
const labels = computed(() => sourceLabels(props.pairs.map(pair => fileLabel(pair.link.code.path))));
const sourceName = computed(() => current.value && labels.value.get(fileLabel(current.value.link.code.path)));
const pairTitle = computed(() => current.value?.region.label || "未命名区域");
const inDocument = computed(() => !props.unlinkedCard &&
  (!props.documentPath || current.value?.region.theory.path === props.documentPath));
const trigger = ref<HTMLButtonElement>();
const input = ref<HTMLInputElement>();
const list = ref<HTMLElement>();
const open = ref(false);
const scope = ref<string[] | null>(null);
const query = ref("");
const cursor = ref(0);
const limit = ref(50);
const results = computed(() => {
  if (!open.value) return [];
  const terms = query.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
  return props.pairs.filter(({ link, region }) => {
    if (scope.value && !scope.value.includes(region.id)) return false;
    if (!terms.length) return true;
    const text = [region.label, region.theory.path, region.summary, fileLabel(link.code.path),
      link.code.symbol, link.code.start, link.code.end, link.note, linkRoleLabel(link.role)].join(" ").toLowerCase();
    return terms.every(word => text.includes(word));
  });
});
watch(results, () => { cursor.value = 0; limit.value = 50; if (list.value) list.value.scrollTop = 0; });
function show(ids: string[] | null = null) {
  scope.value = ids;
  query.value = "";
  open.value = true;
  void nextTick(() => input.value?.focus());
}
defineExpose({ show, inDocument });
function close(restore = true) {
  open.value = false;
  if (restore) trigger.value?.focus();
}
function showMore() {
  // The final page removes the button. Move focus inside the dialog first
  // so its focusout handler doesn't dismiss the newly expanded results.
  input.value?.focus({ preventScroll: true });
  limit.value += 50;
}
function onBlur(event: FocusEvent) {
  if (!(event.currentTarget as HTMLElement).contains(event.relatedTarget as Node | null)) close(false);
}
function choose(pair: ReadingPair | undefined, event?:MouseEvent) {
  if (!pair) return;
  close();
  emit("locate", pair, "code",!!event?.detail);
}
function onKey(event: KeyboardEvent) {
  if (event.isComposing) return;
  if (event.key === "Enter") {
    event.preventDefault();
    choose(results.value[cursor.value]);
  } else if (["ArrowUp", "ArrowDown"].includes(event.key) && results.value.length) {
    event.preventDefault();
    cursor.value = Math.max(0, Math.min(results.value.length - 1, cursor.value + (event.key === "ArrowDown" ? 1 : -1)));
    if (cursor.value >= limit.value) limit.value += 50;
    void nextTick(() => list.value?.children[cursor.value]?.scrollIntoView?.({ block: "nearest" }));
  }
}
function description(pair: ReadingPair) {
  if (pair.stale) return "代码已变化，请在复核中重新绑定";
  return pair.link.note || pair.region.summary || pair.region.theory.path;
}
</script>

<template>
  <nav v-if="current" class="pair-nav" :class="{'has-current':inDocument}" aria-label="当前对照" @focusout="onBlur" @keydown.esc.stop.prevent="close()">
    <template v-if="inDocument">
      <div class="pair-route" :style="{'--pair-tone':'var(--region-'+current.tone+')'}">
        <button type="button" class="pair-theory" :title="`定位原理 · ${current.region.theory.path}\n${pairTitle}`" @click="emit('locate', current, 'theory',!!$event.detail)">
          <i class="pair-color" aria-hidden="true" />
          <strong>{{ pairTitle }}</strong>
        </button>
        <span v-if="notice || current.stale" role="status" class="pair-warning" :title="notice || description(current)">{{ notice || description(current) }}</span>
        <svg class="pair-bridge" viewBox="0 0 24 14" aria-hidden="true">
          <path d="M2 9h4c6 0 9 0 15-4" /><circle cx="2" cy="9" r="1.4"/><circle cx="21" cy="5" r="1.4"/>
        </svg>
        <button v-if="unresolvedId===current.link.id" type="button" class="pair-code unlocated"
          aria-label="打开文件核对原摘录" :title="'打开文件核对原摘录 · '+fileLabel(current.link.code.path)"
          @click="emit('inspectFile',current)">
          <span>打开文件</span><bdi>{{ sourceName }}</bdi>
        </button>
        <button v-else type="button" class="pair-code" :title="`定位代码 · ${fileLabel(current.link.code.path)} ${current.range ?? ''}`" @click="emit('locate', current, 'code',!!$event.detail)">
          <strong>{{ current.link.code.symbol || sourceName }}</strong>
          <span v-if="current.range" class="region-frame-range">{{ current.range }}</span>
          <bdi v-if="current.link.code.symbol" class="region-frame-label" dir="ltr">{{ sourceName }}</bdi>
        </button>
      </div>
    </template>
    <template v-else>
      <span v-if="unlinkedCard" class="pair-note" role="status">{{ unlinkedCard.label || "当前卡片" }} · 尚未关联源码</span>
      <span v-else class="pair-note">{{ notice || "查找项目中的其他关联" }}</span>
    </template>
    <button ref="trigger" type="button" class="pair-browse" aria-haspopup="dialog" :aria-expanded="open" aria-label="查找项目关联" title="按原理、文件路径或符号查找关联" @click="open ? close() : show()">
      <svg width="13" height="13" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true"><circle cx="8.5" cy="8.5" r="5.5"/><path d="m13 13 4 4"/></svg>
      查找关联
    </button>
    <div v-if="open" class="pair-picker" role="dialog" aria-label="查找项目关联">
      <div class="pair-filter">
        <input ref="input" v-model="query" type="text" role="combobox" aria-label="搜索原理、文件路径或符号" placeholder="搜索原理、文件路径或符号" aria-controls="pair-results" aria-expanded="true" :aria-activedescendant="results.length ? `pair-option-${cursor}` : undefined" @keydown="onKey" />
        <button v-if="scope" type="button" @click="show()">全部关联</button>
        <span aria-live="polite">{{ results.length }} 条</span>
      </div>
      <div id="pair-results" ref="list" role="listbox" aria-label="匹配的关联">
        <button v-for="({link, region, tone, range, stale}, i) in results.slice(0, limit)" :id="`pair-option-${i}`" :key="link.id" class="pair-choice" type="button" role="option" tabindex="-1" :aria-selected="i === cursor" @mousedown.prevent @click="choose(results[i],$event)">
          <i :style="{ background: `var(--region-${tone})` }" />
          <span><strong>{{ region.label }}</strong> · {{ linkRoleLabel(link.role) }}{{ region.review === 'draft' || link.review === 'draft' ? ' · 草稿' : '' }}{{ stale ? ' · 需复核' : '' }}<br>{{ region.theory.path }}</span>
          <span>{{ fileLabel(link.code.path) }}<br>{{ link.code.symbol }} {{ range || `记录行 ${link.code.start}–${link.code.end}` }}</span>
        </button>
      </div>
      <button v-if="limit < results.length" type="button" @click="showMore">显示更多</button>
      <p v-if="!results.length">没有匹配的关联，请换个文件名或关键词。</p>
    </div>
  </nav>
</template>

<style scoped>
.pair-nav {
  display:flex; align-items:center; gap:6px; flex:0 1 auto;
  position:relative; z-index:25; min-width:0; height:var(--bar-pair);
  padding-inline:var(--space-2); color:var(--pair-muted); font-size:var(--type-meta);
}
.pair-nav button {
  display:inline-flex; align-items:center; justify-content:center; min-width:0; height:var(--control-dense);
  padding:0 6px; gap:5px; border:0; border-radius:var(--radius-control);
  background:transparent; color:inherit; font:inherit; white-space:nowrap; cursor:pointer;
}
.pair-nav button:hover:enabled, .pair-nav button[aria-expanded="true"], .pair-nav button[aria-selected="true"] { background:var(--accent-soft); color:var(--accent); }
.pair-nav button:focus-visible { outline:2px solid var(--accent); outline-offset:-2px; }
.pair-nav button:disabled { opacity:.4; cursor:default; }
.pair-route {
  display:flex; align-items:center; gap:5px; min-width:0;
}
.pair-route .pair-theory, .pair-route .pair-code { justify-content:flex-start; color:var(--body); }
.pair-route .pair-theory:hover:enabled, .pair-route .pair-code:hover:enabled { background:var(--shell); color:var(--ink); }
.pair-nav .pair-color {
  flex:none; width:7px; height:7px; border-radius:2px;
  border:1.5px solid var(--pair-tone); background:color-mix(in srgb,var(--pair-tone) 25%,var(--surface));
}
.pair-theory strong {
  font-size:var(--type-meta); font-weight:500; line-height:1.2; color:var(--body);
  overflow:hidden; white-space:nowrap; text-overflow:ellipsis; max-width:30ch; min-width:0;
}
.pair-bridge {
  flex:none; width:20px; height:12px; fill:none; stroke:var(--pair-muted); stroke-width:1.4;
  stroke-linecap:round; stroke-linejoin:round; opacity:.65;
}
.pair-code strong {
  font-family:var(--mono); font-size:var(--type-meta); font-weight:500; color:var(--ink);
  overflow:hidden; white-space:nowrap; text-overflow:ellipsis; max-width:24ch; min-width:0;
}
.region-frame-range { color:var(--pair-ink); font-family:var(--mono); font-size:var(--type-meta); font-weight:500; white-space:nowrap; }
.region-frame-label {
  color:var(--pair-muted); font-family:var(--mono); font-size:var(--type-meta);
  overflow:hidden; white-space:nowrap; text-overflow:ellipsis; max-width:16ch; min-width:0;
}
.pair-code.unlocated { color:var(--pair-action); }
.unlocated span { flex:none; }
.unlocated bdi { overflow:hidden; text-overflow:ellipsis; font-family:var(--mono); }
.pair-warning {
  color:var(--danger); font-size:var(--type-meta); overflow:hidden; white-space:nowrap;
  text-overflow:ellipsis; max-width:22ch; min-width:0;
}
.pair-note {
  color:var(--pair-muted); font-size:var(--type-meta); line-height:var(--line-meta);
  overflow:hidden; white-space:nowrap; text-overflow:ellipsis; min-width:0; padding-inline:4px;
}
.pair-browse { flex:none; color:var(--pair-muted); }
.pair-browse svg { flex:none; opacity:.75; }
.pair-picker {
  position:absolute; z-index:55; top:calc(100% + 2px); left:8px;
  width:min(560px, calc(100vw - 48px)); padding:6px;
  border:1px solid var(--line-strong); border-radius:var(--radius-group);
  background:var(--surface); box-shadow:var(--shadow-popover);
}
.pair-filter { display:flex; align-items:center; gap:8px; margin:2px 5px 7px; }
.pair-filter input { flex:1; min-width:0; height:var(--control-default); padding:0 8px; border:1px solid var(--accent-line); border-radius:4px; color:var(--ink); background:var(--canvas); }
.pair-filter input::placeholder { color:var(--muted); }
.pair-filter button { height:var(--control-default); padding:0 8px; border:1px solid var(--line); border-radius:4px; background:var(--surface); color:var(--ink); cursor:pointer; }
#pair-results { max-height:min(42vh, 360px); overflow:auto; }
.pair-choice { display:grid; grid-template-columns:auto 1fr 1.1fr; width:100%; height:auto; gap:8px; padding:7px 9px; justify-content:flex-start; text-align:left; line-height:1.5; white-space:normal; overflow-wrap:anywhere; border-radius:4px; }
.pair-choice strong { color:var(--ink); }
.pair-choice span:last-child { font-family:var(--mono); }
.pair-choice i { width:8px; height:8px; border-radius:2px; margin-top:5px; }
.pair-choice[aria-selected="true"] { background:var(--accent-soft); }
.pair-picker > p { margin:10px; color:var(--muted); font-size:var(--type-meta); }
</style>
