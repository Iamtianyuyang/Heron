<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { addPaperBlock, changePaperBlock } from "../lib/blockMap";
import { areaRect, boxBetween, encloses, innermost, paperSelection, type Point } from "../lib/blockDrawing";
import type { RectLike } from "../lib/connectorGeometry";
import type { Paper } from "../lib/paperLibrary";
import { regionTone } from "../lib/regionColors";
import { errorMessage } from "../lib/errors";
import type { TheoryRegion } from "../lib/types";

const props = defineProps<{
  paper: Paper;
  pages: HTMLElement[];
  active: string;
  disabled: boolean;
  visible: boolean;
  save: (before: TheoryRegion[], after: TheoryRegion[]) => Promise<void>;
}>();
const emit = defineEmits<{ pick:[id:string]; notice:[text:string]; draw:[enabled:boolean] }>();
type Corner = "nw" | "sw" | "ne" | "se";
const corners: Corner[] = ["nw","sw","ne","se"];
const drawing = ref(false);
const writing = ref(false);
const blocked = computed(() => props.disabled || writing.value || !props.visible || !props.pages.length);
const pages = computed(() => {
  const groups = new Map<number,TheoryRegion[]>();
  for (const card of props.paper.cards) {
    const area = card.theory.area;
    if (card.muted || !area || area.digest !== props.paper.id) continue;
    const cards = groups.get(area.page) ?? [];
    cards.push(card);
    groups.set(area.page,cards);
  }
  return props.pages.flatMap((page,index) => {
    const cards = groups.get(index + 1) ?? [];
    return drawing.value || cards.length ? [{ page, index, cards }] : [];
  });
});

const undo = shallowRef<TheoryRegion[][]>([]);
const redo = shallowRef<TheoryRegion[][]>([]);
function resetHistory() { undo.value = []; redo.value = []; }
watch(() => props.paper.cards, () => { if (!writing.value) resetHistory(); }, {flush:"sync"});

async function replace(next: TheoryRegion[], direction?: "back"|"forward") {
  const prior = props.paper.cards;
  await props.save(prior,next);
  if (direction === "back") {
    undo.value = undo.value.slice(0,-1);
    redo.value = [...redo.value,prior];
  } else {
    undo.value = [...undo.value.slice(-29),prior];
    redo.value = direction === "forward" ? redo.value.slice(0,-1) : [];
  }
}
async function travel(direction: "back"|"forward") {
  const next = (direction === "back" ? undo.value : redo.value).at(-1);
  if (blocked.value || !next) return;
  writing.value = true;
  try {
    await replace(next,direction);
    if (!next.some(c => c.id === props.active)) emit("pick","");
  } catch (e) { emit("notice",errorMessage(e)); }
  finally { writing.value = false; }
}
function client(e:PointerEvent) { return {x:e.clientX,y:e.clientY}; }
interface Drawing {
  pointer: number;
  host: HTMLElement;
  bounds: DOMRect;
  page: HTMLElement;
  origin: Point;
  start: Point;
  resize?: string;
  bases: TheoryRegion[];
}
const gesture = shallowRef<Drawing>();
const preview = shallowRef<RectLike>();

function cancel() {
  const g = gesture.value;
  gesture.value = undefined;
  preview.value = undefined;
  if (g?.host.hasPointerCapture(g.pointer)) g.host.releasePointerCapture(g.pointer);
}
function setMode(enabled:boolean) {
  cancel();
  drawing.value = enabled;
  emit("draw",enabled);
}
function keys(event:KeyboardEvent) {
  if (!drawing.value || event.isComposing || event.defaultPrevented) return;
  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    if (gesture.value) cancel();
    else setMode(false);
    return;
  }
  const key = event.key.toLowerCase();
  if (!(event.ctrlKey || event.metaKey) || event.altKey || !["z","y"].includes(key)) return;
  if (event.target instanceof HTMLElement && event.target.closest("input,textarea,[contenteditable]")) return;
  event.preventDefault();
  event.stopPropagation();
  if (gesture.value) cancel();
  else void travel(key === "y" || event.shiftKey ? "forward" : "back");
}
watch(() => [props.visible,props.disabled], () => {
  if (!props.visible || props.disabled && !writing.value) setMode(false);
});
watch(() => props.pages,cancel);
// A saved operation briefly disables the focussed tool. In WebView2 focus can
// fall back to body even though the reader is still the topmost modal.
onMounted(() => {
  window.addEventListener("blur",cancel);
  window.addEventListener("keydown",keys,true);
});
onBeforeUnmount(() => {
  cancel();
  window.removeEventListener("blur",cancel);
  window.removeEventListener("keydown",keys,true);
});
defineExpose({setMode});

