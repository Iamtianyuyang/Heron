<script setup lang="ts">
import {computed,inject,nextTick,onBeforeUnmount,ref,shallowRef,watch} from "vue";
import {WorkspaceKey} from "../composables/useWorkspace";
import {BridgeKey} from "../lib/bridge";
import {errorMessage} from "../lib/errors";
import {scanPaper,scanSources,currentSelection,occurrenceRange,
  type PaperOccurrence,type SourceOccurrence,type SourceReport} from "../lib/symbolOccurrences";
import {basename} from "../lib/files";
import type {Definition} from "../lib/matchTable";
import type {CodeSelection,TheoryLink} from "../lib/types";

const props=defineProps<{term:Definition;links:TheoryLink[];hasDraft:(path:string)=>boolean}>();
const emit=defineEmits<{locate:[hit:PaperOccurrence];source:[selection:CodeSelection]}>();
const bridge=inject(BridgeKey)!;
const {state}=inject(WorkspaceKey)!;
const project=state.project!;
const expanded=ref(false),busy=ref(false),error=ref(""),progress=ref("");
const mode=ref<"paper"|"source">("paper"),filter=ref(""),count=ref(12);
const pages=shallowRef<ReturnType<typeof scanPaper>>();
const sources=shallowRef<SourceReport>();
const paperRows=computed(()=>pages.value?.hits??[]);
const sourceRows=computed(()=>sources.value?.hits??[]);
const token=computed(()=>props.term.variable||props.term.symbol);
let request=0;
const waiting=ref(false);
function inspectPaper(){
  const doc=root();
  if(!doc||(doc.matches(".pdf-pages")&&!doc.closest(".pdf-reader[data-text-ready=true]"))){
    waiting.value=true;
    return;
  }
  pages.value=scanPaper(doc,props.term.symbol);
  waiting.value=false;
}
function ready(){
  if(!waiting.value)return;
  const ticket=request;
  void nextTick(()=>{
    if(!waiting.value||!current(ticket))return;
    try{inspectPaper();}catch(e){error.value=errorMessage(e);}
  });
}
const current=(ticket:number)=>request===ticket&&state.project?.root===project.root&&state.theoryPath===props.term.paper;
const root=()=>document.querySelector<HTMLElement>(".desk-content .theory-scroll :is(.doc-markdown,.pdf-pages)");
function reset(){
  window.removeEventListener("pdf-text-ready",ready);
  waiting.value=false;
  ++request;
  expanded.value=busy.value=false;
  pages.value=sources.value=undefined;
  filter.value=progress.value=error.value="";
  count.value=12;mode.value="paper";
}
watch(()=>props.term,reset);
watch([mode,filter],()=>count.value=12);
onBeforeUnmount(reset);
async function find(){
  reset();
  const ticket=request;
  expanded.value=busy.value=true;
  try{
    if(!current(ticket))throw new Error("请回到原文再查。");
    window.addEventListener("pdf-text-ready",ready);
    inspectPaper();
    const results=await scanSources(bridge,project,token.value,props.hasDraft,
      ()=>current(ticket),(i,n)=>progress.value="正在查找源码 "+(i+1)+" / "+n,
      props.links.filter(l=>l.regionId&&props.term.ids.includes(l.regionId)).map(l=>l.code.path));
    if(!current(ticket))return;
    sources.value=results;
    if(!waiting.value&&!paperRows.value.length&&sourceRows.value.length)mode.value="source";
  }catch(e){if(current(ticket))error.value=errorMessage(e);}
  finally{if(ticket===request)busy.value=false;}
}
const rows=computed(()=>{
  const items:(PaperOccurrence|SourceOccurrence)[]=mode.value==="paper"?paperRows.value:sourceRows.value;
  const text=filter.value.trim().toLowerCase();
  return text?items.filter(hit=>[hit.before+hit.token+hit.after,"page" in hit?"第 "+hit.page+" 页":hit.selection.path]
    .some(label=>label.toLowerCase().includes(text))):items;
});
async function open(hit:PaperOccurrence|SourceOccurrence){
  const ticket=request;
  const changed="位置或内容已变化，请重新查找。";
  error.value="";
  try{
    if(!current(ticket))throw new Error(changed);
    if("selection" in hit){
      const selection=await currentSelection(bridge,project.root,hit,props.hasDraft);
      if(!current(ticket))return;
      if(!selection)throw new Error(changed);
      emit("source",selection);
    }else{
      const doc=root();
      if(!doc||!occurrenceRange(doc,hit))throw new Error(changed);
      emit("locate",hit);
    }
  }catch(e){if(ticket===request)error.value=errorMessage(e);}
}
</script>
<template>
  <div class="term-locations">
    <button :aria-expanded="expanded" @click="expanded?reset():find()">{{expanded?"收起使用位置":"查找全文与源码"}}</button>
    <section v-if="expanded" aria-label="使用位置">
      <header>
        <button :aria-pressed="mode==='paper'" @click="mode='paper'">原文 {{term.symbol}} · {{waiting?"读取中":paperRows.length}}{{pages?.truncated?'+':''}}</button>
        <button :aria-pressed="mode==='source'" @click="mode='source'">源码 {{token}} · {{sourceRows.length}}{{sources?.truncated?'+':''}}</button>
        <input v-model="filter" type="search" placeholder="在结果中筛选" aria-label="在结果中筛选" />
        <button v-if="busy" @click="reset">取消查找</button>
        <button v-else @click="find">重新查找</button>
      </header>
      <p v-if="error" role="alert">{{error}}</p>
      <p v-if="busy" role="status">{{progress}}</p>
      <small v-else>
        <template v-if="mode==='paper'&&pages">文字层 {{pages.readable}} / {{pages.total}} 页。{{pages.truncated?"仅列前 5000 处。":""}}</template>
        <template v-if="mode==='source'&&sources">检查 {{sources.examined}} 份已保存源码。{{sources.omitted?"跳过 "+sources.omitted+" 份草稿、大文件或不可读文件。":""}}{{sources.treeLimited?"项目树不完整。":""}}{{sources.truncated?"仅列前 5000 处。":""}}</template>
        同名用法供核对，不会自动沿用释义或新增连线。
      </small>
      <p v-if="mode==='paper'&&waiting">正在读取论文文字层，可先查看源码。</p>
      <p v-else-if="!rows.length&&!busy">没有匹配的位置。</p>
      <button v-for="(hit,index) of rows.slice(0,count)" :key="index" class="occurrence"
        :title="'page' in hit?'第 '+hit.page+' 页':hit.selection.path" @click="open(hit)">
        <span v-if="'page' in hit">第 {{hit.page}} 页</span>
        <span v-else>{{basename(hit.selection.path)}} · L{{hit.selection.startLine}}</span>
        <code>{{hit.before}}<mark>{{hit.token}}</mark>{{hit.after}}</code>
      </button>
      <button v-if="count<rows.length" @click="count+=24">更多位置 · 余 {{rows.length-count}} 处</button>
    </section>
  </div>
</template>
<style scoped>
.term-locations {margin-block:var(--space-2);}
section {margin-top:var(--space-2);border-block:1px solid var(--line);padding-block:var(--space-3);}
header {display:flex;align-items:center;flex-wrap:wrap;gap:var(--space-2);}
header input {min-width:0;max-width:100%;flex:1 1 150px;}
button[aria-pressed=true],mark {background:var(--accent-soft); color:var(--accent);}
mark {font-weight:700;}
small {display:block;margin-block:var(--space-2);}
p[role=alert] {color:var(--danger);}
button.occurrence {display:grid;grid-template-columns:minmax(90px,25%) minmax(0,1fr);gap:var(--space-2);
  width:100%;border:0;border-radius:0;border-top:1px solid var(--line);padding:var(--space-2);text-align:left;
  white-space:normal;color:var(--ink);font:inherit;line-height:1.55;}
.occurrence span {color:var(--accent);overflow-wrap:anywhere;}
.occurrence code {overflow-wrap:anywhere;white-space:pre-wrap;line-height:inherit;}
</style>
