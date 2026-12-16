<script setup lang="ts">
import {computed,inject,onMounted,onBeforeUnmount,ref,shallowRef,watch} from "vue";
import AgentConfirmation from "./agent/AgentConfirmation.vue";
import {ResearchAgentKey} from "../composables/useResearchAgent";
import {WorkspaceKey} from "../composables/useWorkspace";
import {displaySource, folderFrom, readResearchSource} from "../lib/sourceFolders";
import {BridgeKey} from "../lib/bridge";
import {localResearch} from "../lib/researchStore";
import {errorMessage} from "../lib/errors";
import {localAction} from "../lib/knowledgeIndex";
import {aspects,evidenceHints,explained,lines,stillCited,diffPrompt,type Remark,type Aspect} from "../lib/implementationEvidence";
import type {ComparisonSide} from "../lib/implementationCompare";

type Pending={selection:number[];note:string;reply:string;machine:boolean;basis:string};
const props=defineProps<{root:string;title:string;region:string;sides:ComparisonSide[];
  dirty?:(path:string)=>boolean;drafts:Map<string,Pending>;aspect:Aspect}>();
const emit=defineEmits<{"update:aspect":[aspect:Aspect]}>();
const app=inject(BridgeKey)!;
const workspace=inject(WorkspaceKey,null);
const external=computed(()=>props.sides.some(side=>folderFrom(side.link.code.path)));
const agent=inject(ResearchAgentKey,null);
const current=computed({get:()=>props.aspect,set:(name:Aspect)=>emit("update:aspect",name)});
const refs=computed(()=>props.sides.map(lines));
const hits=computed(()=>refs.value.map((rows,i)=>evidenceHints(rows,current.value,refs.value[1-i])));
const selected=ref<number[]>([]);
const note=ref(""),notice=ref(""),error=ref(""),reply=ref(""),task=ref(""),busy=ref(false),machine=ref(false);
const history=shallowRef<Remark[]>();
const provider=computed(()=>agent?.ai.view.settings.features.code);
const ready=ref(false);
const key=["implementation-notes",props.root,props.region,...props.sides.map(s=>s.link.id)];
let active=true;
const selections=computed(()=>refs.value.map((rows,i)=>rows.find(row=>row.line===selected.value[i])));
const relevant=computed(()=>(history.value??[]).filter(item=>item.aspect===current.value));
const model=computed(()=>agent?.ai.view.settings.text);
const last=computed(()=>relevant.value.find(item=>stillCited(item,refs.value)));
const label=(i:number)=>i===0?"左侧":"右侧";
const disabled=computed(()=>busy.value||!ready.value);
function stash(aspect:Aspect){
  const id=JSON.stringify([key,aspect]);
  if(note.value||reply.value)props.drafts.set(id,{selection:[...selected.value],note:note.value,reply:reply.value,machine:machine.value,basis:JSON.stringify(refs.value)});
  else props.drafts.delete(id);
}
function reset(aspect:Aspect,previous?:Aspect){
  if(previous)stash(previous);
  selected.value=refs.value.map((rows,i)=>hits.value[i][0]?.line??rows.find(r=>r.quote.trim())?.line??0);
  note.value=notice.value=error.value=reply.value=task.value="";
  machine.value=false;
  const pending=props.drafts.get(JSON.stringify([key,aspect]));
  if(pending){
    note.value=pending.note;machine.value=pending.machine;
    if(pending.basis===JSON.stringify(refs.value)){
      selected.value=[...pending.selection];reply.value=pending.reply;
    }else{
      selected.value=[0,0];
      notice.value="源码已变，保留了你的说明。请重新选择两侧引用行。";
    }
  }
}
watch(current,reset,{immediate:true});
async function attempt(action:()=>Promise<void>){
  if(busy.value)return;
  busy.value=true;error.value=notice.value="";
  try{await action();}catch(e){error.value=errorMessage(e);}
  finally{busy.value=false;}
}
onMounted(()=>void attempt(async()=>{
  history.value=await localResearch.get<Remark[]>("study",key);
  ready.value=true;
  await agent?.ai.ensure();
}));
onBeforeUnmount(()=>{stash(current.value);active=false;});
async function verify(){
  if(!active||(await app.getOpenProject())?.root!==props.root)throw new Error("项目已切换。");
  for(const side of props.sides){
    const file=side.link.code.path;
    if(props.dirty?.(file)||(await readResearchSource(app,props.root,file)).content!==side.content)
      throw new Error("源码有变化或存在草稿，请先保存再重读源码。");
  }
  if(!active||(await app.getOpenProject())?.root!==props.root)throw new Error("项目已切换。");
}
async function save(){
  const entry=explained(JSON.stringify({left:selected.value[0],right:selected.value[1],text:note.value}),
    current.value,refs.value,machine.value);
  await verify();
  const previous=history.value;
  const next=[entry,...(previous??[])];
  if(!await localResearch.putIfCurrent("study",key,previous,next))throw new Error("记录已有新版本，请重读。");
  history.value=next;
  note.value="";machine.value=false;notice.value="已保存到这两份实现的对照记录。";
}
function cite(){
  const result=explained(reply.value,current.value,refs.value);
  selected.value=[result.left.line,result.right.line];note.value=result.text;machine.value=true;
  notice.value="已定位到两侧原行。请核对说明与证据是否相符。";
}
async function prepare(){
  if(external.value)return;
  await verify();
  if(!provider.value?.enabled)throw new Error("请先在 AI 能力中开启代码分析。");
  if(provider.value.provider==="agent")await agent?.settings();
  task.value=diffPrompt(props.title,current.value,refs.value);
}
async function submit(){
  if(external.value)return;
  await verify();
  if(!agent||!provider.value?.enabled||!task.value||task.value!==diffPrompt(props.title,current.value,refs.value))
    throw new Error("分析内容已变化。");
  const prompt=task.value;
  const {state}=agent;
  if(provider.value.provider==="manual"){
    if(app.copyText)await app.copyText(prompt);else await navigator.clipboard.writeText(prompt);
    notice.value="已复制对照任务，可粘贴回复核对。";
  }else if(provider.value.provider==="ollama"&&model.value){
    const text=await localAction<string>(app,"write",model.value,[prompt]);
    if(!active)return;
    reply.value=text;
  }else if(provider.value.provider==="agent"&&state.settings?.agentProgram){
    if(state.running||state.studyRows.length||state.reply||state.packet)throw new Error("请先在研究中处理当前任务。");
    await agent.run(prompt,props.title);
    if(!active)return;
    if(state.error||!state.reply)throw new Error(state.error||"请到 Agent 审阅中核对本次回复。");
    reply.value=state.reply;
  }else throw new Error("请先在 AI 能力中选择提供方与模型。");
  task.value="";
  if(reply.value&&!note.value)cite();
}
</script>

