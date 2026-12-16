<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { type Goal } from "../lib/researchGoals";
import { difference, evidenceAt, evolution, fromMilestone, type Milestone } from "../lib/milestones";
import { download, localResearch } from "../lib/researchStore";
import SnapshotView from "./SnapshotView.vue";
import DiffViewer from "./DiffViewer.vue";

const props=defineProps<{
  goal:Goal;
  sources:Record<string,string>;
  hasDraft:(path:string)=>boolean;
  reload:()=>Promise<void>;
}>();
const emit=defineEmits<{run:[action:()=>Promise<void>];notice:[message:string];resume:[v:Milestone,branch:boolean]}>();
const selected=ref("");
const reference=ref("");
const path=ref("");
const report=ref(false);
const version=computed(()=>props.goal.milestones.find(v=>v.date===selected.value)??props.goal.milestones[0]);
const other=computed(()=>props.goal.milestones.find(v=>v.date===reference.value && v!==version.value));
const changes=computed(()=>other.value?difference(other.value,version.value):null);
const original=computed(()=>other.value?.files??props.sources);
const paths=computed(()=>Object.keys(version.value.files));
const text=computed(()=>evolution(props.goal));
const when=(v:Milestone)=>new Date(v.date).toLocaleString();
function select(v:Milestone){
  selected.value=v.date;
  path.value="";
  if (reference.value===v.date) reference.value="";
}
watch(()=>props.goal.id,()=>{selected.value=reference.value=path.value="";report.value=false;});
async function seedCopy(root:string) {
  const next=fromMilestone(props.goal,version.value,true);
  const source={...version.value,snapshot:undefined};
  next.milestones=[source];
  if (!await localResearch.putIfCurrent<Goal[]>("study",["goals",root],undefined,[next]))
    throw new Error("这个位置已有研究记录，已保留原内容。");
}
function exportReport(){
  download(new Blob([text.value],{type:"text/markdown;charset=utf-8"}),"research-evolution.md");
}
</script>
<template>
  <section v-if="version" class="milestones">
    <div class="study-row">
      <strong>里程碑 · {{goal.milestones.length}}</strong>
      <button :aria-expanded="report" @click="report=!report">研究演变报告</button>
    </div>
    <template v-if="report">
      <blockquote class="report">{{text}}</blockquote>
      <button @click="exportReport">导出报告为 Markdown</button>
    </template>
    <div class="study-row">
      <label class="study-field">查看版本
        <select :value="version.date" @change="select(goal.milestones.find(v=>v.date===($event.target as HTMLSelectElement).value)!)">
          <option v-for="v in goal.milestones" :key="v.date" :value="v.date">{{ when(v) }} · {{ v.title||goal.title }}</option>
        </select>
      </label>
      <label class="study-field">对比基准
        <select v-model="reference"><option value="">当前磁盘</option>
          <option v-for="v in goal.milestones.filter(item=>item.date!==version.date)" :key="v.date" :value="v.date">{{when(v)}}</option>
        </select>
      </label>
    </div>
    <div v-if="other && changes" class="version-changes">
      <p>从 {{when(other)}} 到 {{when(version)}}</p>
      <p>新增 {{changes.added.length}} · 修改 {{changes.changed.length}} · 移出 {{changes.removed.length}} · 源码变化 {{changes.paths.length}}</p>
      <p v-if="changes.added.length">新增　{{changes.added.join("、")}}</p>
      <p v-if="changes.changed.length">修改　{{changes.changed.join("、")}}</p>
      <p v-if="changes.removed.length">移出　{{changes.removed.join("、")}}</p>
      <p v-if="changes.paths.length">源码　{{changes.paths.join("、")}}</p>
      <p v-if="version.conclusion!==other.conclusion">原结论　{{other.conclusion||'未填写'}}</p>
    </div>
    <p>{{version.paper??goal.paper}} · {{version.snapshot?.files[version.paper??goal.paper]?.slice(0,12)||"未保存论文版本"}}</p>
    <p v-if="version.status">当时已定位 {{version.status.linked}}/{{version.status.total}} · 已复核 {{version.status.reviewed}}/{{version.status.total}} · 已验证 {{version.status.verified}}/{{version.status.total}}</p>
    <p v-if="version.outstanding.length">当时的缺项　{{version.outstanding.join(" · ")}}</p>
    <blockquote>{{version.conclusion||'尚无结论'}}{{version.criteria?'\n验收说明　'+version.criteria:''}}</blockquote>
    <details>
      <summary>查看 {{version.steps.length}} 个步骤和当时的依据</summary>
      <p v-for="step in version.steps" :key="step.id">{{step.title}}　{{evidenceAt(version,step)}}</p>
    </details>
    <label v-if="paths.length" class="study-field">实现差异
      <select v-model="path"><option value="">选择里程碑文件</option>
        <option v-for="file in paths" :key="file">{{file}}</option>
      </select>
    </label>
    <template v-if="path">
      <p v-if="original[path]===undefined">基准中没有这个文件。</p>
      <p v-else-if="version.files[path]===original[path]">内容一致。</p>
      <template v-else>
        <small>左侧为{{other?'对比基准':'当前磁盘'}}，右侧为所选里程碑</small>
        <DiffViewer :path="path" side-by-side focus-change class="goal-diff" :original="original[path]" :modified="version.files[path]"/>
      </template>
    </template>
    <div class="study-row">
      <button @click="emit('resume',version,false)">恢复到目标草稿</button>
      <button @click="emit('resume',version,true)">另起研究目标</button>
      <small>使用当时的步骤与笔记。项目文件保持不变。</small>
    </div>
    <SnapshotView v-if="version.snapshot" :key="version.date" :base="version.snapshot" :has-draft="hasDraft" :seed-copy="seedCopy"
      :reload="reload" @run="emit('run',$event)" @notice="emit('notice',$event)"/>
  </section>
</template>
<style scoped>
.milestones { margin-top:var(--space-5); padding-top:var(--space-4); border-top:1px solid var(--line); }
.version-changes { background:var(--shell);padding:var(--space-3);border-radius:var(--radius-control);margin-bottom:var(--space-3); }
.study .version-changes p:last-child { margin:0; }
.study .report { max-height:330px; }
summary { padding-block:var(--space-3); cursor:pointer; }
.goal-diff { height:clamp(225px,35vh,420px); }
</style>
