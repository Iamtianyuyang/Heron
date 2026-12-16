<script setup lang="ts">
import {computed, onMounted, ref, watch} from "vue";
import type {Paper} from "../lib/paperLibrary";
import {quoteHash,type TheorySelection,type QuoteSnapshot} from "../lib/theoryAnchors";
import type {TheoryQuoteAnchor} from "../lib/types";
import {noteMarkdown,type PaperNote} from "../lib/paperNotebook";
import {download,localResearch} from "../lib/researchStore";
import MarkdownView from "./MarkdownView.vue";
const props=defineProps<{paper:Paper;selection?:TheorySelection|null}>();
const emit=defineEmits<{quote:[anchor:TheoryQuoteAnchor]; pending:[value:boolean]}>();
const selectedQuote=ref<{start:QuoteSnapshot;page:number}>();
async function go(anchor?:QuoteSnapshot) {
  if (anchor) emit("quote",{...anchor,hash:await quoteHash(anchor.text)});
}
let saved:PaperNote | undefined;
const note=ref<PaperNote>({title:props.paper.title,text:"",terms:[]});
const key=["paper-note",props.paper.id];
const ready=ref(false),status=ref("正在读取…"),preview=ref(false);
const symbol=ref(""),meaning=ref(""),variable=ref(""),dimensions=ref(""),scope=ref(""),query=ref("");
const entries=computed(()=>note.value.terms.filter(t=>[t.symbol,t.variable,t.meaning,t.scope].join(" ").toLowerCase().includes(query.value.trim().toLowerCase())));
const markdown=computed(()=>noteMarkdown(note.value,props.paper));
let seq=0;
let writing=Promise.resolve();
onMounted(async()=>{
  try {
    saved=await localResearch.get<PaperNote>("writing",key);
    if(saved)note.value=structuredClone(saved);
    ready.value=true;
    status.value=saved?"已载入本机笔记":"仅保存在本机论文库";
  }catch {status.value="无法读取本机笔记，未覆盖。";}
});
watch(note,()=>{
  if (!ready.value) return;
  const id=++seq;
  const copy=JSON.parse(JSON.stringify(note.value));
  status.value="正在保存…";
  emit("pending",true);
  writing=writing.then(async()=>{
    if (id!==seq) return;
    try {
      if (!await localResearch.putIfCurrent("writing",key,saved,copy)) {
        status.value="另一窗口已更改笔记。请先导出当前草稿，再打开论文库比较。";
        return;
      }
      saved=copy;
      if (id===seq)status.value="已保存在本机";
    }catch{status.value="未能保存，请先导出 Markdown。";}
    finally { if (id===seq) emit("pending",false); }
  });
},{deep:true,flush:"sync"});
function append(text:string) {
  note.value.text+=(note.value.text?"\n\n":"")+text;
  preview.value=false;
}
function recordTerm() {
  if (!symbol.value.trim() || !meaning.value.trim()) return;
  note.value.terms.unshift({id:crypto.randomUUID(),paper:props.paper.id,ids:[],symbol:symbol.value.trim(),
    scope:scope.value.trim()||"本文",meaning:meaning.value.trim(),variable:variable.value.trim(),
    dimensions:dimensions.value.trim(),anchor:selectedQuote.value?.start,page:selectedQuote.value?.page??props.paper.page});
  selectedQuote.value=undefined;
  symbol.value=meaning.value=variable.value=dimensions.value=scope.value=query.value="";
}
function exportNote() {
  download(new Blob([markdown.value+"\n"],{type:"text/markdown"}),"heron-notes-"+props.paper.id.slice(0,12)+".md");
}
async function flush() {
  await writing;
  if (!ready.value || seq > 0 && JSON.stringify(saved)!==JSON.stringify(note.value)) throw new Error(status.value);
}
defineExpose({markdown,ready,flush});
</script>
<template>
  <section class="paper-notebook">
    <p role="status">{{ status }}</p>
    <template v-if="ready">
      <label v-if="!preview">笔记标题<input v-model="note.title" maxlength="200"></label>
      <button @click="preview=!preview">{{preview?'编辑':'预览'}}</button>
      <button @click="exportNote">导出 Markdown</button>
      <MarkdownView v-if="preview" :source="markdown" />
      <textarea v-else v-model="note.text" aria-label="论文笔记" rows="9" maxlength="150000" placeholder="用 Markdown 和 LaTeX 写推导"></textarea>
      <div v-if="!preview">
      <button :disabled="!selection" @mousedown.prevent @click="selection&&append('> '+selection.quote.text+'\n\n第 '+paper.page+' 页')">引用选区</button>
      <details v-if="paper.cards.length">
        <summary>插入卡片文本</summary>
        <button v-for="card in paper.cards" :key="card.id" @click="append('## '+card.label+'\n\n'+card.summary)">{{card.label}}</button>
      </details>
      <h3>符号词典</h3>
      <button :disabled="!selection" @mousedown.prevent @click="selection && (selectedQuote={start:selection.start,page:paper.page})">用选区定位释义</button>
      <blockquote v-if="selectedQuote">{{selectedQuote.start.text}} <button @click="selectedQuote=undefined">取消定位</button></blockquote>
      <details>
        <summary>添加释义</summary>
        <form @submit.prevent="recordTerm">
          <label>符号<input v-model="symbol" required maxlength="120"></label>
          <label>变量<input v-model="variable" maxlength="120"></label>
          <label>维度<input v-model="dimensions" maxlength="120"></label>
          <label>作用范围<input v-model="scope" placeholder="本文或章节" maxlength="120"></label>
          <label>含义与推导<textarea v-model="meaning" required maxlength="5000"></textarea></label>
          <p>第 {{selectedQuote?.page??paper.page}} 页{{selectedQuote?' · 包含所选原文':''}}</p>
          <button>记录释义</button>
        </form>
      </details>
      <input v-if="note.terms.length" type="search" v-model="query" aria-label="检索符号或变量" placeholder="符号、变量、释义">
      <article v-for="t in entries" :key="t.id">
        <strong>{{t.symbol}}　{{t.variable}}　{{t.dimensions}}</strong>
        <p>{{t.scope}} · 第 {{t.page}} 页</p>
        <p>{{t.meaning}}</p>
        <button v-if="t.anchor" @click="go(t.anchor)">回到原文 ↗</button>
      </article>
      </div>
    </template>
  </section>
</template>
<style scoped>
.paper-notebook { font-size:var(--type-ui);overflow-wrap:anywhere; }
label, article { display:grid; gap:var(--space-1); margin-block:var(--space-2); }
article { padding-block:var(--space-2);border-top:1px solid var(--line); }
h3 { font-size:var(--type-label); }
input,textarea { width:100%; box-sizing:border-box; font:inherit; padding:var(--space-2); line-height:var(--line-ui); border-radius:var(--radius-control); border:1px solid var(--line-strong); color:var(--ink); background:var(--surface); }
button,summary { padding:var(--space-2); font:inherit; border:0; background:transparent; cursor:pointer; color:var(--accent-strong); min-height:var(--control-default); }
button:hover:enabled { background:var(--accent-soft);border-radius:var(--radius-control); }
button:disabled { opacity:.5;cursor:default; }
p { font-size:var(--type-meta);line-height:var(--line-ui);color:var(--muted);margin-block:var(--space-1); }
</style>
