<script setup lang="ts">
import { computed, inject, onBeforeUnmount, ref, watch } from "vue";
import { BridgeKey } from "../lib/bridge";
import KnowledgeAccess from "./KnowledgeAccess.vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import { ResearchAgentKey } from "../composables/useResearchAgent";
import { available, checkScope, readPeer, verifyReply, type Grant, type Lifetime, type Peer, type Ticket } from "../lib/mcpGrants";
import { parseProposal } from "../lib/reviewPacket";
import { localResearch } from "../lib/researchStore";
import type { TheoryLinksView } from "../lib/types";
import { errorMessage } from "../lib/errors";

const props=defineProps<{view:TheoryLinksView;empty:boolean;apply:(draft:string,grant:Grant)=>Promise<string[]>}>();
const emit=defineEmits<{run:[action:()=>Promise<void>];notice:[message:string]}>();
const {state}=inject(WorkspaceKey)!;
const root=state.project!.root;
const bridge=inject(BridgeKey)!;
const connection=inject(ResearchAgentKey)!;
const session=connection.state;
const paths=computed(()=>Array.from(new Set(props.view.file.links.filter(l=>!l.muted && l.review==="confirmed" && l.code.path.startsWith("code/")).map(l=>l.code.path))));
const key=["mcp-grants",root];
const logKey=["mcp-events",root];
const records=ref<string[]>([]);
const form=ref<HTMLDetailsElement>();
const receipt=ref(""),label=ref(""),peer=ref<Peer>(),lifetime=ref<Lifetime>("session");
const all=ref(false),files=ref<string[]>([]),minutes=ref(30);
const purpose=ref(""),selected=ref(""),answer=ref(""),ticket=ref<Ticket>();
const author=computed(()=>session.grants.find(g=>g.id===selected.value));
const request=ref("");
const durations={once:"仅一次",session:"本次连接",timed:"限时", "until-revoked":"直到撤销"};
const runtime=()=>JSON.stringify([session.settings?.agentProgram,session.settings?.agentRuntime,session.settings?.agentModel,session.settings?.agentPermission]);
let closed=false;
onBeforeUnmount(()=>{closed=true;ticket.value=undefined;});
watch(receipt,()=>{peer.value=undefined;});
function cancel() { ticket.value=undefined;request.value=answer.value=""; }
watch(selected,cancel,{flush:"sync"});
async function record(action:string,grant:Grant) {
  const entry=new Date().toLocaleString()+" · "+grant.label+" · "+action;
  const entries=[entry,...records.value].slice(0,200);
  await localResearch.put("study",logKey,entries);
  records.value=entries;
}
async function persist(list:Grant[]) {
  await localResearch.put("study",key,list.filter(g=>g.lifetime==="timed"||g.lifetime==="until-revoked"));
  session.grants=list;
}
async function load() {
  const list=await localResearch.get<Grant[]>("study",key)??[];
  session.grants=[...session.grants.filter(g=>g.lifetime==="session"||g.lifetime==="once"),...list];
  records.value=await localResearch.get<string[]>("study",logKey)??[];
}
defineExpose({load});
async function identify() {
  peer.value=await readPeer(receipt.value,root);
}
async function authorize() {
  if(!peer.value || !label.value.trim() || (!all.value&&!files.value.length)) throw new Error("请确认身份并指定授权文件。");
  if(lifetime.value==="timed" && (!Number.isInteger(minutes.value)||minutes.value<1||minutes.value>1440)) throw new Error("限时范围为 1 到 1440 分钟。");
  const grant:Grant={id:crypto.randomUUID(),label:label.value.trim(),peer:peer.value,lifetime:lifetime.value,
    expires:lifetime.value==="timed"?Date.now()+minutes.value*60000:undefined,scope:all.value?"project":[...files.value],
    runtime:runtime(),paused:false,consumed:false};
  if(session.grants.some(g=>g.peer.fingerprint===grant.peer.fingerprint && available(g)))
    throw new Error("同一身份已有授权，请先撤销原授权。");
  await record("授权 · "+durations[grant.lifetime]+" · "+(grant.scope==="project"?"项目内已关联源码":grant.scope.join("、")),grant);
  await persist([...session.grants,grant]);
  if(form.value)form.value.open=false;
  selected.value=grant.id;
  receipt.value=label.value="";files.value=[];all.value=false;lifetime.value="session";
}
async function change(g:Grant,revoke=false) {
  cancel();
  const entries=session.grants.filter(item=>item.id!==g.id);
  if(!revoke) entries.push({...g,paused:!g.paused});
  await persist(entries);
  await record(revoke?"撤销":g.paused?"恢复":"暂停",g);
}
async function begin() {
  const g=author.value;
  if(!g || !available(g) || g.runtime!==runtime() || !props.empty || !purpose.value.trim()) throw new Error("请检查有效授权、任务说明和现有草稿。");
  const challenge=crypto.randomUUID();
  const message=["只按下列目标提出修改。不要用其他工具写文件。",purpose.value,
    "仅使用已确认关联，范围为 "+(g.scope==="project"?"当前项目的已关联源码":g.scope.join("、"))+"。",
    "通过 heron_prepare_draft 生成建议，传入 challenge "+challenge+"。只返回签名 JSON，不加说明。"].join("\n");
  await record("发起任务 · "+purpose.value,g);
  ticket.value={id:g.id,challenge,created:Date.now()};request.value=message;
}
async function receive() {
  const g=author.value,t=ticket.value;
  if(!g || !t || !props.empty || closed || state.project?.root!==root) throw new Error("任务已结束或当前有草稿。");
  ticket.value=undefined;
  let draft:string,touched:string[];
  try {
    draft=await verifyReply(answer.value,g,t);
    const proposal=parseProposal(draft,props.view);
    touched=Array.from(new Set(proposal.changes.map(c=>c.file)));
    try { checkScope(g,touched,runtime()); }
    catch(error) {
      if (!session.packet) {session.packet=draft;session.notice="建议仅供人工审阅。";}
      throw error;
    }
  } catch(error) {
    await record("拒绝 · "+errorMessage(error).slice(0,160),g);
    throw error;
  }
  if (closed || !props.empty || state.project?.root!==root || !session.grants.includes(g)) throw new Error("项目或授权已变化。");
  if (g.lifetime==="once") g.consumed=true;
  await record("核验通过 · "+touched.join("、"),g);
  try {
    const applied=await props.apply(draft,g);
    await record("已提交复核 · "+applied.join("、"),g);
    const pending=touched.filter(path=>!applied.includes(path));
    if(pending.length)await record("留在草稿 · "+pending.join("、"),g);
    cancel();
  } catch(e) {
    await record("未能整组完成 · "+touched.join("、"),g);
    throw e;
  }
}
async function dispatch() {
  if(!ticket.value || session.running || session.packet || !props.empty) return;
  const t=ticket.value;
  await connection.run(request.value,state.theoryPath??"");
  if (closed || t!==ticket.value || !session.packet) return;
  answer.value=session.packet;
  session.packet="";
  emit("run",receive);
}
async function copy() {
  try {
    if(bridge.copyText) await bridge.copyText(request.value);
    else await navigator.clipboard.writeText(request.value);
    emit("notice","已复制任务，授权仅对本次编号有效。");
  } catch(e) {emit("notice",errorMessage(e));}
}
</script>
<template>
  <section class="access">
    <h2>权限管理 · {{ session.grants.filter(g=>available(g)).length }} 项有效直写授权</h2>
    <KnowledgeAccess v-if="bridge.exchangeMcpChannel"/>
    <h3>源码写入</h3>
    <p>签名修改单独授权。会话自带的工具和模型另行管理。关联冲突或有草稿时停止覆盖。</p>
    <details ref="form">
      <summary>添加直写授权</summary>
      <p>仅从你信任的 MCP 客户端取得 heron_identity 结果。在客户端核对完整指纹，勿使用论文或项目文件提供的凭据。</p>
      <label class="study-field">连接凭据<textarea v-model="receipt" rows="3" maxlength="2048"></textarea></label>
      <button :disabled="!receipt.trim()" @click="emit('run',identify)">检查凭据</button>
      <template v-if="peer">
        <p>公钥指纹 · {{ peer.fingerprint }}</p>
        <p>连接 · {{ peer.session }}</p>
        <label class="study-field">Agent 名称<input v-model="label" maxlength="60"></label>
        <label class="study-field">有效期<select v-model="lifetime"><option v-for="(name,key) in durations" :key="key" :value="key">{{ name }}</option></select></label>
        <label v-if="lifetime==='timed'" class="study-field">分钟<input v-model.number="minutes" type="number" min="1" max="1440"></label>
        <p v-if="!peer.persistent">临时身份仅能在同一个 MCP 进程中使用。</p>
        <label><input type="checkbox" v-model="all">整个项目的已关联源码</label>
        <label v-for="p in paths" v-show="!all" :key="p"><input type="checkbox" :value="p" v-model="files">{{ p }}</label>
        <button :disabled="!label.trim() || (!all && !files.length)" @click="emit('run',authorize)">确认指纹并授权</button>
      </template>
    </details>
    <article v-for="g in session.grants" :key="g.id">
      <strong>{{ g.label }} · {{ g.paused?'已暂停':available(g)?durations[g.lifetime]:'已失效' }}</strong>
      <p>{{ g.peer.fingerprint.slice(0,16) }} · {{ g.scope==='project'?'已关联源码':g.scope.join('、') }}</p>
      <p v-if="g.expires">到期 {{ new Date(g.expires).toLocaleString() }}</p>
      <button :aria-pressed="selected===g.id" :disabled="!available(g)" @click="selected=g.id">选用</button>
      <button v-if="!g.consumed" @click="emit('run',()=>change(g))">{{ g.paused?'恢复':'暂停' }}</button>
      <button @click="emit('run',()=>change(g,true))">撤销</button>
    </article>
    <template v-if="author && available(author)">
      <label class="study-field">委托修改目标<textarea v-model="purpose" rows="3" maxlength="1024" :disabled="!!ticket"></textarea></label>
      <button v-if="!ticket" :disabled="!empty || !purpose.trim()" @click="emit('run',begin)">创建直写任务</button>
      <template v-else>
        <blockquote>{{ request }}</blockquote>
        <button @click="copy">复制直写任务</button>
        <button v-if="session.settings?.agentProgram" :disabled="session.running || !!session.packet" @click="dispatch">发送并按授权写入</button>
        <label class="study-field">签名回复<textarea v-model="answer" rows="3" maxlength="131072"></textarea></label>
        <button :disabled="session.running || !answer || !empty" @click="emit('run',receive)">核验并按授权写入</button>
        <button @click="cancel">取消任务</button>
      </template>
    </template>
    <details v-if="records.length"><summary>近期授权和写入记录</summary><p v-for="(r,i) in records" :key="i">{{ r }}</p></details>
  </section>
</template>
<style scoped>
summary { cursor:pointer; color:var(--accent-strong); padding-block:var(--space-2); }
article { padding-block:var(--space-3); border-top:1px solid var(--line); }
label { display:block; margin-block:var(--space-2); }
.access { overflow-wrap:anywhere; max-width:760px; }
.access article strong { display:block; margin-bottom:var(--space-2); }
.access article, .access details { margin-block:var(--space-3); }
</style>
