<script setup lang="ts">
import { computed,ref,shallowRef,watch } from "vue";
import type { Paper } from "../lib/paperLibrary";
import type { TheoryRegion } from "../lib/types";
import { resolveQuoteUnique,type TheorySelection } from "../lib/theoryAnchors";
import { regionTone } from "../lib/regionColors";
import { areaRect } from "../lib/blockDrawing";
import { pageTexts,changeBoxes,type DiffSpan } from "../lib/editionDiff";
import LibraryBlocks from "./LibraryBlocks.vue";
import PdfReader from "./PdfReader.vue";

const props=defineProps<{paper:Paper;data:string;active?:string;current?:boolean;editable?:boolean;differences?:DiffSpan[]}>();
const emit=defineEmits<{page:[n:number];selection:[s:TheorySelection];area:[card?:TheoryRegion];notice:[s:string]}>();
const reader=ref<InstanceType<typeof PdfReader>>();
const tools=ref<InstanceType<typeof LibraryBlocks>>();
const pages=shallowRef<HTMLElement[]>([]);
const page=ref(1);
const zoom=ref<HTMLElement>();
const ready=computed(()=>!!reader.value?.textReady&&pages.value.length===props.paper.pages);
const texts=computed(()=>ready.value?pageTexts(pages.value):[]);
const edits=computed(()=>{
  const sheet=pages.value[page.value-1];
  if(!sheet||!ready.value||!props.differences?.length)return;
  return {sheet,boxes:changeBoxes(sheet,props.differences)};
});
const container=computed(()=>ready.value?pages.value[0]?.parentElement:null);
const highlighted=computed(()=>props.paper.cards.filter(c=>!c.theory.area&&!c.muted)
  .map(c=>({id:c.id,tone:regionTone(c.id,c.color),start:c.theory.start,end:c.theory.end})));
const outline=shallowRef<{page:HTMLElement;style:Record<string,string>}>();
const draft=shallowRef<TheoryRegion[]>([]);
const temporary=computed(()=>({...props.paper,cards:draft.value}));
const revision=ref(0);
function reset(){
  tools.value?.setMode(false);
  outline.value=undefined;
  draft.value=[];
  revision.value++;
}
async function draw(_prior:TheoryRegion[],next:TheoryRegion[]){
  const card=next.at(-1);
  if(card?.theory.area?.digest&&card.theory.area.digest!==props.paper.id)throw new Error("位置与论文不符。");
  outline.value=undefined;
  draft.value=card?[{...card,parentId:null}]:[];
  emit("area",draft.value[0]);
  tools.value?.setMode(false);
}
function jump(n:number) {
  if(!Number.isSafeInteger(n)||n<1||n>props.paper.pages)return;
  reader.value?.scrollToPageNumber(n);
}
function locate(c:TheoryRegion,candidate=false){
  outline.value=undefined;
  const root=container.value;
  if(!ready.value||!root)return;
  reader.value?.setSelectedRegion(c.id);
  const rect=c.theory.area;
  if(rect&&rect.digest!==props.paper.id)return;
  const start=resolveQuoteUnique(root,c.theory.start)?.range;
  const page=start?.startContainer.parentElement?.closest<HTMLElement>(".pdf-page");
  const target=rect?pages.value[rect.page-1]:page;
  if(!target)return;
  const bounds=target.getBoundingClientRect();
  const anchor=page===target&&start?start.getBoundingClientRect():rect?areaRect(rect,bounds):undefined;
  if(!anchor)return;
  if(candidate&&start){
    const end=resolveQuoteUnique(root,c.theory.end)?.range;
    if(end&&target.contains(end.endContainer)){
      const block=start.cloneRange();
      block.setEnd(end.endContainer,end.endOffset);
      const r=block.getBoundingClientRect();
      if(r.height>0&&r.width>0)outline.value={page:target,style:{left:(r.left-bounds.left-3)+"px",
        top:(r.top-bounds.top-2)+"px",width:(r.width+6)+"px",height:(r.height+4)+"px"}};
    }
  }
  const line=Math.round((root.parentElement?.clientHeight??420)*.2);
  reader.value?.scrollToPageNumber(Number(target.dataset.page)+1,Math.max(0,anchor.top-bounds.top-line));
}
function setPage(n:number){page.value=n;emit("page",n);}
function select(s:TheorySelection|null){
  if(s&&props.editable){
    if(draft.value.length)reset();
    outline.value=undefined;
    emit("selection",s);
  }
}
watch(pages,()=>{outline.value=undefined;});
watch(()=>props.active,id=>reader.value?.setSelectedRegion(id??null));
defineExpose({container,texts,ready,locate,jump,reset});
</script>