<template>
  <section class="evidence" aria-label="实现细节">
    <nav aria-label="对照问题">
      <button v-for="name in aspects" :key="name" :disabled="disabled" :aria-pressed="current===name" @click="current=name">{{ name }}</button>
    </nav>
    <p>{{current==="计算顺序"?"这里按源码顺序排列。实际执行顺序和运行依据可以另行记录。":"下方列出源码线索。选中两边的证据行后，写下你的判断。"}}</p>
    <div class="evidence-pair">
      <section v-for="(rows,i) in refs" :key="i" :aria-label="label(i)+'证据'">
        <header><b>{{label(i)}}</b>
          <select :disabled="disabled" v-model="selected[i]" :aria-label="label(i)+'引用行'">
            <option v-if="!selected[i]" :value="0" disabled>请重新选择</option>
            <option v-for="r in rows.filter(r=>r.quote.trim())" :value="r.line" :key="r.line">L{{r.line}} · {{r.quote.trim()}}</option>
          </select>
        </header>
        <div class="cue-rows">
          <small v-if="!hits[i].length">未找到明显线索，可从上面手动选择行。</small>
          <button v-for="r in hits[i]" :key="r.line" :aria-pressed="r.line===selected[i]" :disabled="disabled" @click="selected[i]=r.line">
            <span>L{{r.line}}</span><code>{{r.quote.trim()}}</code>
          </button>
        </div>
        <pre v-if="selections[i]">L{{selections[i]?.line}}　{{selections[i]?.quote.trim()}}</pre>
      </section>
    </div>
    <section class="analysis">
      <label>对照说明 <small v-if="machine">AI 建议 · 待核对</small>
        <textarea v-model="note" rows="2" maxlength="2048" aria-label="对照说明" :disabled="disabled"
          :placeholder="current==='计算顺序'?'记录实际顺序、条件和运行依据':'例如 x₀ 在两侧都对应 x_start，维度由输入决定。'"></textarea>
      </label>
      <button class="primary" :disabled="disabled||!note.trim()||!selections.every(Boolean)" @click="attempt(save)">保存对照记录</button>
      <small v-if="external">外部源码仅供本机对照，选中的引用行会随说明保存在本机。</small>
      <button v-else-if="provider?.enabled" :disabled="disabled" @click="attempt(prepare)">预览差异分析任务</button>
      <span v-if="busy" role="status">正在核对…</span>
      <span v-else-if="notice" role="status">{{notice}}</span><span v-if="error" role="alert">{{error}}</span>
      <div v-if="task && !external" class="task">
        <pre>{{task}}</pre>
        <p v-if="provider?.provider==='agent'">将发给 {{agent?.state.settings?.agentProgram}}，它的工具可能联网或修改本项目。</p>
        <p v-if="provider?.provider==='ollama'">将交给本机 {{model?.name}} 处理。</p>
        <button :disabled="disabled" @click="attempt(submit)">{{provider?.provider==='manual'?'复制分析任务':provider?.provider==='ollama'?'确认本机分析':'确认发给项目 Agent'}}</button>
        <button :disabled="disabled" @click="task=''">取消</button>
      </div>
      <div v-if="agent?.state.running&&busy">
        <AgentConfirmation v-if="agent.state.permission" :request="agent.state.permission" :busy="agent.state.responding" @respond="agent.respond($event)" />
        <button @click="agent.stop()">停止任务</button>
      </div>
      <details :open="!!reply">
        <summary>核对 AI 回复</summary>
        <textarea v-model="reply" aria-label="差异分析回复" placeholder="粘贴含有 left、right、text 的 JSON" :disabled="disabled" maxlength="65536"></textarea>
        <button :disabled="disabled||!reply.trim()||!!note.trim()" @click="attempt(async()=>cite())">核对引用行</button>
        <small v-if="note.trim()">先保存或清空当前说明。</small>
      </details>
      <h3 v-if="relevant.length">已保存 · {{relevant.length}}</h3>
      <article v-for="item in relevant" :key="item.time">
        <small>{{item===last?"最近核对":stillCited(item,refs)?"历史记录":"原行已变化 · 待复核"}} · {{new Date(item.time).toLocaleString()}}{{item.assistant?" · 根据 AI 建议整理":""}}</small>
        <p>{{item.text}}</p>
        <div class="evidence-pair"><code v-for="(r,i) in [item.left,item.right]" :key="i">{{displaySource(r.path,workspace?.state.sourceFolders)}} L{{r.line}}　{{r.quote}}</code></div>
      </article>
    </section>
  </section>
