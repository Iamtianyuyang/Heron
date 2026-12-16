<script setup lang="ts">
import { computed,inject,nextTick,onBeforeUnmount,ref,shallowRef,watch } from "vue";
import {WorkspaceKey} from "../composables/useWorkspace";
import {BridgeKey} from "../lib/bridge";
import {isCodePath} from "../lib/codeRoots";
import {basename,isTextPath} from "../lib/files";
import {digest} from "../lib/researchStore";
import {errorMessage} from "../lib/errors";
import type {CodeAnchor} from "../lib/types";
import type {TheorySelection} from "../lib/theoryAnchors";
import type {Reference} from "../lib/writing";
import {fencedCode,moveCaret,paneKey,resolveExcerpt,restorePane,storePane} from "../lib/writingLocation";
import PdfReader from "./PdfReader.vue";
import MarkdownView from "./MarkdownView.vue";

const props=defineProps<{kind:"paper"|"code";doc:string;path:string;enabled:boolean;target?:{ref:Reference;link?:CodeAnchor}}>();
const emit=defineEmits<{insert:[reference:Reference];drag:[reference?:Reference];notice:[message:string];choose:[path:string]}>();
const bridge=inject(BridgeKey)!;
const {state}=inject(WorkspaceKey)!;
const root=state.project!.root;
const files=computed(()=>props.kind==="paper"?state.theoryPaths:
  state.tree?.entries.filter(e=>e.kind==="file"&&isCodePath(e.path,state.project?.codeRoots)&&isTextPath(e.path)).map(e=>e.path)??[]);
