<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { BlockPair, selections } from "../lib/blockMap";
import { displaySource } from "../lib/sourceFolders";
import { regionTone } from "../lib/regionColors";
import { basename } from "../lib/files";
import SourceExcerpt from "./SourceExcerpt.vue";
import type { PageArea, SourceFolder } from "../lib/types";

const props = defineProps<{
  group: ReturnType<typeof selections>;
  busy: boolean;
  error: string;
  parentLabel?: string;
  sourceFolders?: SourceFolder[];
  render?: (area: PageArea, signal: AbortSignal) => Promise<HTMLCanvasElement | undefined> | undefined;
}>();
const emit = defineEmits<{ confirm:[pairs:BlockPair[],pointer:boolean]; close:[]; reselect:[] }>();
const dialog = ref<HTMLDialogElement>();
const crop = ref<HTMLDivElement>();
const paper = computed(() => props.group.paper[0]);
const source = computed(() => props.group.source[0]);
const path = computed(() => source.value && displaySource(source.value.code.path, props.sourceFolders));
const area = computed(() => paper.value?.theory.area);
const saved = computed(() => paper.value && source.value?.existing.includes(paper.value.id));
const tone = computed(() => paper.value && regionTone(paper.value.id,paper.value.color));
const heading = computed(() => {
  if (!paper.value) return "";
  const { label,theory } = paper.value;
  const raw = [...theory.start.text.replace(/\s+/g," ").trim()].slice(0,36).join("");
  if (!theory.area || label !== raw || !props.parentLabel) return label;
  return props.parentLabel.replace(/^第\s*\d+\s*页\s*·\s*/,"") + " · 局部";
});
const fallback = computed(() => {
  if (!paper.value) return "";
  const { start, end } = paper.value.theory;
  if (end.text && start.text !== end.text) return start.text + " … " + end.text;
  return start.text || paper.value.summary || paper.value.label;
});

watch([area,crop], async ([box,container], _previous, onCleanup) => {
  if (!box || !container || !props.render) return;
  const controller = new AbortController();
  onCleanup(() => {
    controller.abort();
    container.replaceChildren();
  });
  // The PDF reader checks the digest. Quoted text remains available if
  // the document is closed during rendering or the page has no bitmap.
  try {
    const canvas = await props.render(box,controller.signal);
    if (!canvas || controller.signal.aborted) return;
    canvas.setAttribute("aria-label",fallback.value);
    container.replaceChildren(canvas);
  } catch { /* Keep the text fallback. */ }
}, {flush:"post"});

function confirm(event:MouseEvent) {
  if (!paper.value || !source.value || saved.value || props.busy) return;
  emit("confirm",[{paper:paper.value.id,source:source.value.id}],event.detail > 0);
}
onMounted(() => dialog.value?.showModal());
onBeforeUnmount(() => dialog.value?.close());
</script>

<template>
  <dialog ref="dialog" class="block-pair-preview" aria-labelledby="pair-preview-title"
    :style="{'--wire-color':'var(--region-'+(tone ?? 0)+')'}" @cancel.prevent="!busy && emit('close')">
    <header>
      <h2 id="pair-preview-title">{{ saved ? '两块已经关联' : '确认关联' }}</h2>
      <button type="button" class="cancel" aria-label="取消关联" title="取消关联 · Esc" :disabled="busy" @click="emit('close')">
        <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"><path d="m4 4 8 8m0-8-8 8"/></svg>
      </button>
    </header>
    <div v-if="paper && source" class="pair-sides" :style="{'--rows':source.code.end-source.code.start+4}">
      <section aria-label="原文块">
        <span :title="paper.theory.path">{{ basename(paper.theory.path) }}{{ area ? ' · 第 ' + area.page + ' 页' : '' }}</span>
        <strong :title="paper.label">{{ heading }}</strong>
        <div class="paper-excerpt">
          <div ref="crop" class="paper-crop"/>
          <p>{{ fallback }}</p>
        </div>
      </section>
      <svg viewBox="0 0 36 24" class="join" aria-hidden="true">
        <path d="M4 18C19 18 17 6 32 6" /><circle cx="4" cy="18" r="3"/><circle cx="32" cy="6" r="3"/>
      </svg>
      <section aria-label="代码块">
        <span :title="path" dir="ltr">{{ path }}</span>
        <strong>
          <bdi v-if="source.code.symbol">{{ source.code.symbol }}</bdi>
          <b>L{{ source.code.start }}{{ source.code.end !== source.code.start ? '–' + source.code.end : '' }}
            {{ source.code.start===source.code.end && source.code.startColumn ? ' · 列 ' + source.code.startColumn : '' }}</b>
        </strong>
        <SourceExcerpt class="code-excerpt" :path="source.code.path" :first="source.code.start"
          :text="source.code.snippet" label="选中的代码" read-only-hint="这是关联预览，返回原文件可查看全文。" />
      </section>
    </div>
    <p v-else-if="!busy" role="alert">选中的块已变化，请重新选择。</p>
    <p v-if="error" role="alert">{{ error }}</p>
    <footer>
      <span>{{ saved ? '已有连线会保留' : '只保存对应关系，原文和源码不变' }}</span>
      <button type="button" class="secondary-button" :disabled="busy" @click="emit('reselect')">重选终点</button>
      <button v-if="saved" type="button" class="primary-button" :disabled="busy" @click="emit('close')">返回阅读</button>
      <button v-else type="button" class="primary-button" :disabled="busy || !paper || !source" @click="confirm">确认连线</button>
    </footer>
  </dialog>