</template>

<style scoped>
.evidence { flex:1; min-height:0; overflow:auto; padding:var(--space-4); color:var(--pair-ink); }
nav,header { display:flex; align-items:center; gap:var(--space-2); flex-wrap:wrap; }
header { padding:var(--space-2); border-bottom:1px solid var(--pair-rule); }
.evidence-pair { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); gap:var(--space-3); }
.evidence-pair>section { border:1px solid var(--pair-rule); border-radius:var(--radius-group); overflow:hidden; }
button,select,textarea { color:inherit; font:inherit; background:var(--surface); border:1px solid var(--line);
  border-radius:var(--radius-control); min-height:var(--control-default); padding:var(--space-1) var(--space-2); }
select { flex:1; min-width:0; }
textarea { display:block; width:100%; box-sizing:border-box; margin:var(--space-2) 0; line-height:var(--line-ui); resize:vertical; }
button { cursor:pointer; }
button:disabled { opacity:.62; cursor:default; }
button:not(:disabled):hover,button[aria-pressed="true"] { background:var(--rail-active); color:var(--rail-key); }
button.primary:not(:disabled) { background:var(--rail-key); color:var(--pair-panel); }
.cue-rows { max-height:25vh; overflow:auto; }
.cue-rows button { display:flex; width:100%; text-align:left; gap:var(--space-3); border:none; border-radius:0; align-items:baseline; }
.cue-rows span { flex:none; color:var(--rail-meta); min-width:5ch; }
.cue-rows small { display:block; padding:var(--space-3); }
code,pre { font:var(--type-code)/var(--line-code) var(--mono); overflow-wrap:anywhere; white-space:pre-wrap; }
pre { margin:0; padding:var(--space-3); background:var(--shell); }
.analysis { padding-top:var(--space-4); }
.task,article { border-top:1px solid var(--pair-rule); padding-block:var(--space-3); margin-top:var(--space-3); }
.task pre { max-height:26vh; overflow:auto; }
.analysis button { margin-inline-end:var(--space-2); }
small { color:var(--rail-meta); font-size:var(--type-meta); }
h3 { font-size:var(--type-label); }
summary { padding-block:var(--space-3); color:var(--rail-key); cursor:pointer; }
[role=alert] { color:var(--danger); }
</style>
