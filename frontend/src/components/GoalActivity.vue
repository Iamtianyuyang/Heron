<script setup lang="ts">
import { onActivated, onBeforeUnmount, ref, shallowRef, watch } from "vue";
import type { Goal } from "../lib/researchGoals";
import { revisions } from "../lib/researchHistory";
import { readTasks } from "../lib/researchTasks";
import { activityForGoal, type ActivityRequest } from "../lib/goalActivity";
import { basename } from "../lib/files";
import { errorMessage } from "../lib/errors";

const props=defineProps<{root:string;goal:Goal}>();
const emit=defineEmits<{open:[request:ActivityRequest]}>();
const panel=ref<HTMLDetailsElement>();
const activity=shallowRef<ReturnType<typeof activityForGoal>>();
const error=ref("");
let pending=0;
async function refresh(){
  const current=++pending;
  const {root,goal}=props;
  error.value="";
  if(!panel.value?.open)return;
  try{
    const [tasks,rows]=await Promise.all([readTasks(root),revisions(root)]);
    if(current===pending)activity.value=activityForGoal(goal,tasks,rows);
  } catch(e){
    if(current===pending){activity.value=undefined;error.value=errorMessage(e);}
  }
}
watch(()=>[props.goal.id,props.root],()=>{activity.value=undefined;void refresh();});
onActivated(refresh);
onBeforeUnmount(()=>{pending++;});
const date=(s:string)=>new Date(s).toLocaleString();
</script>
<template>
  <details ref="panel" class="goal-activity" @toggle="refresh">
    <summary>任务、修改与研究断点</summary>
    <p v-if="error" role="alert">{{error}} <button @click="refresh">重新读取</button></p>
    <div v-else-if="activity" class="activity-body">
      <div class="study-row">
        <strong>{{activity.tasks.length}} 项任务 · {{activity.edits.length}} 次修改 · {{activity.checkpoints.length}} 个断点</strong>
        <button @click="emit('open',{kind:'new',id:goal.id})">为此目标新建任务</button>
      </div>
      <p v-if="!activity.checkpoints.length">保存研究快照时选取此目标，可在这里找到原处和下一步。</p>
      <button v-for="r in activity.checkpoints" :key="r.id" class="entry checkpoint"
        @click="emit('open',{kind:'entry',id:r.id})">
        <span>断点</span><span>{{r.next||r.reason||r.goal?.next||r.goal?.title}}<small>{{basename(r.path)}} · L{{r.line}} · {{date(r.date)}}</small></span>
        <span>查看差异 ›</span>
      </button>
      <button v-for="t in activity.tasks" :key="t.id" class="entry" @click="emit('open',{kind:'task',id:t.id})">
        <span>任务</span><span>{{t.title}}<small v-if="t.next||t.conclusion">{{t.next||t.conclusion}}</small></span>
        <span>整理记录 ›</span>
      </button>
      <details v-if="activity.edits.length">
        <summary>查看 {{activity.edits.length}} 次源码修改</summary>
        <button v-for="r in activity.edits" :key="r.id" class="entry"
          @click="emit('open',{kind:'entry',id:r.id})">
          <span>修改</span><span>{{r.path}} · L{{r.line}}<small>{{date(r.date)}}</small></span>
          <span>查看差异 ›</span>
        </button>
      </details>
    </div>
    <p v-else>正在读取当前目标的本机记录…</p>
  </details>
</template>
<style scoped>
.goal-activity { border-block:1px solid var(--line); margin-block:var(--space-2); }
summary { padding:var(--space-2) 0; cursor:pointer; font-weight:500; color:var(--ink); }
.activity-body { max-height:32vh; overflow:auto; scrollbar-gutter:stable; padding:0 var(--space-2) var(--space-2) 0; }
.study .activity-body .entry { display:grid; grid-template-columns:auto minmax(0,1fr) auto; gap:var(--space-3); align-items:center;
  width:100%; text-align:left; height:auto; padding:var(--space-2); background:transparent; border:0;
  border-top:1px solid var(--line); border-radius:0; white-space:normal; overflow-wrap:anywhere; }
.study .activity-body .entry:hover { background:var(--accent-soft); }
.entry span:first-child,.entry span:last-child { color:var(--accent-strong); font-size:var(--type-label); }
.entry small { display:block; margin-top:var(--space-1); }
</style>