</template>

<style scoped>
.block-pair-preview {
  width:min(1000px,92vw); max-height:86vh; box-sizing:border-box; padding:var(--space-5);
  border:1px solid var(--line); border-radius:var(--radius-sheet);
  background:var(--surface); color:var(--ink); box-shadow:var(--shadow-popover);
  font:var(--type-ui)/var(--line-ui) var(--sans);
}
.block-pair-preview::backdrop { background:color-mix(in srgb,var(--ink) 18%,transparent); }
header,footer { display:flex; align-items:center; gap:var(--space-2); }
h2 { flex:1; margin:0; font-size:var(--type-section); line-height:var(--line-section); }
button { cursor:pointer; font-size:var(--type-ui); min-height:var(--control-default); }
.cancel {
  display:grid; place-items:center; width:var(--control-default); color:var(--muted); padding:0;
  background:transparent; border:0; border-radius:var(--radius-control);
}
.cancel:hover { color:var(--ink); background:var(--canvas); }
svg { stroke:currentColor; stroke-width:1.5; fill:none; stroke-linecap:round; }
.pair-sides {
  display:grid; grid-template-columns:minmax(0,1fr) 36px minmax(0,1.5fr);
  margin:var(--space-4) 0 var(--space-5);
}
section { display:grid; grid-template-rows:auto auto 1fr; min-width:0; gap:var(--space-1); }
section > span, footer span { color:var(--muted); font-size:var(--type-meta); }
section > span, strong, bdi { overflow:hidden; white-space:nowrap; text-overflow:ellipsis; }
strong { font-size:var(--type-label); font-weight:600; }
section:last-child strong { display:flex; gap:var(--space-2); font-family:var(--mono); }
b { font-weight:500; color:var(--pair-action); flex:none; }
.join { width:100%; margin-top:44px; align-self:center; color:var(--wire-color); }
.join circle { fill:var(--surface); }
.paper-excerpt,.code-excerpt {
  height:clamp(218px,calc(var(--line-code) * var(--rows)),min(44vh,390px)); margin:var(--space-1) 0 0; padding:var(--space-3); overflow:auto;
  overscroll-behavior:contain; box-sizing:border-box; border-radius:var(--radius-group);
  border:1px solid color-mix(in srgb,var(--wire-color) 55%,var(--line));
}
.paper-excerpt { display:grid; place-items:center; overflow-wrap:anywhere; }
.paper-excerpt p { margin:0; white-space:pre-wrap; }
.paper-crop { width:100%; height:100%; min-width:0; min-height:0; display:grid; place-items:center; }
.paper-crop:empty, .paper-crop:not(:empty) + p { display:none; }
.paper-crop :deep(canvas) { display:block; width:100%; height:100%; min-height:0; object-fit:contain; }
.code-excerpt { padding:0; overflow:hidden; }
footer span { margin-right:auto; }
p[role=alert] { color:var(--danger); overflow-wrap:anywhere; }
</style>
