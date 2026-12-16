<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { BlockFace } from "../composables/useBlockEditor";
import type { ReadingPair } from "./PairNavigator.vue";
import { innermost } from "../lib/blockDrawing";

const props = defineProps<{
  faces:BlockFace[];
  selected?:BlockFace;
  ids:Map<string,string[]>;
  pairs:Map<string,ReadingPair>;
  activeLink?:string|null;
  pdf:boolean;
  disabled:boolean;
  width:number;
  height:number;
  top:number;
}>();
const emit=defineEmits<{
  locate:[id:string, side:BlockFace["side"], pointer:boolean];
  disconnect:[id:string];
  remark:[id:string, choices:string[]];
  command:[action:"connect"|"refine"|"parameter"|"note"|"select", face:BlockFace];
  move:[event:PointerEvent, face:BlockFace];
}>();

const toolbar=ref<HTMLElement>();
const active=ref("");
const expanded=ref(false);
const face=computed(()=> !props.disabled && props.faces.find(f=>f.id===active.value) || undefined);
const paper=computed(()=>face.value?.side==="theory");
const targets=computed(()=> (props.ids.get(active.value) ?? []).flatMap(id=>props.pairs.get(id) ?? []));
const remarkTarget=computed(()=>targets.value.find(p=>p.link.id===props.activeLink) ?? targets.value[0]);
const destination=computed(()=>paper.value?"代码":"原理");
const isClipped=computed(()=>!!(face.value?.rect && "clipped" in face.value.rect && face.value.rect.clipped));
const measuredWidth=ref(324);
const placement=computed(()=>{
  const box=face.value?.rect;
  if (!box) return;
  const width=Math.min(measuredWidth.value,props.width-12);
  const preferred=width>box.right-box.left ? (box.left+box.right-width)/2 : paper.value ? box.right-width : box.left;
  const left=Math.max(6, Math.min(props.width-width-6, preferred));
  const listWidth=Math.max(width,Math.min(312,props.width-12));
  const listLeft=Math.min(0,props.width-6-left-listWidth);
  const gap=box.bottom-box.top<26 ? 28 : 10;
  const above=box.top-32-gap >= props.top;
  const top=above ? box.top-32-gap : Math.min(props.height-38,box.bottom+gap);
  const y=Math.max(props.top+2,top);
  const need=Math.min(240,targets.value.length*46+12);
  const up=y-props.top>need+6 && (above || props.height-y-36 < need);
  const offset=!up && above && props.height-box.bottom>need+8 ? Math.ceil(box.bottom-y+8) : 36;
  return {left:left+"px",top:y+"px","--list-room":Math.max(64,(up?y-props.top:props.height-y-offset)-6)+"px",
    "--list-left":listLeft+"px","--list-width":listWidth+"px",
    "--above":up?"calc(100% + 4px)":"auto","--below":up?"auto":offset+"px",
    "--block-tint":"var(--region-"+face.value!.tone+")"};
});
watch([face,targets],()=>{if (toolbar.value) measuredWidth.value=toolbar.value.offsetWidth;},{flush:"post"});

