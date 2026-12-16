<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { DraftBox, DraftWire, gestureCanvas } from "../lib/gestureCanvas";

const props = defineProps<{ box?: DraftBox; wire?: DraftWire; hint?:string; refused?:boolean; sourceOrigin:number }>();
const host = ref<HTMLDivElement>();
const ready = ref(false);
let canvas: ReturnType<typeof gestureCanvas> | undefined;
const fallback = computed(() => {
  const r = props.box?.rect;
  if (r) return { left:r.left+"px", top:r.top+"px", width:r.width+"px", height:r.height+"px" };
});
const width=computed(()=>host.value?.clientWidth ?? Infinity);
const height=computed(()=>host.value?.clientHeight ?? Infinity);
const wireTone=computed(()=>props.refused ? "var(--muted)" : "var(--region-"+props.wire?.tone+")");
const label = computed(() => {
  const r = props.box?.rect;
  if (r) {
    const left=Math.max(4,Math.min(r.left,width.value-160));
    const top=r.top>30 ? r.top-28 : r.bottom+7;
    return {transform:"translate("+left+"px,"+top+"px)"};
  }
});

const snap=computed(()=>{
  const w=props.wire;
  if(!w?.target || !props.hint)return;
  // Stay on the outside of the target and away from the pointer and socket.
  const atLeft=Math.abs(w.end.x-w.target.rect.left)<1;
  // An indented block can start well inside the editor. Keep the label
  // out of both the text and the gutter containing its line numbers.
  const x=atLeft ? Math.min(w.end.x-18,props.sourceOrigin-4) : w.end.x+18;
  // A line from above leaves space below the socket and vice versa.
  const from = w.start.portY ?? (w.start.rect.top + w.start.rect.bottom) / 2;
  const below = w.end.y < 41 || (from < w.end.y && w.end.y + 41 <= height.value);
  const y = below ? w.end.y + 16 : w.end.y - 37;
  return {left:"clamp("+(atLeft?116:4)+"px,"+x+"px,100% - "+(atLeft?4:116)+"px)",
    top:y+"px",transform:atLeft?"translateX(-100%)":undefined,"--snap-tone":props.refused?"var(--body)":"var(--region-"+w.tone+")"};
});
onMounted(async () => {
  if (props.box?.word) return;
  try {
    const { gestureCanvas } = await import("../lib/gestureCanvas");
    if (!host.value?.isConnected) return;
    canvas = gestureCanvas(host.value,props.box);
    canvas.paint(props.box,props.wire,props.refused);
    ready.value = true;
  } catch {
    // The vector fallback remains interactive if the platform cannot allocate a canvas.
    canvas?.destroy();
    canvas = undefined;
  }
});
watch(() => [props.box,props.wire,props.refused], () => canvas?.paint(props.box,props.wire,props.refused));
onBeforeUnmount(() => { canvas?.destroy(); });
</script>

<template>
  <div class="gesture-layer" :class="box ? 'block-preview' : 'wire-preview'" aria-hidden="true">
    <div ref="host" class="gesture-canvas" />
    <div v-if="!ready && box" class="draft-fallback" :class="{'word-preview':box.word}" :style="fallback" />
    <svg v-if="!ready && wire && !wire.inline" width="100%" height="100%">
      <path :d="wire.path" :stroke="wireTone" fill="none" stroke-width="2"
        :stroke-dasharray="wire.target && !refused ? undefined : '5 4'"/>
      <circle :cx="wire.end.x" :cy="wire.end.y" :r="wire.target && !refused ? 7 : 4"
        fill="var(--surface)" :stroke="wireTone" stroke-width="2"/>
    </svg>
    <span v-if="box && !box.word" class="draft-caption" :style="label">{{ box.label }}</span>
    <span v-if="snap" class="snap-hint" :style="snap"><span>{{ hint }}</span></span>
  </div>
</template>

<style scoped>
.gesture-layer, .gesture-canvas {
  position:absolute; inset:0; overflow:hidden; pointer-events:none;
}
.block-preview, .snap-hint { z-index:5; }
/* The temporary stroke must pass behind the origin's count just as saved
   wires do. Keep the action hint above both the frame and the stroke. */
.wire-preview > :is(.gesture-canvas,svg) {position:absolute; inset:0; z-index:2;}
.draft-fallback {
  position:absolute; border-radius:4px;
  border:1.5px solid var(--accent);
  background:color-mix(in srgb,var(--accent) 9%,transparent);
}
.draft-fallback.word-preview { border-width:0 0 2px; border-radius:2px; background:var(--accent-soft); opacity:.52; }
.snap-hint {position:absolute;pointer-events:none;}
.snap-hint span {
  display:block; padding:2px 7px; box-sizing:border-box; max-width:112px; overflow:hidden;
  white-space:nowrap; font-size:var(--type-meta); line-height:var(--line-meta); font-weight:500;
  border-radius:var(--radius-control); background:color-mix(in srgb,var(--snap-tone) 66%,var(--ink));
  color:var(--surface); box-shadow:0 0 0 1px var(--surface),0 2px 5px rgb(21 38 71 / 12%);
}
@media (prefers-reduced-motion:no-preference) {
  .snap-hint span {animation:snap-in var(--duration-tap) var(--ease-settle);}
}
@keyframes snap-in {from {opacity:.3;transform:translateY(2px);}to {opacity:1;transform:none;}}
.draft-caption {
  top:0; left:0; pointer-events:none;
  position:absolute; max-width:156px; padding:2px 7px; overflow:hidden;
  white-space:nowrap; text-overflow:ellipsis; font-size:var(--type-meta); line-height:var(--line-meta);
  font-weight:500; font-variant-numeric:tabular-nums;
  background:var(--ink); color:var(--surface); border-radius:4px;
  box-shadow:0 1px 4px rgb(21 38 71 / 14%);
}
</style>
