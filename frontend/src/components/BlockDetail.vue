<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import { areaRect, encloses, paperSelection, type Point } from "../lib/blockDrawing";
import { atPoint, detailFromPointer, detailParent, detailStyle, paperGlyphs, samePage, spanOf, type Glyph } from "../lib/blockDetail";
import type { PageArea, TheoryRange, TheoryRegion } from "../lib/types";

const props=defineProps<{
  pane: HTMLElement;
  render?: (box: PageArea, signal: AbortSignal) => Promise<HTMLCanvasElement | undefined> | undefined;
  original: TheoryRegion;
  regions: TheoryRegion[];
  hash:string;
  parameter?:boolean;
}>();
const emit=defineEmits<{
  close:[];
  select:[id:string];
  add:[id:string, theory:TheoryRange, label:string, hash:string, parameter:boolean];
}>();
const dialog=ref<HTMLDialogElement>();
const canvas=ref<HTMLCanvasElement>();
const current=shallowRef(props.original);
const originalHash=props.hash;
const area=computed(()=>current.value.theory.area!);
const chosen=shallowRef<PageArea>();
const hover=shallowRef<PageArea>();
const glyphs=shallowRef<Glyph[]>([]);
const snap=ref(true);
const title=ref("");
const notice=ref("");
const loading=ref(false);
const size=ref({width:"100%",aspectRatio:"4"});
let first=-1, cursor=-1;
let start:{pointer:number; pointerStart:Point; pageStart:Point}|null=null;
let generation=0;
let task: AbortController | undefined;
const related=computed(()=>props.regions.filter(r=>!r.muted && r.theory.path===current.value.theory.path &&
  r.theory.area && samePage(r.theory.area,area.value)));
const parent=computed(()=>related.value.find(r=>r.id===current.value.parentId && encloses(r.theory.area!,area.value)));
const children=computed(()=>related.value.filter(r=>r.parentId===current.value.id && encloses(area.value,r.theory.area!))
  .sort((a,b)=>a.theory.area!.top-b.theory.area!.top||a.theory.area!.left-b.theory.area!.left));
const selectedText=computed(()=>{
  const box=chosen.value;
  if (!box) return "";
  return glyphs.value.filter(g=>encloses(box,g.box,1)).map(g=>g.value).join("");
});
const hint=computed(()=>selectedText.value.length>0?[...selectedText.value].slice(0,30).join(""):"局部区域");
const issue=computed(()=>{
  if (props.hash!==originalHash) return "关联已更新，请关闭后重新打开。";
  if (chosen.value) {
    try {detailParent(props.regions,current.value.id,chosen.value);}
    catch (e) {return (e as Error).message;}
  }
  if (new TextEncoder().encode(title.value.trim()||hint.value).length>200) return "名称过长，请简短一些。";
  return "";
});