function caption({link,region}:ReadingPair) {
  return paper.value ? link.code.symbol || link.code.path.split("/").pop() : region.label;
}
function location({range,link,region,stale}:ReadingPair) {
  if (!paper.value) return (region.theory.area ? "第 "+region.theory.area.page+" 页 · " : "")+region.theory.path;
  const code=link.code;
  return (stale?"待复核 · ":"")+(range ?? ("L"+code.start+(code.end===code.start?"":"–"+code.end)))+" · "+code.path;
}
let timer=0;
let pending:string|undefined;
function cancelTimer() {
  window.clearTimeout(timer);
  pending=undefined;
}
function show(id="") {
  cancelTimer();
  if (active.value!==id || !id) expanded.value=false;
  active.value=id;
}
function wait(id:string) {
  if (active.value===id) { cancelTimer();return; }
  if (pending===id) return;
  cancelTimer();
  pending=id;
  // Keep the previous target while crossing a parent frame or travelling to the toolbar.
  timer=window.setTimeout(()=>show(id), !id?350:active.value?210:135);
}
let distance=Infinity;
let scrolledAt: { x:number; y:number } | undefined;
function scroll(event:WheelEvent) {
  // The editor can scroll by one wrapped row at a time. An open toolbar
  // must not move under the pointer and intercept the rest of the gesture.
  if (event.target instanceof Element && event.target.closest(".block-targets")) return;
  scrolledAt={x:event.clientX,y:event.clientY};
  close();
}
function over(event:PointerEvent, pointInPane:(e:PointerEvent)=>{x:number;y:number}|null) {
  if (props.disabled || event.buttons || event.pointerType==="touch") return;
  if (scrolledAt && Math.hypot(event.clientX-scrolledAt.x,event.clientY-scrolledAt.y)<3) return;
  scrolledAt=undefined;
  if (toolbar.value?.contains(event.target as Node) || expanded.value) {cancelTimer();return;}
  const el=event.target instanceof Element ? event.target : null;
  const port=el?.closest<HTMLElement>(".region-frame")?.dataset;
  if (el?.closest(".parameter-badge,.margin-note,.note-foot,.paper-note,.doc-footer")) {close();return;}
  const point=pointInPane(event);
  if(!point)return;
  const hit=innermost(props.faces,point);
  const next=port?.linkId ?? port?.regionId ?? hit?.id ?? "";
  if(next===active.value){cancelTimer();distance=Infinity;return;}
  if (toolbar.value) {
    const bar=toolbar.value.getBoundingClientRect();
    const d=Math.hypot(Math.max(0,bar.left-event.clientX,event.clientX-bar.right),
      Math.max(0,bar.top-event.clientY,event.clientY-bar.bottom));
    if (next!==active.value && d<distance) cancelTimer();
    distance=d;
  }
  wait(next);
}
function leave() {
  if (!expanded.value && !toolbar.value?.contains(document.activeElement)) wait("");
}
function outside(event:PointerEvent) {
  if (!toolbar.value?.contains(event.target as Node)) close();
}
let returnTo:HTMLElement|undefined;
function focus(id:string,event?:KeyboardEvent) {
  if (props.disabled) return;
  returnTo=event?.currentTarget instanceof HTMLElement ? event.currentTarget : undefined;
  show(id);
  void nextTick(()=>toolbar.value?.querySelector<HTMLButtonElement>(".block-access")?.focus());
}
function close(restore=false) {
  show();
  if (restore && returnTo?.isConnected) returnTo.focus({preventScroll:true});
  returnTo=undefined;
  distance=Infinity;
}
function act(action:"connect"|"refine"|"parameter"|"note"|"select") {
  const target=face.value;
  if (!target) return;
  close();
  emit("command",action,target);
}
function locate(id:string,event:MouseEvent) {
  if (!face.value) return;
  const side=face.value.side;
  close();
  emit("locate",id,side,!!event.detail);
}
function access(event:MouseEvent) {
  if (!targets.value.length) act("connect");
  else if (targets.value.length===1) locate(targets.value[0].link.id,event);
  else expanded.value=!expanded.value;
}
function disconnect(id?:string) {
  if (!id) {expanded.value=true; return;}
  close();
  emit("disconnect",id);
}
function remark(id:string) {
  emit("remark",id,targets.value.map(p=>p.link.id));
  close();
}
watch(()=>props.disabled,disabled=>{if(disabled)close();});
watch(()=>props.selected?.id,()=>{if (!expanded.value) close();});
watch(face,value=>{if (!value && active.value) close();});
onMounted(()=>document.addEventListener("pointerdown",outside,true));
onBeforeUnmount(()=>{
  cancelTimer();
  document.removeEventListener("pointerdown",outside,true);
});
defineExpose({over,leave,focus,close,scroll});
</script>