function down(e:PointerEvent,page:HTMLElement,card?:TheoryRegion,corner?:Corner) {
  if (!drawing.value || blocked.value || gesture.value || e.button || !e.isPrimary) return;
  const bounds=page.getBoundingClientRect();
  const area=card?.theory.area && areaRect(card.theory.area,bounds);
  const start=area && corner ? {
    x:corner.endsWith("w") ? area.right : area.left, y:corner.startsWith("n") ? area.bottom : area.top,
  } : client(e);
  const host=e.currentTarget as HTMLElement;
  gesture.value={pointer:e.pointerId,host,bounds,page,start,origin:client(e),resize:card?.id,bases:props.paper.cards};
  host.setPointerCapture(e.pointerId);
  e.preventDefault();
  e.stopPropagation();
  emit("notice","");
}
function move(e:PointerEvent) {
  const g=gesture.value;
  if (!g || g.pointer!==e.pointerId) return;
  if (Math.hypot(g.origin.x-e.clientX,g.origin.y-e.clientY)<4) {preview.value=undefined;return;}
  preview.value=boxBetween(g.start,client(e),g.bounds);
}

async function up(e:PointerEvent, cards:TheoryRegion[]) {
  const g=gesture.value;
  if (!g || g.pointer!==e.pointerId) return;
  move(e);
  const rect=preview.value;
  cancel();
  if (blocked.value || !g.page.isConnected || g.bases !== props.paper.cards) return;
  const now=g.page.getBoundingClientRect();
  if (Math.abs(now.top-g.bounds.top)+Math.abs(now.left-g.bounds.left)+Math.abs(now.width-g.bounds.width)>1) {
    emit("notice","页面已移动，请重新框选。");
    return;
  }
  const faces=cards.map(card=>({id:card.id,rect:areaRect(card.theory.area!,now)}));
  if (!rect) {
    if (!g.resize) emit("pick",innermost(faces,client(e))?.id ?? "");
    return;
  }
  if (rect.width<4 || rect.height<4) { emit("notice","请拖动框住原文中的一个区域。"); return; }
  writing.value=true;
  try {
    const { theory, label } = await paperSelection(g.page,rect,"");
    if (theory.area?.digest !== props.paper.id || props.paper.cards !== g.bases) throw new Error("原文已变化，请重试。");
    const file={schema:4,regions:g.bases,links:[]};
    if (g.resize) {
      const result=changePaperBlock(file,g.resize,{theory});
      await replace(result.regions);
      emit("pick",g.resize);
    } else {
      const parent=innermost(faces.filter(f=>encloses(f.rect,rect)),{x:rect.left+rect.width/2,y:rect.top+rect.height/2});
      const result=addPaperBlock(file,theory,label,parent?.id ?? null);
      await replace(result.file.regions);
      emit("pick",result.block.id);
    }
  } catch (error) { emit("notice",errorMessage(error)); }
  finally { writing.value=false; }
}
const unit={left:0,top:0,width:100,height:100,right:100,bottom:100};
function style(card:TheoryRegion) {
  const box=areaRect(card.theory.area!,unit);
  return {left:box.left+"%",top:box.top+"%",width:box.width+"%",height:box.height+"%",
    "--tone":"var(--region-"+regionTone(card.id,card.color)+")"};
}
const previewStyle=computed(()=>{
  const r=preview.value,p=gesture.value?.bounds;
  if (!r || !p) return;
  return { left:r.left-p.left+"px",top:r.top-p.top+"px",width:r.width+"px",height:r.height+"px" };
});
</script>