<template>
  <section class="edition-page" :class="current?'edition-new':'edition-old'">
    <header>
      <strong>{{current?'新版':'旧版'}}</strong>
      <span :title="paper.title+' · '+paper.name">{{paper.edition||paper.name}}</span>
      <label><input type="number" :aria-label="(current?'新':'旧')+'版页码'" min="1" :max="paper.pages"
        :value="page" @change="jump(($event.target as HTMLInputElement).valueAsNumber)"> / {{paper.pages}}</label>
    </header>
    <PdfReader ref="reader" :name="paper.title" :data="data" :regions="highlighted" :zoom-target="zoom"
      @selection="select" @surfaces="pages=$event" @page="setPage($event.page)" />
    <Teleport v-if="edits" :to="edits.sheet">
      <div v-for="(box,i) in edits.boxes" :key="i" class="edition-mark" :class="{'is-new':current}"
        :style="{left:box.left+'px',top:box.top+'px',width:box.width+'px',height:box.height+'px'}" aria-hidden="true" />
    </Teleport>
    <Teleport v-if="outline" :to="outline.page"><div class="candidate-range" :style="outline.style"/></Teleport>
    <footer>
      <LibraryBlocks :paper="paper" :pages="pages" :active="active||''" disabled :visible="false" :save="async()=>{}" />
      <LibraryBlocks v-if="editable" :key="revision" ref="tools" :paper="temporary" :pages="pages" :active="draft[0]?.id??''"
        :disabled="!ready" visible :save="draw" @notice="emit('notice',$event)" />
      <div ref="zoom"/>
    </footer>
  </section>
</template>
<style scoped>
.edition-page { display:flex; flex-direction:column; min-width:0; min-height:0; }
.edition-mark { position:absolute; pointer-events:none; z-index:2; border-radius:2px;
  background:color-mix(in srgb,var(--warning,#cc8435) 22%,transparent); border-bottom:1px solid var(--warning,#cc8435); }
.edition-mark.is-new { background:color-mix(in srgb,var(--frame-indigo) 20%,transparent); border-color:var(--frame-indigo); }
.candidate-range { position:absolute; z-index:3; pointer-events:none; border-radius:var(--radius-control);
  border:1px dashed var(--frame-indigo); background:color-mix(in srgb,var(--frame-indigo) 10%,transparent); }
.edition-page :deep(.theory-region-mark.is-selected){ box-shadow:none; }
.edition-page :deep(.pdf-shell){ min-height:0; flex:1; }
.edition-old { border-right:1px solid var(--line); }
header,footer { display:flex; gap:var(--space-2); padding:0 var(--space-3); align-items:center; color:var(--muted);
  min-height:var(--bar-pane); font-size:var(--type-meta); }
header { background:var(--shell); border-bottom:1px solid var(--line); }
header strong { flex:none; color:var(--ink); }
header span { flex:1; overflow:hidden; white-space:nowrap; text-overflow:ellipsis; }
header label { flex:none; font-family:var(--mono); }
input { font:inherit; width:6ch; color:var(--ink); background:var(--surface); border:1px solid var(--line-strong);
  border-radius:var(--radius-control); min-height:var(--control-default); text-align:center; }
footer { flex-wrap:wrap; justify-content:flex-end; border-top:1px solid var(--line); }
footer :deep(.library-drawing){ margin-right:auto; }
</style>
