<script setup lang="ts">
import {computed,inject,onMounted,ref,watch} from "vue";
import {ResearchAgentKey} from "../composables/useResearchAgent";
import {WorkspaceKey} from "../composables/useWorkspace";
import {BridgeKey} from "../lib/bridge";
import {features,featureNames,modelPrompt,providers,type Feature,type Provider} from "../lib/aiPreferences";
import type {TheoryLinksView} from "../lib/types";
import {saveTheoryRegistry} from "../lib/theoryRegistrySave";
import {download} from "../lib/researchStore";
import RankControls from "./RankControls.vue";

const props=defineProps<{view:TheoryLinksView;active?:string|null}>();
const emit=defineEmits<{jump:[id:string];run:[task:()=>Promise<void>,reload:boolean];agent:[]}>();
const connection=inject(ResearchAgentKey)!;
const {ai,state:session}=connection;
const {view:v,run}=ai;
const bridge=inject(BridgeKey)!;
const {state}=inject(WorkspaceKey)!;
const key=computed(()=>v.active);
const mode=computed(()=>v.settings.features[key.value]);
const scope=computed(()=>features[key.value]);
const select=(e:Event)=>(e.target as HTMLSelectElement).value;
const query=computed({
  get:()=>key.value==="semantic"?v.query:v.searchText,
  set:(value:string)=>{if(key.value==="semantic")v.query=value;else v.searchText=value;}
});
const selected=ref(props.active??"");
const cards=computed(()=>props.view.file.regions.filter(r=>!r.muted));
const card=computed(()=>cards.value.find(c=>c.id===selected.value));
const snippet=computed(()=>props.view.file.links.filter(l=>!l.muted&&l.review==="confirmed"&&l.regionId===card.value?.id));
const model=computed(()=>v.settings.text);
const consent=ref("");
const pendingCard=ref("");
const ranking=computed(()=>v.result?.query===query.value.trim()&&!v.result.requestId?v.result:undefined);
const matches=computed(()=>{
  const words=query.value.toLowerCase().trim().split(/\s+/).filter(Boolean);
  return words.length?cards.value.filter(c=>words.every(w=>[c.label,c.summary,c.theory.start.text,c.theory.path]
    .join(" ").toLowerCase().includes(w))).slice(0,120):[];
});
watch([key,mode,()=>v.draft,()=>v.question,()=>v.generated,selected],()=>{
  consent.value=pendingCard.value="";
});
onMounted(()=>void run(async()=>{await ai.ensure();await connection.settings();}));
function activate(k:Feature){
  ai.selectFeature(k);
}
async function setProvider(e:Event){
  const target=e.target as HTMLSelectElement;
  const next=select(e) as Provider;
  await run(()=>ai.provider(key.value,next));
  target.value=mode.value.provider;
}
async function toggle(e:Event){
  const target=e.target as HTMLInputElement;
  const checked=target.checked;
  await run(()=>ai.enabled(key.value,checked));
  target.checked=mode.value.enabled;
}
function insert(withCode:boolean){
  const c=card.value;
  if(!c)return;
  const lines=withCode?snippet.value.map(l=>l.code.path+" · L"+l.code.start+"–"+l.code.end+"\n"+l.code.snippet):
    [c.label,c.theory.path,c.theory.start.text,c.theory.end.text!==c.theory.start.text?c.theory.end.text:"",c.summary];
  v.draft=[v.draft,...lines].filter(Boolean).join("\n");
}
async function copy(value:string){
  if(bridge.copyText)await bridge.copyText(value);
  else await navigator.clipboard.writeText(value);
  v.notice="已复制。";
}
function input(){return modelPrompt(key.value,v.draft,v.question);}
async function prepare(){
  if(!mode.value.enabled)return;
  if(mode.value.provider==="manual"){await copy(input());return;}
  if(mode.value.provider==="agent")await connection.settings();
  consent.value=input();
}
async function send(){
  const prompt=consent.value;
  if(!mode.value.enabled||!prompt||prompt!==input())return;
  consent.value="";
  if(mode.value.provider==="ollama"){await ai.write(prompt);return;}
  if(mode.value.provider==="agent"){
    if(session.packet||session.running)throw new Error("请先处理已有任务。");
    await connection.run(prompt,"");
    if(session.error)throw new Error(session.error);
    if(session.reply)v.generated=session.reply;
  }
}
function note(){
  const c=card.value;
  if(!c||!v.generated.trim())return;
  const text=[c.summary.trim(),v.generated.trim()].filter(Boolean).join("\n\n");
  if(pendingCard.value!==text){pendingCard.value=text;return;}
  const current=props.view;
  const root=state.project!.root;
  emit("run",async()=>{
    if((await bridge.loadTheoryLinks?.())?.hash!==current.hash||state.project?.root!==root)
      throw new Error("关联已变化，请重新核对目标卡片。");
    const regions=current.file.regions.map(r=>r.id===c.id?{...r,summary:text,updatedAt:new Date().toISOString()}:r);
    if(!await saveTheoryRegistry({...current.file,regions},root,current))
      throw new Error("卡片尚未更新，请重新打开原文后再试。");
    pendingCard.value="";
    v.notice="已追加到当前项目的原文卡片。";
  },true);
}
function exportText(){
  download(new Blob([v.generated],{type:"text/markdown;charset=utf-8"}),"Heron-研究草稿.md");
}
</script>
<template>
  <section class="study-grid ai-center">
    <aside>
      <div class="ai-side"><h2>AI 能力</h2><small>当前项目</small></div>
      <button v-for="k in featureNames" :key="k" class="study-item capability" :disabled="v.loading"
        :aria-pressed="k===key" @click="activate(k)">
        <span>{{features[k].label}}</span>
        <small>{{v.settings.features[k].enabled?providers[v.settings.features[k].provider]:"已关闭"}}</small>
      </button>
      <p>资料访问和模型处理分开授权。关闭功能后仍可阅读、编辑、框选和建立连线。</p>
      <button @click="emit('agent')">查看 Agent 审阅与权限</button>
    </aside>
    <section>
      <header class="cap-header">
        <h2>{{scope.label}}</h2>
        <label><input type="checkbox" :checked="mode.enabled" :disabled="v.loading" @change="toggle">启用{{scope.label}}</label>
      </header>
      <label class="study-field">处理方式
        <select :value="mode.provider" :disabled="v.loading||!mode.enabled||v.running&&key==='semantic'" @change="setProvider">
          <option v-for="p in scope.choices" :key="p" :value="p">{{providers[p]}}</option>
        </select>
      </label>
      <p v-if="v.issue" role="alert">{{v.issue}}</p>
      <p v-if="v.notice" role="status">{{v.notice}}</p>
      <p v-if="!mode.enabled">此项已关闭，不再发起新的处理请求。</p>
      <template v-else-if="key==='semantic'">
        <label class="study-field">检索词<input type="search" v-model="query" maxlength="240" placeholder="例如，采样时如何从噪声恢复信号"></label>
        <RankControls :query="query"/>
        <section v-if="ranking" aria-label="排序结果" class="ranked">
          <h3>按相关性排序 · 仅本机显示</h3>
          <article v-for="row in ranking.rows" :key="row.id">
            <div class="cap-header"><strong>{{row.title}}</strong><small>相关性 {{row.score.toFixed(2)}}</small></div>
            <p>{{row.text}}</p><small>{{row.source}}</small>
          </article>
        </section>
      </template>
      <template v-else-if="mode.provider==='native'">
        <label class="study-field">检索项目中的原文与卡片<input type="search" v-model="query" maxlength="240"></label>
        <p v-if="!query.trim()">输入关键词，回到当前项目的对应原文块。</p>
        <p v-else-if="!matches.length">未找到匹配卡片。</p>
        <button v-for="c in matches" :key="c.id" class="study-item" @click="emit('jump',c.id)">{{c.label}}<small>{{c.theory.path}}</small></button>
      </template>
      <template v-else>
        <p>{{scope.action}}</p>
        <template v-if="mode.provider==='ollama'">
          <button :disabled="v.loading" @click="run(ai.discover)">检查本机 Ollama 模型</button>
          <label class="study-field" v-if="v.models?.length">本机文本模型
            <select :value="model?.name??''" :disabled="v.loading" @change="run(()=>ai.setModel('text',select($event)))">
              <option disabled value="">选择文本模型</option><option v-for="m in v.models" :key="m.name">{{m.name}}</option>
            </select>
          </label>
          <p v-else-if="model">本机 · {{model.name}}</p>
        </template>
        <div v-if="mode.provider==='agent'">
          <p>{{session.settings?.agentProgram||"当前项目尚未配置 Agent。可切换为只准备任务。"}}</p>
          <button v-if="session.running" @click="connection.stop">停止任务</button>
          <button v-if="session.permission" @click="emit('agent')">查看会话授权请求</button>
        </div>
        <div class="study-row">
          <label class="study-field">取材位置
            <select v-model="selected" :disabled="v.loading"><option value="">选择原文卡片</option>
              <option v-for="c in cards" :key="c.id" :value="c.id">{{c.label}} · {{c.theory.path}}</option>
            </select>
          </label>
          <button :disabled="v.loading||!card" @click="insert(false)">加入原文和说明</button>
          <button :disabled="v.loading||!snippet.length" @click="insert(true)">加入已保存的代码摘录</button>
        </div>
        <label class="study-field">本次材料<textarea rows="6" v-model="v.draft" :disabled="v.loading" placeholder="也可粘贴公式文本、源码或笔记"></textarea></label>
        <label class="study-field">补充要求<input v-model="v.question" :disabled="v.loading"></label>
        <button class="primary-button" v-if="!consent" :disabled="v.loading||(!v.draft.trim()&&!v.question.trim())||
          mode.provider==='ollama'&&!model||mode.provider==='agent'&&!session.settings?.agentProgram" @click="run(prepare)">
          {{mode.provider==='manual'?"复制任务说明":"预览处理内容"}}
        </button>
        <div v-else>
          <blockquote>{{consent}}</blockquote>
          <p v-if="mode.provider==='agent'">将发送给项目 Agent。其模型可能联网，运行时能按其自身权限访问或改动文件。</p>
          <p v-else>仅向本机 Ollama 的 {{model?.name}} 发送上述材料。请确认服务可信。</p>
          <button class="primary-button" :disabled="v.loading" @click="run(send)">{{mode.provider==='agent'?"确认发给项目 Agent":"确认本机处理"}}</button>
          <button @click="consent=''">取消</button>
        </div>
        <p v-if="v.loading" role="status">正在处理，可以继续阅读。</p>
        <label class="study-field generated">待核对的草稿<textarea v-model="v.generated" rows="6" :disabled="v.loading" placeholder="保留到关闭项目。可在这里粘贴回复并修改。"></textarea></label>
        <template v-if="v.generated.trim()">
          <button @click="run(()=>copy(v.generated))">复制草稿</button>
          <button @click="exportText">导出 Markdown 草稿</button>
          <button v-if="card&&!pendingCard" @click="note">预览追加到原文卡片</button>
          <div v-if="pendingCard&&card">
            <h3>{{card.label}} · {{card.theory.path}}</h3><blockquote>{{pendingCard}}</blockquote>
            <button class="primary-button" @click="note">确认追加到项目卡片</button><button @click="pendingCard=''">取消</button>
          </div>
        </template>
      </template>
    </section>
  </section>
</template>
<style scoped>
.ai-center .capability {grid-template-columns:minmax(0,1fr) auto;align-items:center;min-height:var(--control-default);padding:var(--space-2) var(--space-3);}
.capability small {max-width:145px;text-align:right;}
.ai-side,.cap-header {display:flex;align-items:baseline;justify-content:space-between;gap:var(--space-3);}
.ai-center aside p {border-top:1px solid var(--line);padding-top:var(--space-4);margin-top:var(--space-5);}
.ai-center input[type=checkbox] {accent-color:var(--accent);width:auto;margin-right:var(--space-1);}
.ai-center .generated {margin-top:var(--space-5);}
.ai-center textarea {line-height:1.6;resize:vertical;}
.ai-center .ranked article {border-top:1px solid var(--line);padding-block:var(--space-3);}
.ai-center .ranked article p {margin-block:var(--space-1);white-space:pre-wrap;}
.ai-center [role=alert] {color:var(--danger);}
</style>

