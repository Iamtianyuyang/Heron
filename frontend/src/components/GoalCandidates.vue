<script setup lang="ts">
import {inject,ref,shallowRef,watch} from "vue";
import {BridgeKey} from "../lib/bridge";
import {WorkspaceKey} from "../composables/useWorkspace";
import {digest} from "../lib/researchStore";
import {suggestSteps,acceptCandidates,type StepCandidate} from "../lib/goalCandidates";
import type {Goal,Step} from "../lib/researchGoals";
import type {TheoryRegion} from "../lib/types";

const props=defineProps<{goal:Goal;cards:TheoryRegion[];active?:string|null}>();
const emit=defineEmits<{run:[fn:()=>Promise<void>];add:[steps:Step[]];notice:[message:string]}>();
const bridge=inject(BridgeKey)!;
const workspace=inject(WorkspaceKey)!;
const root=workspace.state.project?.root;
const choices=shallowRef<StepCandidate[]>([]);
const selected=ref<number[]>([]);
const scope=ref<"focused"|"whole">("focused");
const visible=ref(false);
function reset(){
  choices.value=[];
  selected.value=[];
  visible.value=false;
}
watch(()=>[props.goal.id,props.goal.paper,props.goal.title,scope.value],reset);
async function inspect(){
  reset();
  const {paper,title,id}=props.goal;
  const whole=scope.value==="whole";
  const pdf=/\.pdf$/i.test(paper);
  let hash:string;
  let pages:string[];
  if (pdf) {
    if (!bridge.readProjectBinaryFile) throw new Error("此版本无法读取论文。");
    const {base64}=await bridge.readProjectBinaryFile(paper);
    const binary=atob(base64);
    const bytes=new Uint8Array(binary.length);
    for(let i=0;i<bytes.length;i++)bytes[i]=binary.charCodeAt(i);
    hash=await digest(bytes.buffer);
    const {inspectPaper}=await import("../lib/inspectPaper");
    pages=(await inspectPaper(bytes.buffer,hash,paper)).pages;
  } else {
    const {content}=await bridge.readProjectFile(paper);
    hash=await digest(new TextEncoder().encode(content).buffer);
    pages=[content];
  }
  if (workspace.state.project?.root!==root || props.goal.id!==id || props.goal.title!==title || props.goal.paper!==paper)
    throw new Error("目标或项目已切换。");
  choices.value=suggestSteps(pages,hash,props.cards,title,props.active,whole)
    .filter(item=>acceptCandidates(props.goal.steps,[item]).length>0);
  selected.value=choices.value.map((_,i)=>i);
  visible.value=true;
}
function accept(){
  const checked=new Set(selected.value);
  const steps=acceptCandidates(props.goal.steps,choices.value.filter((_,i)=>checked.has(i)));
  if (!steps.length) return;
  reset();
  emit("add",steps);
}
</script>
<template>
  <div v-if="goal.paper" class="goal-candidates">
    <div class="study-row">
      <select v-model="scope" aria-label="整理范围">
        <option value="focused">按研究目标</option>
        <option value="whole">整篇方法部分</option>
      </select>
      <button @click="emit('run',inspect)">整理候选步骤</button>
    </div>
    <template v-if="visible">
      <p v-if="!choices.length">没有找到新的步骤。可以手动勾选原文卡片或添加步骤。</p>
      <template v-else>
        <p>根据标题和原文卡片在本机整理。核对出处，未勾选的步骤不计入进度。</p>
        <div class="study-row">
          <button @click="selected=choices.map((_,i)=>i)">全选</button>
          <button @click="selected=[]">清空勾选</button>
        </div>
        <div class="candidate-list">
          <label v-for="(c,i) in choices" :key="i" class="candidate">
            <input v-model="selected" type="checkbox" :value="i">
            <span>{{ c.title }}<small>{{ /\.pdf$/i.test(goal.paper)?'第 '+c.origin.page+' 页':'第 '+c.origin.line+' 行' }} · {{ c.card?'已有块':'待定位' }}</small>
              <small v-if="c.card&&c.title!==c.origin.quote">{{c.origin.quote}}</small>
            </span>
          </label>
        </div>
      </template>
      <div class="study-row">
        <button v-if="choices.length" class="primary-button" :disabled="!selected.length" @click="accept">加入 {{selected.length}} 步</button>
        <button @click="reset">取消</button>
      </div>
    </template>
  </div>
</template>
<style scoped>
.goal-candidates { margin-block:var(--space-3); }
.study .goal-candidates select { flex:1; }
.candidate-list { max-height:34vh; overflow:auto; margin-bottom:var(--space-3); }
.candidate { display:flex; gap:var(--space-2); padding-block:var(--space-2); border-bottom:1px solid var(--line); align-items:flex-start; }
.candidate small { display:block; font-size:var(--type-meta); }
</style>