const fallback=computed(()=>props.kind==="paper"?state.theoryPath:state.file?.path);
const path=computed(()=>[props.path,fallback.value,files.value[0]].find(p=>p&&files.value.includes(p))??"");
const binary=shallowRef("");
const doc=ref("");
const version=ref("");
const loaded=ref(false);
const loading=ref(false);
const problem=ref("");
const currentPage=ref(1);
const code=ref<HTMLTextAreaElement>();
const text=ref<HTMLElement>();
const reader=ref<InstanceType<typeof PdfReader>>();
const excerpt=shallowRef<Reference>();
let generation=0;
const offsetKey=computed(()=>paneKey(root,props.doc,props.kind,path.value));
const keep=()=>storePane(code.value??text.value,offsetKey.value);
const activeLink=computed(()=>props.target?.ref.path===path.value?props.target:undefined);
const inPdf=computed(()=>path.value.toLowerCase().endsWith(".pdf"));
function navigateCode(e:KeyboardEvent){
  const el=code.value;
  if(!el||e.isComposing||e.altKey)return;
  const {selectionStart:start,selectionEnd:end,selectionDirection:direction}=el;
  const next=moveCaret(el.value,direction==="backward"?end:start,direction==="backward"?start:end,
    e.key,e.shiftKey,e.ctrlKey||e.metaKey);
  if(!next)return;
  e.preventDefault();
  e.stopPropagation();
  const {anchor,focus}=next;
  el.setSelectionRange(Math.min(anchor,focus),Math.max(anchor,focus),focus<anchor?"backward":"forward");
  const row=el.value.slice(0,focus).split("\n").length-1;
  const line=parseFloat(getComputedStyle(el).lineHeight);
  if(row*line<el.scrollTop)el.scrollTop=row*line;
  if((row+2)*line>el.scrollTop+el.clientHeight)el.scrollTop=(row+2)*line-el.clientHeight;
  if(focus===0||e.key==="Home")el.scrollLeft=0;
  selectCode();
}
function selectCode(){
  const el=code.value;
  if(!el)return;
  const start=el.selectionStart,end=el.selectionEnd;
  const value=el.value.slice(start,end);
  if(!value.trim()||value.length>80000){excerpt.value=undefined;return;}
  const n=el.value.slice(0,start).split("\n").length;
  const last=n+value.trimEnd().split("\n").length-1;
  excerpt.value={id:crypto.randomUUID(),path:path.value,version:version.value,type:"selection",text:fencedCode(value),
    title:basename(path.value)+" · L"+n+(last===n?"":"–"+last),excerpt:{kind:"code",start,end,value}};
}
function selectQuote(selection:TheorySelection|null){
  if(!selection?.quote.text.trim()||!version.value)return;
  const quote=selection.quote;
  excerpt.value={id:crypto.randomUUID(),path:path.value,version:version.value,type:"selection",
    title:basename(path.value)+" · 第 "+currentPage.value+" 页",text:"> "+quote.text.replaceAll("\n","\n> "),
    excerpt:{kind:"pdf",page:currentPage.value,quote}};
}
function locate(){
  const target=activeLink.value;
  if(!target||!loaded.value)return;
  problem.value="";
  if(props.kind==="code"&&code.value){
    const hit=resolveExcerpt(doc.value,target.ref.excerpt,target.link);
    if(!hit){problem.value="无法确认原位置，右侧保留引用时的内容。";return;}
    const el=code.value;
    el.focus({preventScroll:true});
    el.setSelectionRange(hit.start,hit.end);
    const row=el.value.slice(0,hit.start).split("\n").length;
    el.scrollTop=Math.max(0,(row-1)*parseFloat(getComputedStyle(el).lineHeight)-el.clientHeight*.3);
    selectCode();
  }else if(target.ref.excerpt?.kind==="pdf"&&reader.value?.textReady){
    const q=target.ref.excerpt.quote;
    if(version.value!==target.ref.version||!reader.value.uniqueQuote({...q,hash:""})){
      problem.value="原文已变化或有多处匹配，请核对原来的摘录。";
      return;
    }
    void reader.value.scrollToQuote({...q,hash:""});
  }
}
async function load(){
  const file=path.value,token=++generation;
  binary.value=doc.value=problem.value=version.value="";
  loaded.value=false;
  excerpt.value=undefined;
  if(!file){problem.value="当前项目没有可用的文件。";return;}
  const valid=()=>token===generation&&file===path.value&&root===state.project?.root;
  loading.value=true;
  try{
    if(inPdf.value){
      const data=state.theoryBinary?.path===file?state.theoryBinary:await bridge.readProjectBinaryFile?.(file);
      if(!valid())return;
      if(!data||data.path!==file)throw new Error("无法读取原文。");
      binary.value=data.base64;
    }else{
      const result=await bridge.readProjectFile(file);
      if(!valid())return;
      if(result.path!==file)throw new Error("文件已切换。");
      doc.value=result.content.replace(/\r\n?/g,"\n");
      const hash=await digest(new TextEncoder().encode(doc.value).buffer);
      if(!valid())return;
      version.value=hash;
    }
    loaded.value=true;
    await nextTick();
    if(!valid())return;
    restorePane(code.value??text.value,offsetKey.value);
    locate();
  }catch(e){if(valid())problem.value=errorMessage(e);}
  finally{if(token===generation)loading.value=false;}
}
watch(()=>reader.value?.textReady,async ready=>{
  if(!ready)return;
  await nextTick();
  version.value=reader.value?.documentDigest??"";
  locate();
},{flush:"post"});
watch(activeLink,()=>void nextTick(locate));
watch(path,()=>void load(),{immediate:true});
watch(offsetKey,(_,old)=>storePane(code.value??text.value,old),{flush:"sync"});
onBeforeUnmount(()=>{generation++;keep();});
</script>
<template>
  <div class="writing-source">
    <select :value="path" :aria-label="kind==='paper'?'写作参考论文':'写作参考源码'"
      @change="emit('choose',($event.target as HTMLSelectElement).value)">
      <option v-for="p in files" :key="p" :value="p">{{p}}</option>
    </select>
    <p v-if="loading" role="status">正在读取…</p>
    <p v-if="problem" role="status">{{problem}}</p>
    <template v-if="loaded">
      <PdfReader v-if="binary" ref="reader" :name="path" :data="binary" :session-key="offsetKey"
        @page="currentPage=$event.page" @selection="selectQuote"/>
      <textarea ref="code" v-else-if="kind==='code'" readonly class="code-excerpt" :value="doc" spellcheck="false"
        wrap="off" aria-label="只读源码摘录" @keydown="navigateCode" @select="selectCode" @mouseup="selectCode" @keyup="selectCode" @scroll.passive="keep"></textarea>
      <div v-else ref="text" class="paper-text" @scroll.passive="keep"><MarkdownView :source="doc" @click.prevent/></div>
      <div class="clip-actions">
        <button v-if="activeLink" @click="locate">返回引用处</button>
        <button v-if="kind==='code'||binary" class="clip" draggable="true" :disabled="!enabled||!excerpt"
          @dragstart="emit('drag',excerpt)" @dragend="emit('drag')" @click="excerpt&&emit('insert',excerpt)">引用选区</button>
        <span v-if="excerpt">{{excerpt.title}}</span>
      </div>
    </template>
  </div>
</template>
<style scoped>
.writing-source { display:flex; flex-direction:column; gap:var(--space-2); min-height:0; flex:1; }
.writing-source :deep(.pdf-shell), .paper-text,.writing-source .code-excerpt { min-height:0; flex:1; overflow:auto; }
.writing-source select { flex:none; width:100%; text-overflow:ellipsis; }
.study .writing-source textarea.code-excerpt { font:var(--type-code,13px)/1.65 var(--mono); tab-size:4; resize:none; }
.clip-actions { display:flex; align-items:center; gap:var(--space-1); }
.clip-actions span { overflow:hidden; white-space:nowrap; text-overflow:ellipsis; color:var(--muted); font-size:var(--type-meta); }
.clip-actions button { flex:none; }
</style>
