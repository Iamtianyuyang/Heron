<script setup lang="ts">
import { computed, inject, onMounted, ref, shallowRef } from "vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { coverage, newGoal, newStep, templates, codePart, customTemplate, inspectGoal, approveStep, type GoalProofs, type CriteriaTemplate, type Goal, type Step } from "../lib/researchGoals";
import { localResearch, download } from "../lib/researchStore";
import type { TheoryLinksView } from "../lib/types";
import MilestoneList from "./MilestoneList.vue";
import GoalCandidates from "./GoalCandidates.vue";
import GoalActivity from "./GoalActivity.vue";
import type { ActivityRequest } from "../lib/goalActivity";
import { splitStep } from "../lib/goalCandidates";
import { freezeProject } from "../lib/projectSnapshot";
import { milestone, goalProgress, fromMilestone, type Milestone } from "../lib/milestones";
import ImplementationCompare from "./ImplementationCompare.vue";
import { optionsFor } from "../lib/implementationCompare";
const props = defineProps<{ view: TheoryLinksView; active?: string | null; hasDraft?:(path:string)=>boolean }>();
const emit = defineEmits<{ run: [action: () => Promise<void>]; notice: [message: string]; jump: [id:string,link?:string,line?:number]; page:[n:number]; saved: []; activity:[request:ActivityRequest] }>();
const { state } = inject(WorkspaceKey)!;
const bridge = inject(BridgeKey)!;
const project = state.project!;
const root = project.root;
const paper = state.theoryPath ?? "";
const goals = ref<Goal[]>([]);
let savedGoals:Goal[]|undefined;
let storedTemplates:CriteriaTemplate[]|undefined;
let generation=0;
const proofs=shallowRef<GoalProofs>(new Map());
const goal = ref<Goal>(newGoal(paper));
const sources = shallowRef<Record<string,string>>({});
const cards = computed(() => props.view.file.regions.filter(c => c.theory.path === goal.value.paper && !c.muted));
const check = computed(() => coverage(goal.value,props.view.file.links,sources.value,proofs.value));
const manual = ref(false);
const compare = ref("");
const comparedRegion = computed(()=>cards.value.find(c=>c.id===compare.value));
const savedTemplates = ref<CriteriaTemplate[]>([]);
const templateName = ref("");
const dirty=(path:string)=>!!props.hasDraft?.(path);
const progress=computed(()=>goalProgress(goal.value,check.value));
const affected=ref(false);
const expanded=ref(new Set<string>());
function openNewStep(after?:number){
  affected.value=false;
  const steps=goal.value.steps;
  const item=after===undefined?newStep():splitStep(steps[after]);
  expanded.value.add(item.id);
  steps.splice(after===undefined?steps.length:after+1,0,item);
}
function toggled(id:string,event:Event){
  const item=event.currentTarget as HTMLDetailsElement;
  if (item.open) expanded.value.add(id);
  else expanded.value.delete(id);
}
function resume(v:Milestone,branch:boolean){
  choose(fromMilestone(goal.value,v,branch));
  emit("run",async()=>{
    await refresh();
    emit("notice",branch?"已另起研究目标，请命名并保存。":"已恢复到草稿，并按当前磁盘重新核对。保存后生效。");
  });
}
async function evidence(step:Step){
  const path=await bridge.pickResearchEvidence?.();
  if (!path) return;
  if (state.project?.root!==root || !goal.value.steps.includes(step))
    throw new Error("未能确认当前目标。");
  step.evidence=[step.evidence.trim(),path].filter(Boolean).join(" · ");
}
async function saveTemplate() {
  const item = customTemplate(templateName.value,goal.value);
  if (!item.name || [...templates,...savedTemplates.value.map(t=>t.name)].includes(item.name))
    throw new Error("请填写一个未使用的模板名称。");
  const list=[...savedTemplates.value,item];
  if (!await localResearch.putIfCurrent("study","personal-criteria",storedTemplates,list))
    throw new Error("模板库已在其他窗口更新。请重新打开目标，核对后再保存。");
  storedTemplates=list;
  savedTemplates.value=list;
  goal.value.kind=item.name;
  templateName.value="";
  emit("notice","已保存到本机模板库，只包含标准和验收说明。");
}
function choose(g: Goal) {
  if (goal.value.id!==g.id) expanded.value.clear();
  goal.value = JSON.parse(JSON.stringify(g));
  for (const step of goal.value.steps) step.depth??=1;
  manual.value = false;
  affected.value=false;
  goal.value.tracking??="follow";
  compare.value = "";
}
function addCandidates(steps:Step[]){
  affected.value=false;
  goal.value.steps.push(...steps);
  emit("run",refresh);
}
function moveStep(i:number,offset:number){
  const steps=goal.value.steps;
  if (i+offset>=0 && i+offset<steps.length) steps.splice(i+offset,0,...steps.splice(i,1));
}
async function showOrigin(step:Step){
  const origin=step.origin;
  if (!origin || goal.value.paper!==state.theoryPath) return;
  await save(false);
  emit("page",origin.page);
}
function toggle(id: string) {
  const index = goal.value.steps.findIndex(step => step.card === id);
  if (index >= 0) goal.value.steps.splice(index,1);
  else goal.value.steps.push(newStep(cards.value.find(c => c.id === id)));
}
function recommend() {
  const personal = savedTemplates.value.find(t=>t.name===goal.value.kind);
  if (personal) {
    const {criteria,requireLink,requireReview,requireResult}=personal;
    Object.assign(goal.value,{criteria,requireLink,requireReview,requireResult});
    return;
  }
  const n = templates.indexOf(goal.value.kind);
  goal.value.requireResult = n >= 3 && n <= 5;
  goal.value.requireLink = goal.value.requireReview = n >= 2 && n <= 5;
}
async function refresh() {
  const turn=++generation;
  const selected=goal.value;
  const current=props.view.file;
  const latest=await inspectGoal(bridge,selected,current);
  if (turn!==generation || goal.value!==selected || props.view.file!==current || state.project?.root!==root)
    throw new Error("项目或研究范围已切换，请重新核对。");
  sources.value=latest.sources;
  proofs.value=latest.proofs;
}
onMounted(() => emit("run",async () => {
  storedTemplates = await localResearch.get<CriteriaTemplate[]>("study","personal-criteria");
  savedGoals = await localResearch.get<Goal[]>("study",["goals",root]);
  savedTemplates.value=storedTemplates??[];
  goals.value=savedGoals??[];
  if (goals.value.length) choose(goals.value[0]);
  else if (props.active) toggle(props.active);
  await refresh();
}));
async function save(complete: boolean) {
  const g: Goal = JSON.parse(JSON.stringify(goal.value));
  if (!g.title.trim() || g.steps.some(row => !row.title.trim())) throw new Error("请填写目标和步骤名称。");
  await refresh();
  if (JSON.stringify(g)!==JSON.stringify(goal.value)) throw new Error("内容已变化，请确认后再保存。");
  if (complete) {
    if (!g.steps.length || (check.value.outstanding.length && !manual.value))
      throw new Error(check.value.outstanding.join(" · ") || "请先添加步骤。");
    const frozen=await freezeProject(bridge,project,props.view,sources.value,dirty);
    if (state.project?.root!==root || JSON.stringify(g)!==JSON.stringify(goal.value))
      throw new Error("当前项目或目标已变化，请重新核对。");
    if (g.paper && !Object.hasOwn(frozen.files,g.paper)) throw new Error("未找到当前论文，无法保存里程碑。");
    if (g.steps.some(s=>s.origin&&s.origin.digest!==frozen.files[g.paper])) throw new Error("论文文件已变化，请核对出处并重新选取步骤。");
    g.milestones.unshift(milestone(g,props.view.file,sources.value,check.value,frozen,project.revision));
  }
  const list: Goal[] = JSON.parse(JSON.stringify([g, ...goals.value.filter(item => item.id !== g.id)]));
  if (!await localResearch.putIfCurrent("study",["goals",root],savedGoals,list))
    throw new Error("目标已在其他窗口更新。请先导出这份草稿，再重新打开目标核对。");
  savedGoals=list;
  goals.value = list;
  choose(list[0]);
  emit("saved");
  emit("notice",complete ? "已保留研究里程碑和当时的依据。" : "目标已保存，工作台只显示一行进度。");
}
function confirm(step: Step, index: number) {
  const current = check.value.rows[index];
  if (current.located && !current.blocked) approveStep(step,current.fingerprint,current.parts);
}
function exportGoal() {
  download(new Blob([JSON.stringify(goal.value,null,2)],{type:"application/json"}),"research-goal.json");
}
</script>
<template>
  <ImplementationCompare v-if="comparedRegion" :region="comparedRegion" :links="view.file.links"
    :dirty="hasDraft" @close="compare=''" @jump="(link,line)=>emit('jump',compare,link,line)"/>
  <section class="study-grid">
    <aside>
      <div class="study-row"><strong>研究目标</strong><button @click="choose(newGoal(paper))">＋ 新建</button></div>
      <button v-for="g in goals" :key="g.id" class="study-item" :aria-pressed="g.id === goal.id" @click="choose(g); emit('run',refresh)">
        {{ g.title }}<small>{{ g.kind }} · {{ g.steps.length }} 步 · {{ g.milestones.length }} 个里程碑</small>
      </button>
      <h3>选择原文范围</h3>
      <p>{{ goal.paper || '尚未打开论文' }}</p>
      <GoalCandidates :goal="goal" :cards="cards" :active="active" @run="emit('run',$event)" @add="addCandidates"/>
      <label v-for="c in cards" :key="c.id" class="study-row">
        <input type="checkbox" :checked="goal.steps.some(s => s.card === c.id)" @change="toggle(c.id); emit('run',refresh)">{{ c.label }}
      </label>
      <button v-if="cards.length" @click="cards.forEach(c => { if (!goal.steps.some(s => s.card === c.id)) toggle(c.id) }); emit('run',refresh)">加入全部原文卡片</button>
    </aside>
    <section>
      <div class="study-row">
        <label class="study-field">目标<input v-model="goal.title" placeholder="例如，复现反向采样"></label>
        <label class="study-field">模板<select v-model="goal.kind" @change="recommend"><option v-for="name in [...templates,...savedTemplates.map(t=>t.name)]" :key="name">{{ name }}</option></select></label>
        <button class="primary-button" @click="emit('run',() => save(false))">保存目标</button>
      </div>
      <div class="study-row">
        <strong>已定位 {{ check.linked }}/{{ check.total }}</strong>
        <strong>已复核 {{ check.reviewed }}/{{ check.total }}</strong>
        <strong>结果 {{ check.verified ? check.verified + '/' + check.total : '未验证' }}</strong>
        <button @click="emit('run',refresh)">重新核对磁盘</button>
        <button v-if="progress.changed || affected" :aria-pressed="affected" @click="affected=!affected">{{affected?'显示全部步骤':'只看受影响的 '+progress.changed+' 项'}}</button>
      </div>
      <GoalActivity v-if="goals.some(g=>g.id===goal.id)" :root="root" :goal="goal" @open="emit('activity',$event)" />
      <p>按已确认的连线核对磁盘源码。Python 和 C 系列可检查能定位的调用，包括明确的本地导入或头文件。其他语言核对选中行的文本。</p>
      <div v-if="goal.milestones.length" class="study-row">
        <strong>{{progress.label}}</strong>
        <select v-model="goal.tracking" aria-label="完成后跟踪" @change="affected=false">
          <option value="follow">保留完成记录并标出变化</option>
          <option value="frozen">固定于完成时版本</option>
          <option value="reopen">相关逻辑变化后自动重开</option>
        </select>
        <small v-if="progress.frozen">工作台显示里程碑统计。这里继续核对磁盘上的草稿。</small>
      </div>
      <details v-for="(step,i) in goal.steps" :key="step.id" :open="expanded.has(step.id)" @toggle="toggled(step.id,$event)" v-show="!affected||check.rows[i].stale">
        <summary>{{ i+1 }}　{{ step.title || '新步骤' }}　·　{{ check.rows[i].label }}</summary>
        <p v-if="check.rows[i].changed.length" class="goal-change">
          <strong>需要复核</strong>　{{ check.rows[i].changed.join(' · ') }}
        </p>
        <div class="study-row">
          <label class="study-field">步骤<input v-model="step.title"></label>
          <button :disabled="!i" @click="moveStep(i,-1)">上移</button>
          <button :disabled="i===goal.steps.length-1" @click="moveStep(i,1)">下移</button>
          <button @click="openNewStep(i)">拆分步骤</button>
        </div>
        <div v-if="step.origin" class="study-row">
          <span>{{/\.pdf$/i.test(goal.paper)?'第 '+step.origin.page+' 页':'第 '+step.origin.line+' 行'}} · {{step.origin.quote}}</span>
          <button v-if="/\.pdf$/i.test(goal.paper)&&goal.paper===state.theoryPath" @click="emit('run',()=>showOrigin(step))">保存并回到原页</button>
        </div>
        <label class="study-field">对应原文块
          <select v-model="step.card" @change="emit('run',refresh)">
            <option value="">待定位</option>
            <option v-for="c in cards" :key="c.id" :value="c.id">{{c.label}}</option>
          </select>
        </label>
        <div class="study-row">
          <select v-model="step.intent" aria-label="实现意图"><option>对照原文</option><option>自定义改进</option><option>待适配</option></select>
          <select v-model="step.completion" aria-label="完成程度"><option>未判定</option><option>未实现</option><option>部分实现</option><option>已实现</option></select>
          <select v-model="step.depth" aria-label="复核范围" @change="emit('run', refresh)">
            <option :value="0">只看当前块</option><option :value="1">含直接调用</option><option :value="3">追到第三层</option>
          </select>
          <button v-if="check.rows[i].reviewed" @click="step.reviewed=false">撤销本次复核</button>
          <button v-else :disabled="!check.rows[i].located || check.rows[i].blocked" @click="confirm(step,i)">确认已复核</button>
          <button @click="goal.steps.splice(i,1)">移出范围</button>
        </div>
        <div v-for="(l,j) in check.rows[i].confirmed" :key="l.id">
          <button @click="emit('jump',step.card,l.id)">{{ l.code.path }} · L{{ l.code.start }} ↗</button>
          <p v-if="check.rows[i].parts[j].proof?.warning" role="alert">{{ check.rows[i].parts[j].proof?.warning }}</p>
          <p v-else-if="check.rows[i].parts[j].proof?.names.length">一并核对 {{ check.rows[i].parts[j].proof?.names.join('、') }}</p>
          <small v-else-if="check.rows[i].parts[j].proof?.method==='text'">仅核对选中行文本</small>
          <blockquote>{{ codePart(sources[l.code.path],l.code) || '未能定位，请先复核关联' }}</blockquote>
        </div>
        <button v-if="optionsFor(step.card,check.rows[i].confirmed).links.length >= 2"
          aria-haspopup="dialog" @click="compare=step.card">对照实现</button>
        <label class="study-field">差异与理由<input v-model="step.detail"></label>
        <label class="study-field">外部验证依据<input v-model="step.evidence" :disabled="!check.rows[i].reviewed" placeholder="复核后填写报告路径、数据和结果"></label>
        <button v-if="bridge.pickResearchEvidence" :disabled="!check.rows[i].reviewed" @click="emit('run',()=>evidence(step))">引用报告、图片或数据…</button>
        <small v-if="bridge.pickResearchEvidence">只记录所选路径。请在导出前检查。</small>
        <p v-if="step.evidence && !check.rows[i].reviewed">上次依据已保留，当前版本尚未验证。</p>
        <details v-if="step.priorEvidence?.length"><summary>历史依据 · {{ step.priorEvidence.length }}</summary>
          <p v-for="past in step.priorEvidence" :key="past.date">{{ new Date(past.date).toLocaleString() }}　{{ past.evidence }}</p>
        </details>
      </details>
      <button @click="openNewStep()">＋ 添加手动步骤</button>
      <h3>完成标准</h3>
      <div class="study-row">
        <label><input type="checkbox" v-model="goal.requireLink">已定位</label>
        <label><input type="checkbox" v-model="goal.requireReview">已复核</label>
        <label><input type="checkbox" v-model="goal.requireResult">有结果依据</label>
      </div>
      <label class="study-field">验收说明<input v-model="goal.criteria"></label>
      <details>
        <summary>把标准存为跨项目模板</summary>
        <p>模板只保存勾选的标准和验收说明。请勿在说明中包含项目私有内容。</p>
        <div class="study-row">
          <input v-model="templateName" aria-label="模板名称" maxlength="80" placeholder="新模板名称">
          <button :disabled="!templateName.trim()" @click="emit('run',saveTemplate)">保存模板</button>
        </div>
      </details>
      <label class="study-field">结论<textarea v-model="goal.conclusion"></textarea></label>
      <label class="study-field">下一步<input v-model="goal.next"></label>
      <label class="study-field">待解决的问题<textarea rows="2" v-model="goal.questions"></textarea></label>
      <small>完成时会在本机保存项目快照，跳过隐藏文件、Git 历史和构建目录。</small>
      <p>{{ check.outstanding.join(' · ') }}</p>
      <div class="study-row">
        <label v-if="check.outstanding.length"><input type="checkbox" v-model="manual">保留缺项，手动确认</label>
        <button :disabled="!goal.steps.length || !!check.outstanding.length && !manual" @click="emit('run',() => save(true))">确认完成并保存里程碑</button>
        <button @click="exportGoal">导出目标与历史</button>
      </div>
      <MilestoneList :goal="goal" :sources="sources" :has-draft="dirty" :reload="refresh" @resume="resume"
        @run="emit('run',$event)" @notice="emit('notice',$event)" />
    </section>
  </section>
</template>
<style scoped>
details { border-top: 1px solid var(--line); }
summary { padding-block: var(--space-3); cursor: pointer; }
.study p.goal-change { background:var(--accent-soft); color:var(--accent-strong); border-radius:var(--radius-control); padding:var(--space-2) var(--space-3); }
</style>