function pageFor(box: PageArea) {
  const page=props.pane.querySelector<HTMLElement>(`.pdf-page[data-page="`+String(box.page-1)+`"]`);
  if (!page || page.closest<HTMLElement>(".pdf-reader")?.dataset.digest!==box.digest) return null;
  return page;
}
async function open(region: TheoryRegion) {
  const token=++generation;
  task?.abort();
  task=new AbortController();
  start=null;
  current.value=region;
  chosen.value=hover.value=undefined;
  glyphs.value=[];
  first=cursor=-1;
  title.value=notice.value="";
  loading.value=true;
  const box=area.value;
  const dest=canvas.value!;
  dest.width=0;
  delete dest.dataset.sharp;
  for (let count=0;count<120;count++){
    if (token!==generation) return;
    const page=pageFor(box);
    const source=page?.querySelector("canvas");
    const ctx=dest.getContext("2d");
    if (ctx && source?.dataset.paperReady==="true" && source.width && source.height && page) {
      const src=areaRect(box,{left:0,top:0,right:source.width,bottom:source.height,width:source.width,height:source.height});
      const scale=Math.min(1,2048/Math.max(src.width,src.height));
      dest.width=Math.max(1, Math.round(src.width*scale));
      dest.height=Math.max(1, Math.round(src.height*scale));
      ctx.drawImage(source,src.left,src.top,src.width,src.height,0,0,dest.width,dest.height);
      const ratio=src.width/src.height;
      size.value={width:`min(100%, `+Math.min(672,Math.max(132,src.width*2.25),Math.max(2,ratio*310))+`px)`,aspectRatio:String(ratio)};
      glyphs.value=paperGlyphs(page,box);
      snap.value=glyphs.value.length>0;
      loading.value=false;
      await nextTick();
      if (token!==generation) return;
      dest.focus({preventScroll:true});
      try {
        const tile=await props.render?.(box,task.signal);
        if (!tile || token!==generation || !dest.isConnected) return;
        dest.width=tile.width;
        dest.height=tile.height;
        ctx.drawImage(tile,0,0);
        dest.dataset.sharp="true";
      } catch { /* Keep the original page crop if re-rendering is unavailable. */ }
      return;
    }
    await new Promise<void>(resolve=>requestAnimationFrame(()=>resolve()));
  }
  notice.value="这一页还没有显示出来。请回到原文后再细分。";
  loading.value=false;
}
const point=(event:PointerEvent)=>({x:event.clientX,y:event.clientY});
const local=(event:PointerEvent)=>atPoint(area.value,canvas.value!.getBoundingClientRect(),point(event));
function down(event:PointerEvent){
  if (loading.value || !event.isPrimary || event.button!==0 || start || !canvas.value?.width) return;
  canvas.value.focus({preventScroll:true});
  canvas.value.setPointerCapture(event.pointerId);
  start={pointer:event.pointerId,pointerStart:point(event),pageStart:local(event)};
  first=cursor=-1;
  hover.value=chosen.value=undefined;
  notice.value="";
}
function move(event:PointerEvent,end=false){
  if (loading.value || !event.isPrimary || !canvas.value?.width) return;
  const here=local(event);
  const items=snap.value?glyphs.value:[];
  if (!start){
    if (!end) hover.value=detailFromPointer(area.value,here,here,items,true);
    return;
  }
  if (event.pointerId!==start.pointer) return;
  const tap=Math.hypot(event.clientX-start.pointerStart.x,event.clientY-start.pointerStart.y)<3;
  chosen.value=detailFromPointer(area.value,start.pageStart,here,items,tap);
  if (end){
    start=null;
    if (!chosen.value) notice.value="请拖出一个小框，或点选有文字层的符号。";
    else first=cursor=glyphs.value.findIndex(g=>encloses(chosen.value!,g.box,1));
  }
}
function abort() {
  if (start) chosen.value=undefined;
  start=null;
  hover.value=undefined;
}
function key(event:KeyboardEvent){
  const keys=["ArrowLeft","ArrowRight","Home","End"];
  if (!keys.includes(event.key) || !glyphs.value.length || !snap.value || start) return;
  event.preventDefault();
  const last=glyphs.value.length-1;
  cursor=event.key==="Home"?0:event.key==="End"?last :
    event.key==="ArrowRight"?Math.min(last,cursor+1):cursor<0?last:Math.max(0,cursor-1);
  if (first<0 || !event.shiftKey) first=cursor;
  hover.value=undefined;
  chosen.value=spanOf(glyphs.value.slice(Math.min(first,cursor),Math.max(first,cursor)+1));
  notice.value="";
}
async function save(parameter=false){
  const box=chosen.value;
  if (!box || issue.value || loading.value || start) return;
  const page=pageFor(box);
  if (!page) {notice.value="原文已切换，请重新打开。";return;}
  const token=generation;
  loading.value=true;
  try {
    const selection=await paperSelection(page,areaRect(box,page.getBoundingClientRect()),current.value.theory.path,true);
    if (token!==generation || props.hash!==originalHash || !page.isConnected || pageFor(box)!==page) {
      notice.value="文档或位置已经变化，请重新打开。";
      return;
    }
    emit("add",current.value.id,{...selection.theory,area:box},title.value.trim()||hint.value,originalHash,parameter);
  } catch (e) {
    notice.value=(e as Error).message;
  } finally {loading.value=false;}
}
onMounted(()=>{dialog.value?.showModal(); void open(props.original);});
onBeforeUnmount(()=>{generation++;task?.abort();dialog.value?.close();});
</script>
<template>
  <dialog ref="dialog" class="detail-dialog" role="dialog" aria-labelledby="detail-title" @cancel.prevent="emit('close')" @keydown.stop>
    <header>
      <h2 id="detail-title">{{ parameter ? "绑定参数 · 第 1 步，选择原文符号" : "细分原文块" }}</h2>
      <span>第 {{ area.page }} 页</span>
      <button type="button" @click="emit('close')">取消</button>
    </header>
    <div class="breadcrumb">
      <button v-if="parent" :disabled="loading" @click="open(parent)">上一级</button>
      <bdi>{{ current.label }}</bdi>
      <button v-if="parent || children.length || current.id!==original.id" :disabled="props.hash!==originalHash || loading" @click="emit('select',current.id)">选中此块</button>
    </div>
    <div class="detail-stage">
      <div class="detail-image" :style="size">
        <canvas ref="canvas" tabindex="0" aria-label="框内原文，左右键选符号，按住 Shift 扩展" aria-describedby="detail-help"
          @pointerdown.prevent="down" @pointermove="move($event)" @pointerup="move($event,true)"
          @pointercancel="abort" @lostpointercapture="abort" @pointerleave="hover=undefined" @keydown="key" />
        <i v-for="child in children" :key="child.id" class="existing" :style="detailStyle(area,child.theory.area!)"/>
        <i v-if="hover" class="hover" :style="detailStyle(area,hover)" />
        <i v-if="chosen" class="selection" :style="detailStyle(area,chosen)" />
      </div>
    </div>
    <div class="tools">
      <p id="detail-help">{{ glyphs.length ? "点选符号或拖出子表达式，左右键移动，Shift 扩选。" : "拖出子框，按画面位置保存。" }}</p>
      <label v-if="glyphs.length"><input type="checkbox" v-model="snap" @change="hover=undefined">吸附文字</label>
    </div>
    <nav v-if="children.length" aria-label="已有子块">
      <button v-for="child in children" :key="child.id" :disabled="loading" :title="child.label" @click="open(child)">{{ child.label }}</button>
    </nav>
    <form @submit.prevent="save(!!parameter)">
      <label>块名<input v-model="title" type="text" :placeholder="chosen ? hint : '选中后自动填入，可改名'" :disabled="loading" /></label>
      <button v-if="!parameter" type="button" :disabled="!!issue || !chosen || loading" @click="save(true)">绑定参数</button>
      <button type="submit" :disabled="!!issue || !chosen || loading">{{ parameter ? "下一步，点选代码变量" : "添加子块" }}</button>
    </form>
    <p v-if="issue || notice" role="alert">{{ issue || notice }}</p>
  </dialog>