<template>
  <div v-if="visible" class="library-drawing" role="group" aria-label="原文框选工具">
    <button type="button" class="draw-toggle" :aria-pressed="drawing" :disabled="blocked"
      aria-label="框选原文" title="拖动框选区域，框内可画子块。Esc 返回阅读" @click="setMode(!drawing)">
      <svg width="15" height="15" viewBox="0 0 20 20" aria-hidden="true">
        <path d="M3 7V3h4m6 0h4v4m0 6v4h-4m-6 0H3v-4M3 10h.1M17 10h.1M10 3h.1M10 17h.1"/>
      </svg>{{ drawing ? '完成' : '框选' }}
    </button>
    <button v-if="drawing || undo.length || redo.length" type="button" title="撤销框选" aria-label="撤销框选"
      :disabled="blocked || !undo.length" @click="travel('back')">
      <svg width="15" height="15" viewBox="0 0 20 20" aria-hidden="true"><path d="M7.5 4 3 8l4.5 4M3.5 8h9a4 4 0 0 1 0 8h-2"/></svg>
    </button>
    <button v-if="drawing || undo.length || redo.length" type="button" title="重做框选" aria-label="重做框选"
      :disabled="blocked || !redo.length" @click="travel('forward')">
      <svg width="15" height="15" viewBox="0 0 20 20" aria-hidden="true"><path d="m12.5 4 4.5 4-4.5 4M16.5 8h-9a4 4 0 0 0 0 8h2"/></svg>
    </button>
  </div>
  <Teleport v-for="row in pages" :key="row.index" :to="row.page">
    <div class="library-surface" :class="{'is-drawing':drawing}"
      @pointerdown="down($event,row.page)" @pointermove="move" @pointercancel="cancel" @lostpointercapture="cancel" @pointerup="up($event,row.cards)">
      <div v-for="card in row.cards" :key="card.id" class="library-mark" :data-card="card.id"
        :style="style(card)" :class="{'is-picked':active===card.id}">
        <button v-if="!drawing && visible && !blocked" class="library-port" type="button" :title="card.label"
          :aria-label="'选中原文块 · ' + card.label" @click="emit('pick',card.id)"></button>
        <template v-if="drawing && active===card.id">
          <span v-for="corner in corners" :key="corner" :class="['library-grip','is-'+corner]"
            @pointerdown="down($event,row.page,card,corner)"></span>
        </template>
      </div>
      <div v-if="preview && gesture?.page===row.page" :style="previewStyle" class="library-preview"></div>
    </div>
  </Teleport>
</template>

<style scoped>
.library-drawing, .library-drawing button { display:flex; align-items:center; gap:var(--space-1); }
.library-drawing button, .library-port {
  justify-content:center; min-width:var(--control-default); height:var(--control-default);
  padding:0; background:transparent; border:0; font:inherit; color:var(--pair-muted);
  border-radius:var(--radius-control); cursor:pointer;
}
.library-drawing .draw-toggle { padding:0 var(--space-2); }
.library-drawing button:is(:hover,[aria-pressed=true]) { color:var(--pair-action); background:var(--accent-soft); }
.library-drawing button:disabled { opacity:.4; cursor:default; }
.library-drawing svg { fill:none;stroke:currentColor;stroke-width:1.6;stroke-linecap:round;stroke-linejoin:round; }
.library-surface { position:absolute; inset:0; pointer-events:none; z-index:4; }
.library-surface.is-drawing { pointer-events:auto; touch-action:none; cursor:crosshair; user-select:none; }
.library-mark, .library-preview { position:absolute; pointer-events:none; border-radius:4px; }
.library-mark {
  background:color-mix(in srgb, var(--tone) 9%, transparent);
  box-shadow:inset 0 0 0 1px color-mix(in srgb, var(--tone) 40%, transparent);
}
.library-mark.is-picked, .library-mark:focus-within {
  background:color-mix(in srgb, var(--tone) 14%, transparent);
  box-shadow:inset 0 0 0 1.5px var(--tone);
}
.library-preview { background:var(--accent-soft); opacity:.78; outline:1px solid var(--accent); }
.library-port, .library-grip { position:absolute; width:24px; height:24px; pointer-events:auto; }
.library-port { right:-12px; top:calc(50% - 12px); min-width:0; }
.library-port::after, .library-grip::after {
  content:""; width:7px; height:7px; border:1px solid var(--surface);
  position:absolute; top:50%; left:50%; transform:translate(-50%,-50%);
  background:var(--tone); border-radius:50%;
}
.library-port:hover::after { width:10px; height:10px; }
.library-grip.is-nw { left:-12px; top:-12px; cursor:nwse-resize; }
.library-grip.is-ne { right:-12px; top:-12px; cursor:nesw-resize; }
.library-grip.is-sw { left:-12px; bottom:-12px; cursor:nesw-resize; }
.library-grip.is-se { right:-12px; bottom:-12px; cursor:nwse-resize; }
</style>
