<script setup lang="ts">
import { computed, inject, ref, watch } from "vue";
import { ResearchAgentKey } from "../composables/useResearchAgent";
import { buildTaskPrompt, parseTaskGroups, type TaskGroup } from "../lib/researchTasks";
import type { Revision } from "../lib/researchHistory";
import { errorMessage } from "../lib/errors";
import AgentConfirmation from "./agent/AgentConfirmation.vue";

const props=defineProps<{rows:Revision[];picked:Revision[]}>();
const emit=defineEmits<{use:[value:TaskGroup];notice:[text:string]}>();
const connection=inject(ResearchAgentKey,null);
const session=connection?.state;
const prompt=ref("");
const raw=ref("");
const groups=ref<TaskGroup[]>([]);
const ids=ref<string[]>([]);
const problem=ref("");
const confirming=ref(false);
const external=computed(()=>!!session?.studyRows.length);

function reset(){
  prompt.value=raw.value=problem.value="";
  groups.value=[];
  ids.value=[];
  confirming.value=false;
}
watch(()=>props.picked.map(r=>r.id).join("|"),()=>{if(!external.value)reset();});
async function prepare() {
  reset();
  try {
    prompt.value=buildTaskPrompt(props.picked);
    ids.value=props.picked.map(r=>r.id);
    await connection?.settings();
  } catch(e){problem.value=errorMessage(e);}
}
function send(){
  confirming.value=false;
  if(prompt.value&&ids.value.length)void connection?.run(prompt.value,"研究分组",ids.value);
}
async function copy(){
  try{
    await navigator.clipboard.writeText(prompt.value);
    emit("notice","任务已复制。可以粘贴到你选择的 Agent 中。");
  }catch{problem.value="剪贴板不可用，请从预览中手动复制。";}
}
function read(reply:string,keys:string[]) {
  problem.value="";
  groups.value=[];
  try{groups.value=parseTaskGroups(reply,props.rows.filter(r=>keys.includes(r.id)));}
  catch(e){problem.value=errorMessage(e);}
}
function dismiss(){
  if(!session||session.running)return;
  session.packet=session.reply=session.notice=session.error="";
  session.studyRows=[];
  reset();
}
</script>
<template>
  <section class="task-suggestions">
    <div v-if="external && session">
      <p v-if="session.running">Agent 正在整理保存记录。<button @click="connection?.stop()">停止任务</button></p>
      <AgentConfirmation v-if="session.permission" :request="session.permission" :busy="session.responding" @respond="connection?.respond($event)"/>
      <p v-if="session.error" role="alert">{{session.error}}</p>
      <p v-if="session.notice">{{session.notice}}</p>
      <details v-if="session.reply"><summary>原始回复</summary><blockquote>{{session.reply}}</blockquote></details>
      <button v-if="session.packet" @click="read(session.packet,session.studyRows)">核对候选分组</button>
      <button v-if="!session.running" @click="dismiss">关闭分组回复</button>
    </div>
    <template v-else>
      <button :disabled="!picked.length" @click="prompt?reset():prepare()">{{prompt?"收起分组任务":"请 AI 整理…"}}</button>
      <template v-if="prompt">
        <p>已选 {{ids.length}} 次保存。包含路径、时间和代码摘录，每次最多 1,200 个字符。请先检查内容。</p>
        <blockquote>{{prompt}}</blockquote>
        <button @click="copy">复制分组任务</button>
        <button v-if="session?.settings?.agentProgram&&!confirming" :disabled="session.running||!!session.packet" @click="confirming=true">发给项目 Agent…</button>
        <template v-if="confirming&&session?.settings">
          <p>{{session.settings.agentProgram}} · {{session.settings.agentModel||"默认模型"}} · {{session.settings.agentPermission}}。该工具可以按自身权限读取项目、修改文件或连接外部服务。继续将发送上述内容。</p>
          <button @click="send">确认发送分组任务</button><button @click="confirming=false">取消</button>
        </template>
        <label class="study-field">粘贴分组回复<textarea v-model="raw" rows="2" maxlength="131072" @input="groups=[]"></textarea></label>
        <button :disabled="!raw.trim()" @click="read(raw,ids)">核对候选分组</button>
      </template>
    </template>
    <p v-if="problem" role="alert">{{problem}}</p>
    <article v-for="g in groups" :key="g.ids[0]">
      <strong>{{g.title}} · {{g.ids.length}} 次保存</strong>
      <p>{{g.summary}}</p>
      <button @click="emit('use',g)">用这组新建草稿</button>
    </article>
  </section>
</template>
<style scoped>
.task-suggestions {border-top:1px solid var(--line);padding-block:var(--space-2);}
.task-suggestions article {padding:var(--space-3);background:var(--shell);border-radius:var(--radius-control);}
</style>