</template>
<style scoped>
.detail-dialog {
  color:var(--ink);background:var(--surface);border:1px solid var(--pair-rule);border-radius:var(--radius-sheet);
  padding:var(--space-5);width:min(736px,92vw);max-height:88vh;box-sizing:border-box;
  box-shadow:0 20px 72px rgb(33 49 77 / 18%);font-size:var(--type-ui);line-height:var(--line-ui);
}
.detail-dialog[open] {display:grid;gap:var(--space-3);}
.detail-dialog::backdrop {background:rgb(24 35 55 / 24%);}
header,form,.breadcrumb,.tools,nav,label {display:flex;align-items:center;gap:var(--space-2);min-width:0;}
header span,.tools {font-size:var(--type-meta);color:var(--muted);}
header button,.tools label {margin-inline-start:auto;}
h2 {margin:0;font-size:var(--type-section);font-weight:600;}
p {margin:0;}
p[role=alert] {color:var(--danger);}
button,input {font:inherit;color:inherit;}
button,input[type=text] {border-radius:var(--radius-control);padding:var(--space-1) var(--space-3);min-height:var(--control-default);box-sizing:border-box;border:1px solid var(--pair-rule);background:var(--surface);}
button {cursor:pointer;}
button:hover:enabled,button[type=submit] {background:var(--accent-soft);color:var(--accent-strong);}
button:disabled {opacity:.45;cursor:default;}
button:focus-visible,input:focus-visible,canvas:focus-visible {outline:2px solid var(--accent);outline-offset:2px;}
.breadcrumb bdi,nav button {min-width:0;text-overflow:ellipsis;white-space:nowrap;overflow:hidden;}
.breadcrumb bdi,form label,input[type=text] {flex:1;}
.tools,nav {flex-wrap:wrap;}
nav {max-height:92px;overflow:auto;}
nav button {max-width:20em;}
.detail-stage {padding:var(--space-5) var(--space-3);display:grid;grid-template-columns:minmax(0,1fr);place-items:center;background:var(--rail-surface);border-radius:var(--radius-group);min-height:76px;}
.detail-image {position:relative;min-width:0;display:block;max-width:100%;}
canvas {width:100%;height:100%;display:block;position:absolute;inset:0;cursor:crosshair;touch-action:none;user-select:none;background:white;}
.detail-image i {position:absolute;pointer-events:none;box-sizing:border-box;}
.existing {border:1px dashed var(--pair-highlight);}
.hover,.selection {background:rgb(78 102 229 / 12%);outline:1px solid var(--pair-highlight);}
.selection {background:rgb(78 102 229 / 20%);outline-width:1.5px;}
</style>
