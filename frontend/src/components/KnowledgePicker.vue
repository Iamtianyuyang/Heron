<script setup lang="ts">
import { computed, inject, ref, watch } from "vue";
import {ResearchAgentKey} from "../composables/useResearchAgent";
import RankControls from "./RankControls.vue";
import { localResearch } from "../lib/researchStore";
import type { Paper } from "../lib/paperLibrary";
import { selectKnowledge, selectRelated, shareKnowledge } from "../lib/knowledgeSelection";

const props=defineProps<{root:string;current:string}>();
const emit=defineEmits<{include:[text:string];run:[action:()=>Promise<void>]}>();
const key=["knowledge-mode",props.root];
const strict=ref(false),query=ref(""),picked=ref<string[]>([]),snapshot=ref("");
const papers=ref<Paper[]>([]);
const connection=inject(ResearchAgentKey,null);
const related=ref(false),keepRank=ref(true);
const ranked=computed(()=>{
  const result=connection?.ai.view.result;
  if(!keepRank.value||!result||result.query!==query.value.trim()||result.requestId)return;
  return result.rows.map(row=>{
    const [paper,card]=JSON.parse(row.id);
    return {id:paper+"/"+card,card:row.title,text:row.text,title:row.source};
  });
});
const rows=computed(()=>{
  if (!ranked.value) return (related.value?selectRelated:selectKnowledge)(papers.value,props.root,query.value,picked.value).slice(0,40);
  const pinned=selectKnowledge(papers.value,props.root,"",picked.value);
  return [...pinned,...ranked.value.filter(r=>!picked.value.includes(r.id))].slice(0,40);
});
watch([query,()=>connection?.ai.view.result],()=>keepRank.value=true);
async function load() {
  strict.value=await localResearch.get<boolean>("study",key)??false;
  if (!strict.value) papers.value=await localResearch.list<Paper>("library");
}
watch([picked,query],()=>{snapshot.value="";},{deep:true});
async function change() {
  await localResearch.put("study",key,!strict.value);
  window.dispatchEvent(new Event("heron:knowledge-policy"));
  picked.value=[];papers.value=[];query.value="";
  emit("include","");
  await load();
}
async function prepare() {
  const library=await localResearch.list<Paper>("library");
  const payload=shareKnowledge(library,props.root,picked.value);
  if(snapshot.value===payload){
    emit("include",payload);
    picked.value=[];query.value="";snapshot.value="";
  } else snapshot.value=payload;
}
defineExpose({load});
</script>
<template>
  <details class="knowledge">
    <summary>补充本机资料{{ current?' · 已选内容':'' }}</summary>
    <p>{{ strict?'本任务仅使用项目资料。':'本地查找，结果只对你可见。预览并确认后，所选标题和笔记会附加到下次查找任务。' }}</p>
    <button @click="emit('run',change)">{{ strict?'允许手动选取':'只用项目资料' }}</button>
    <button v-if="current" @click="emit('include','')">移除补充资料</button>
    <template v-if="!strict">
      <label class="study-field">查找论文库卡片<input type="search" v-model="query" placeholder="关键词或标签" maxlength="240"></label>
      <label class="related"><input type="checkbox" v-model="related" @change="keepRank=false">优先显示相邻块和关联版本</label>
      <details v-if="connection" class="local-ai">
        <summary>语义检索 · {{connection.ai.view.settings.features.semantic.provider==="openai"?"外部":"本机"}}</summary>
        <RankControls :query="query" inline/>
      </details>
      <button v-if="ranked" @click="keepRank=false">按相似度排序 · 返回关键词</button>
      <p v-if="query && !rows.length">没有可带入当前项目的匹配卡片。</p>
      <label v-for="row in rows" :key="row.id" class="choice">
        <input type="checkbox" :value="row.id" v-model="picked" :disabled="picked.length>=8 && !picked.includes(row.id)">
        {{row.card}}<small>{{row.title}}</small>
      </label>
      <blockquote v-if="snapshot">{{ snapshot }}</blockquote>
      <button v-if="picked.length" @click="emit('run',prepare)">{{snapshot?'确认加入本次任务':'预览分享内容'}}</button>
    </template>
  </details>
</template>
<style scoped>
summary {cursor:pointer;color:var(--accent-strong);padding-block:var(--space-2);}
.choice {display:block;margin-block:var(--space-2);}
.choice small {display:block;}
.local-ai select {width:100%;min-width:0;}
.local-ai blockquote {white-space:pre-wrap;max-height:180px;overflow:auto;}
</style>