<template>
  <div v-if="face" class="block-quick-actions" ref="toolbar" :style="placement" :data-side="face.side"
    role="group" :aria-label="face.label+' · 块操作'" @pointerenter="cancelTimer" @pointerleave="leave"
    @pointerdown.stop @click.stop @keydown.esc.prevent.stop="close(true)">
    <button type="button" class="block-move" :disabled="isClipped" :title="isClipped?'请先将整块滚动到视野中':'按住拖动整个块 · 单击显示调整手柄'"
      :aria-label="'移动'+(paper?'原文':'代码')+'块'" @pointerdown.left.prevent="emit('move',$event,face)" @click="act('select')">
      <svg width="14" height="14" viewBox="0 0 16 16" aria-hidden="true">
        <path d="M8 1v14M1 8h14M5.5 3.5 8 1l2.5 2.5M5.5 12.5 8 15l2.5-2.5M3.5 5.5 1 8l2.5 2.5M12.5 5.5 15 8l-2.5 2.5"/>
      </svg>移动
    </button>
    <button class="block-access" type="button" :data-id="face.id" :data-count="targets.length"
      :aria-expanded="targets.length>1 ? expanded:undefined"
      :title="targets.length===1 ? '定位 '+caption(targets[0])+' · '+location(targets[0]) : targets.length ? '列出所有关联，选择要跳转或断开的目标' : '选另一端，预览后连线'"
      @click="access">
      <template v-if="targets.length">
        已连 {{targets.length}} · 定位{{destination}}
        <svg v-if="targets.length>1" width="12" height="12" viewBox="0 0 12 12" aria-hidden="true"><path d="m3 5 3 3 3-3"/></svg>
        <svg v-else width="12" height="12" viewBox="0 0 12 12" aria-hidden="true"><path d="M2 10 10 2M3 2h7v7"/></svg>
      </template>
      <template v-else>未关联 · 连线</template>
    </button>
    <template v-if="paper">
      <button v-if="pdf" type="button" aria-label="细分原文块" title="放大选中区域，点符号或继续框选子块" @click="act('refine')">细分</button>
      <button type="button" class="bind-variable" title="先选论文符号，再点代码里的变量" @click="act('parameter')">绑定参数</button>
      <button type="button" aria-label="编辑原文块笔记" title="写在这块原文旁，所有实现共用" @click="act('note')">原文笔记</button>
    </template>
    <button v-if="remarkTarget" class="block-remark" type="button" aria-label="编辑关联备注"
      :title="'直接写备注 · '+caption(remarkTarget)+' · '+location(remarkTarget)"
      @click="remark(remarkTarget.link.id)">关联备注</button>
    <button v-if="targets.length" type="button" class="unlink" :title="targets.length===1?'只断开此关联，保留两个块':'选择要断开的一条关联'"
      @click="disconnect(targets.length===1?targets[0].link.id:undefined)">断开</button>
    <div v-if="expanded" class="block-targets" role="group" :aria-label="'关联'+destination">
      <div v-for="target in targets" :key="target.link.id" class="block-target" :data-id="target.link.id">
        <button type="button" class="locate" :title="location(target)" @click="locate(target.link.id,$event)">
          <span>{{caption(target)}}</span><small>{{location(target)}}</small>
        </button>
        <button type="button" @click="locate(target.link.id,$event)">定位</button>
        <button type="button" @click="remark(target.link.id)">备注</button>
        <button type="button" class="unlink" @click="disconnect(target.link.id)">断开</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.block-quick-actions,.block-targets {
  position:absolute; pointer-events:auto; background:var(--surface);
  border:1px solid var(--line); border-radius:var(--radius-group);
  box-shadow:0 2px 5px #172b5010,0 5px 18px #172b5012;
}
.block-quick-actions {
  z-index:8; display:flex; align-items:center; gap:1px;
  font-size:var(--type-meta); color:var(--ink); line-height:18px;
  padding:3px; white-space:nowrap; user-select:none;
}
@media (prefers-reduced-motion:no-preference) and (hover:hover) {
  .block-quick-actions:not(:focus-within) {animation:block-tools-in var(--duration-tap) var(--ease-out);}
}
@keyframes block-tools-in {
  from {opacity:.25;transform:translateY(2px);}
  to {opacity:1;transform:none;}
}
button {
  display:inline-flex; align-items:center; justify-content:center; gap:4px;
  font:inherit; font-weight:500; color:inherit; background:none; border:0;
  padding:2px 6px; min-height:var(--target-min); border-radius:var(--radius-control); cursor:pointer;
}
svg {fill:none;stroke:currentColor;stroke-width:1.45;stroke-linecap:round;stroke-linejoin:round;}
button:disabled {opacity:.5; cursor:default;}
button:focus-visible {outline:2px solid var(--accent); outline-offset:-1px;}
button:hover:enabled {background:var(--accent-soft);color:var(--accent-strong);}
.block-move {cursor:grab;touch-action:none;color:var(--muted);}
.block-move:active {cursor:grabbing;}
.block-access {color:color-mix(in srgb,var(--block-tint) 65%,var(--ink));background:color-mix(in srgb,var(--block-tint) 10%,var(--surface));}
.unlink {color:var(--muted);}
.unlink:hover:enabled {color:var(--danger);background:var(--danger-soft);}
.block-targets {
  left:var(--list-left); top:var(--below); bottom:var(--above); width:var(--list-width); margin:0;
  max-height:var(--list-room); overflow:auto; padding:3px; box-sizing:border-box;
  overscroll-behavior:contain;
}
.block-target {display:grid;grid-template-columns:minmax(0,1fr) auto auto auto;gap:2px;align-items:center;}
.block-target + .block-target {border-top:1px solid var(--line);}
.locate {display:grid;gap:0;grid-template-columns:minmax(0,1fr);text-align:start;padding:5px 6px;}
.locate span,.locate small {overflow:hidden;text-overflow:ellipsis;}
.locate small {font-size:inherit;color:var(--muted);font-weight:400;}
</style>
