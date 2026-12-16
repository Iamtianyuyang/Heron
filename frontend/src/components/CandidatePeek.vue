<script setup lang="ts">
import {computed,inject,onMounted,onBeforeUnmount,ref,shallowRef,watch,nextTick} from "vue";
import {ResearchAgentKey} from "../composables/useResearchAgent";
import {BridgeKey} from "../lib/bridge";
import type {FrameRect} from "../lib/regionFrames";
import type {TheoryLinksView} from "../lib/types";
import {candidateBatch,candidatePacket,type Suggestion} from "../lib/candidateReview";

const props=defineProps<{
  region:string|null;
  paper:string|null;
  source:string|null;
  view:TheoryLinksView|null;
  pane:HTMLElement|null;
  frame?:FrameRect;
  paused:boolean;
  dirty:(path:string)=>boolean;
}>();
const emit=defineEmits<{review:[]}>();
const agent=inject(ResearchAgentKey,null);
const app=inject(BridgeKey)!;
const session=agent?.state;
const entry=shallowRef<Suggestion>();
const box=ref<HTMLElement>();
const geometry=ref<{left:number;top:number;width:number;path:string}>();
const ready=computed(()=>!!session?.packet&&session.display==="peek"&&!session.away&&
  !!props.region&&props.region===session.origin?.regionId&&session.origin.paper===props.paper&&
  !!props.view&&props.view.hash===session.origin.hash&&!props.paused&&!!props.frame);
const end=computed(()=>entry.value?entry.value.start+entry.value.excerpt.split(/\r\n?|\n/).length-1:0);

function close(){agent?.moveOn();}
function activity(event:Event){
  if(!session?.origin||session.away)return;
  const target=event.target;
  if(target instanceof Element&&target.closest("dialog[open]"))return;
  if(event instanceof KeyboardEvent){
    if(event.key==="Escape"&&entry.value){
      close();
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    if(["Control","Alt","Shift","Meta","Tab"].includes(event.key))return;
  }
  if(target instanceof Element&&target.closest("[data-candidate-preview]"))return;
  if(target instanceof Element&&target.closest(".reading-desk"))close();
}
const events=["pointerdown","wheel","beforeinput","keydown","touchstart"];
onMounted(()=>{
  for(const event of events)document.addEventListener(event,activity,true);
  window.addEventListener("blur",close);
});
onBeforeUnmount(()=>{
  for(const event of events)document.removeEventListener(event,activity,true);
  window.removeEventListener("blur",close);
});
watch([()=>props.paper,()=>props.source,()=>props.region],close);
function position(){
  const pane=props.pane,rect=props.frame;
  if(!entry.value||!pane||!rect||!box.value||!ready.value)return;
  const left=pane.offsetLeft+12;
  const width=Math.min(pane.clientWidth-24,840);
  if(width<268||pane.clientHeight<260){close();return;}
  const origin=rect.top+rect.height/2;
  const top=Math.max(42,Math.min(origin-28,pane.clientHeight-box.value.offsetHeight-12));
  const start=Math.min(rect.right,left-8),finish=top+28;
  const bend=Math.max(6,(left-start)/2);
  geometry.value={left,top,width,path:`M${start} ${origin} C${start+bend} ${origin},${left-bend} ${finish},${left} ${finish}`};
}
watch([()=>props.frame,()=>props.pane],position,{flush:"post"});
let request=0;
// A passive overlay. Never navigate the workspace, move a selection, switch
// Monaco models, or borrow its scroll position just to display a suggestion.
watch([ready,()=>session?.packet],async()=>{
  const stamp=++request;
  entry.value=undefined;
  geometry.value=undefined;
  if(!ready.value||!props.view||!session)return;
  try{
    const raw=session.packet;
    const data=candidateBatch(raw,props.view)?.groups.find(g=>g.regionId===props.region)
      ??candidatePacket(raw,props.view);
    const candidate=data?.candidates.find(c=>!session.origin?.excluded?.some(p=>c.file.startsWith(p+"/")));
    if(!candidate||data?.regionId!==props.region||props.dirty(candidate.file)||
      props.source&&props.dirty(props.source))return;
    const fresh=await app.loadTheoryLinks?.();
    if(stamp!==request||!ready.value||!fresh||fresh.hash!==props.view.hash)return;
    const text=(await app.readProjectFile(candidate.file)).content.split(/\r\n?|\n/);
    if(stamp!==request||!ready.value||props.dirty(candidate.file))return;
    const quote=candidate.excerpt.replace(/\r\n?/g,"\n");
    const start=candidate.start-1;
    if(text.slice(start,start+quote.split("\n").length).join("\n")!==quote)return;
    entry.value=candidate;
    await nextTick();
    position();
    await nextTick();
    position();
  }catch{/* The review page retains the packet and explains any mismatch. */}
},{immediate:true});
</script>

<template>
  <div v-if="entry&&ready" class="candidate-layer" data-candidate-preview>
    <svg v-if="geometry" aria-hidden="true"><path :d="geometry.path"/></svg>
    <aside ref="box" aria-label="候选预览" :style="geometry?{left:geometry.left+'px',top:geometry.top+'px',width:geometry.width+'px'}:{visibility:'hidden'}">
      <header><strong>候选 · 待确认</strong>
        <span :title="entry.file" dir="rtl"><bdi>{{entry.file}}</bdi></span>
        <code>L{{entry.start}}<template v-if="end!==entry.start">–{{end}}</template></code>
        <button aria-label="收起候选预览" title="收起候选预览 (Esc)" @click="close">×</button>
      </header>
      <pre dir="ltr">{{entry.excerpt}}</pre>
      <footer><p :title="entry.evidence">{{entry.mapping||entry.evidence}}</p>
        <button type="button" @click="close();emit('review')">审阅建议 →</button></footer>
    </aside>
  </div>
</template>

<style scoped>
.candidate-layer,.candidate-layer svg { position:absolute; inset:0; width:100%; height:100%; pointer-events:none; z-index:5; }
.candidate-layer svg { z-index:auto; fill:none; stroke:var(--rail-key); stroke-width:1.5; stroke-dasharray:4 4; }
aside { position:absolute; pointer-events:auto; display:flex; flex-direction:column; background:var(--pair-panel);
  max-height:min(55%,340px); border:1px dashed var(--rail-key); border-radius:var(--radius-group);
  box-shadow:var(--shadow-popover); font-size:var(--type-ui); line-height:var(--line-ui); overflow:hidden; }
header,footer { display:flex; align-items:center; gap:var(--space-2); padding:var(--space-2) var(--space-3); color:var(--pair-ink); }
header { background:var(--rail-active); }
header strong,button { color:var(--rail-key); flex:none; white-space:nowrap; }
header span,footer p { flex:1; overflow:hidden; white-space:nowrap; text-overflow:ellipsis; margin:0; }
pre { margin:0; flex:1; min-height:0; overflow:auto; white-space:pre-wrap; overflow-wrap:anywhere; overscroll-behavior:contain; padding:var(--space-3);
  font:var(--type-code)/var(--line-code) var(--mono); text-align:left; color:var(--pair-ink); }
footer { border-top:1px solid var(--pair-rule); }
button { min-height:var(--control-dense); min-width:var(--control-dense); border:none;
  background:transparent; border-radius:var(--radius-control); font-size:var(--type-ui); }
button:hover,button:focus-visible { background:var(--rail-choice); }
</style>
