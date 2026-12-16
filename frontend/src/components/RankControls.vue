<script setup lang="ts">
import {computed,inject,onMounted,ref,watch} from "vue";
import {ResearchAgentKey} from "../composables/useResearchAgent";
const props=defineProps<{query:string;request?:string;inline?:boolean}>();
const {ai,knowledge}=inject(ResearchAgentKey)!;
const {view,run}=ai;
const feature=computed(()=>view.settings.features.semantic);
const external=computed(()=>feature.value.provider==="openai");
const plan=computed(()=>view.plan?.query===props.query.trim()&&view.plan.requestId===(props.request??"")?view.plan:undefined);
const connect=ref(false),directory=ref(false);
const matches=()=>!props.request||knowledge.canRank(props.request);
const scope=()=>knowledge.connection();
watch(plan,()=>{connect.value=directory.value=false;});
watch(directory,v=>{if(!v)connect.value=false;});
onMounted(()=>void run(ai.ensure));
function confirm(){
  const request=props.request;
  const path=connect.value?scope():"";
  void run(()=>ai.confirm(directory.value,path,()=>!request||knowledge.canRank(request)));
}
async function select(event:Event){
  const name=(event.target as HTMLSelectElement).value;
  await run(()=>ai.setModel("ranking",name));
}
</script>
<template>
  <section class="rank-control">
    <p v-if="!feature.enabled">语义检索已关闭。可在「AI 能力」中恢复，关键词和关联查找仍可用。</p>
    <template v-else>
      <p>只处理已明确共享给本项目的卡片标题和正文。最多 160 张。模型排序与分享权限独立。</p>
      <template v-if="!external">
        <button :disabled="view.loading||view.running" @click="run(ai.discover)">检查本机 Ollama 模型</button>
        <p v-if="view.models&&!view.models.length">未发现本机模型，关键词查找仍可用。</p>
        <label v-if="view.models?.length" class="study-field">本机排序模型
          <select :value="view.settings.ranking?.name??''" :disabled="view.loading||view.running" @change="select">
            <option value="" disabled>选择模型</option>
            <option v-for="m in view.models" :key="m.name" :value="m.name">{{m.name}}</option>
          </select>
        </label>
        <p v-else-if="view.settings.ranking">本机 · {{view.settings.ranking.name}}</p>
      </template>
      <template v-else>
        <p>外部服务 · OpenAI text-embedding-3-small。会发送检索词及待处理的卡片标题与正文，可能产生费用。</p>
        <button v-if="view.secretReady" @click="ai.forget">断开外部服务</button>
        <template v-else>
          <p>选择私人目录下单独存放 API 密钥的文本文件。此步骤不发送材料。关闭项目后需重新选择。</p>
          <button :disabled="view.loading" @click="run(ai.credentialDialog)">选择密钥文件…</button>
        </template>
      </template>
      <label v-if="!inline" class="option"><input type="checkbox" :checked="view.settings.cache" :disabled="view.loading||view.running"
        @change="run(()=>ai.cache(($event.target as HTMLInputElement).checked))">在本机保留向量索引</label>
      <p v-if="view.settings.cache&&!inline">索引含向量和内容摘要，按项目、知识库及模型隔离。文本模型排序不建索引。</p>
      <div v-if="view.authorization" class="rank-scope">
        <strong>{{view.authorization.provider}} · 目录处理已开启</strong>
        <p>剩余 {{view.authorization.allowance}} 次，至 {{new Date(view.authorization.expires).toLocaleTimeString()}}。{{view.authorization.connection?'包含当前 MCP 连接。':'仅本人主动检索。'}}</p>
        <button @click="ai.revoke">撤销目录处理授权</button>
      </div>
      <p v-if="view.preparing||view.running" role="status">{{view.progress||"正在核对处理范围…"}}</p>
      <button v-if="view.preparing||view.running" @click="ai.cancel">停止后续处理</button>
      <button v-else-if="!plan" :disabled="view.loading||!query.trim()||!matches()||(external?!view.secretReady:!view.settings.ranking)"
        @click="ai.prepare(query,request,scope())">{{view.authorization&&!request?"按目录授权检索":"预览排序范围"}}</button>
      <div class="rank-scope" v-else>
        <strong>{{plan.provider}} · {{plan.rows.length}} 张</strong>
        <p>{{plan.label}}</p>
        <p>检索词 · {{plan.query}}</p>
        <div class="rank-list">
          <div v-for="r in plan.rows" :key="r.id"><b>{{r.title}}</b><div>{{r.text}}</div></div>
        </div>
        <label v-if="plan.location" class="option"><input type="checkbox" v-model="directory">允许按此目录自动处理</label>
        <template v-if="directory">
          <p>仅限本项目、本目录、上述内容和服务。后续检索词将一并处理，30 分钟内最多 10 次，包含本次。关闭项目或卡片变化后重新确认。</p>
          <label class="option" v-if="scope()&&scope()===plan.connection"><input type="checkbox" v-model="connect">
            包含已授权目录检索的 {{knowledge.view.name}} 提交的检索词</label>
          <p v-if="connect">该客户端可自动发起处理并读取命中的标题和正文。</p>
        </template>
        <button class="primary-button" :disabled="view.loading||!matches()||directory&&!!request&&!connect"
          @click="confirm">{{directory?"授权并检索":external?"确认本次外发":"确认在本机检索"}}</button>
        <button @click="ai.cancel">取消</button>
      </div>
      <p v-if="!view.running&&view.progress" role="status">{{view.progress}}</p>
      <p v-if="view.problem" role="alert">{{view.problem}}</p>
      <p v-if="inline&&view.issue" role="alert">{{view.issue}}</p>
    </template>
  </section>
</template>
<style scoped>
.rank-control {overflow-wrap:anywhere;}
.rank-control select {width:100%;min-width:0;}
.rank-control p {margin-block:var(--space-2);}
.rank-scope {background:var(--accent-soft);padding:var(--space-3);margin-block:var(--space-3);border-radius:var(--radius-control);}
.rank-list {background:var(--surface);max-height:24vh;overflow:auto;padding-inline:var(--space-2);margin-block:var(--space-2);white-space:pre-wrap;}
.rank-list>div {padding-block:var(--space-2);border-bottom:1px solid var(--line);}
.option {display:flex;gap:var(--space-1);align-items:baseline;margin-block:var(--space-2);}
.option input {accent-color:var(--accent);width:auto;}
[role=alert] {color:var(--danger);}
</style>

