<script setup lang="ts">
import { computed, inject, onActivated, onMounted, ref, shallowRef, watch } from "vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import { revisions, type Revision } from "../lib/researchHistory";
import { localResearch } from "../lib/researchStore";
import { activeTask, eligible, inbox, newTask, readTasks, reviseBook, storeTask, type TaskBook, type StudyTask, type TaskGroup } from "../lib/researchTasks";
import { sourceChanges, asPatch } from "../lib/sourceChanges";
import type { Goal } from "../lib/researchGoals";
import type {ActivityRequest} from "../lib/goalActivity";
import type { TheoryLinksView } from "../lib/types";
import { basename } from "../lib/files";
import TaskSuggestions from "./TaskSuggestions.vue";

const props=defineProps<{review?:ActivityRequest;active?:string|null;view:TheoryLinksView}>();
const emit=defineEmits<{reviewed:[];back:[];dirty:[value:boolean];run:[action:()=>Promise<void>];notice:[text:string];jump:[id:string]}>();
const {state}=inject(WorkspaceKey)!;
const root=state.project!.root;
const paper=state.theoryPath??"";
const book=shallowRef<TaskBook>();
const rows=shallowRef<Revision[]>([]);
const goals=shallowRef<Goal[]>([]);
const blank=()=>newTask(paper,props.active??"");
const task=ref<StudyTask>(blank());
const collecting=ref(false);
const current=computed(()=>activeTask(book.value));
const pending=computed(()=>inbox(task.value,rows.value));
const picked=computed(()=>rows.value.filter(r=>task.value.rows.includes(r.id)));
const cards=computed(()=>props.view.file.regions.filter(r=>r.theory.path===task.value.paper&&!r.muted));
const query=ref("");
const filter=ref<"all"|"task"|"picked">("all");
const displayed=computed(()=>rows.value.filter(r=>(filter.value==="all"||task.value.rows.includes(r.id)||
  filter.value==="task"&&r.task===task.value.id)&&r.path.toLowerCase().includes(query.value.toLowerCase().trim())));
const preview=shallowRef<Revision>();
const patch=computed(()=>preview.value?asPatch(sourceChanges(preview.value.before,preview.value.after)).slice(0,8000):"");
const isNew=computed(()=>!book.value?.items.some(t=>t.id===task.value.id));
const unsaved=ref("");
const changing=ref<StudyTask>();
const fingerprint=()=>JSON.stringify([task.value,collecting.value]);
const changed=computed(()=>unsaved.value&&fingerprint()!==unsaved.value);
watch(changed,value=>emit("dirty",!!value));
const types={save:"保存",create:"新建",restore:"回退",agent:"Agent",copy:"副本",snapshot:"快照"};
function open(t:StudyTask) {
  task.value=JSON.parse(JSON.stringify(t));
  collecting.value=book.value?.active===t.id;
  query.value="";
  filter.value=t.updated?"task":"all";
  preview.value=undefined;
  changing.value=undefined;
  unsaved.value=!t.updated&&t.title?"proposal":fingerprint();
  emit("notice","");
}
function switchTask(t:StudyTask){
  if(changed.value)changing.value=t;
  else open(t);
}
function useGroup(g:TaskGroup) {
  const proposed={...blank(),title:g.title,notes:g.summary,rows:g.ids.slice()};
  // Never let an AI label rewrite a saved task or the user's conclusion.
  if(changed.value&&(task.value.title||task.value.notes||task.value.purpose||task.value.theory||task.value.next||
    task.value.conclusion||task.value.goal||collecting.value||!isNew.value))changing.value=proposed;
  else open(proposed);
}
function acceptPending() {
  task.value.rows=[...new Set([...task.value.rows,...pending.value.map(r=>r.id)])];
}
function useCard(){
  const card=cards.value.find(c=>c.id===task.value.card);
  if(card)task.value.theory=[task.value.theory,card.label+" · "+(card.summary||card.theory.start.text)].filter(Boolean).join("\n\n");
}
async function refresh(){
  const [history,available]=await Promise.all([revisions(root),localResearch.get<Goal[]>("study",["goals",root])]);
  rows.value=history.filter(eligible);
  goals.value=available??[];
}
function reviewTask(){
  const request=props.review;
  if(!request||request.kind==="entry")return false;
  const goal=goals.value.find(g=>g.id===request.id);
  const target=request.kind==="task" ? book.value?.items.find(t=>t.id===request.id)
    : goal?{...newTask(goal.paper,goal.steps.find(s=>s.card===props.active)?.card),goal:goal.id}:undefined;
  emit("reviewed");
  if(!target){emit("notice","记录已变化，请回到研究目标重新选择。");return false;}
  switchTask(target);
  return true;
}
let mounted=false;
onMounted(()=>emit("run",async()=>{
  book.value=await readTasks(root);
  await refresh();
  if(!reviewTask())open(current.value??book.value?.items[0]??blank());
  mounted=true;
}));
onActivated(()=>{if(mounted)emit("run",async()=>{
  await refresh();
  if(props.review?.kind==="task"&&!changed.value)book.value=await readTasks(root);
  reviewTask();
});});
async function persist() {
  if(state.project?.root!==root)throw new Error("项目已切换，请重新打开。");
  const next=reviseBook(book.value,task.value,rows.value,collecting.value);
  await storeTask(root,book.value,next);
  book.value=next;
  open(next.items[0]);
  emit("notice",task.value.rows.length?"已整理 "+task.value.rows.length+" 次保存，可在写作中引用。":"已指定研究任务。下次保存将进入待整理列表。");
}
</script>
<template>
  <section class="study-grid task-editor">
    <aside>
      <div class="study-row">
        <button @click="emit('back')">← 本机历史</button>
        <button @click="switchTask(blank())">新建任务</button>
      </div>
      <p v-if="!book?.items.length">默认只记录文件变化。可以事后整理，也可以在动手前指定任务。</p>
      <button v-for="t in book?.items" :key="t.id" class="study-item" :aria-pressed="t.id===task.id" @click="switchTask(t)">
        {{t.title}}<small>{{t.id===current?.id?'正在收集 · ':''}}{{t.rows.length}} 次已整理 · {{new Date(t.updated).toLocaleDateString()}}</small>
      </button>
      <h3>已保存的操作 · 选中 {{picked.length}} 次</h3>
      <div class="filters">
        <select v-model="filter" aria-label="显示操作"><option value="all">全部操作</option><option value="task">此任务</option><option value="picked">已勾选</option></select>
        <input v-model="query" type="search" placeholder="筛选文件" aria-label="筛选操作文件">
      </div>
      <button v-if="pending.length" @click="acceptPending">勾选 {{pending.length}} 次待整理的保存</button>
      <p v-if="!displayed.length">没有匹配的操作。</p>
      <div v-for="r in displayed" :key="r.id" class="save-option">
        <label :title="r.path">
          <input v-model="task.rows" type="checkbox" :value="r.id">
          <span>{{basename(r.path)}} · L{{r.line}}<small>{{types[r.kind]}} · {{new Date(r.date).toLocaleString()}}</small></span>
        </label>
        <button :aria-pressed="preview?.id===r.id" @click="preview=preview?.id===r.id?undefined:r">差异</button>
      </div>
    </aside>
    <section>
      <div class="task-actions study-row">
        <h2>{{isNew?"新建研究记录":"整理研究记录"}}</h2>
        <span v-if="changed">未保存</span>
        <button class="primary-button" :disabled="!task.title.trim()" @click="emit('run',persist)">保存研究记录</button>
      </div>
      <div v-if="changing" role="alert">
        <p>当前记录的修改还没保存。要放弃修改并切换吗？</p>
        <button @click="open(changing)">放弃并切换</button><button @click="changing=undefined">留在这里</button>
      </div>
      <template v-if="preview"><strong>{{preview.path}}</strong><pre>{{patch}}</pre></template>
      <div class="study-row">
        <label class="study-field">任务名称<input v-model="task.title" maxlength="100" placeholder="例如，核对反向采样的起点"></label>
        <label class="study-field">关联研究目标
          <select v-model="task.goal"><option value="">暂不指定</option>
            <option v-for="g in goals.filter(g=>g.paper===task.paper)" :key="g.id" :value="g.id">{{g.title}}</option>
          </select>
        </label>
      </div>
      <label class="study-row"><input v-model="collecting" type="checkbox">将项目中后续手动保存收集到这个任务</label>
      <p v-if="collecting">{{current && current.id!==task.id?"保存后将暂停「"+current.title+"」。":""}}新操作只进待整理列表，确认后才更新写作引用。</p>
      <TaskSuggestions :rows="rows" :picked="picked" @notice="emit('notice',$event)" @use="useGroup"/>
      <label class="study-field">研究目的<input v-model="task.purpose" maxlength="500" placeholder="这几次修改想解决什么问题？"></label>
      <div v-if="cards.length" class="study-row">
        <label class="study-field">理论卡片<select v-model="task.card"><option value="">暂不关联</option>
          <option v-for="c in cards" :key="c.id" :value="c.id">{{c.label}}</option>
        </select></label>
        <button :disabled="!task.card" @click="useCard">摘录理论依据</button>
        <button :disabled="!task.card||!!changed" @click="emit('jump',task.card)">返回原文</button>
      </div>
      <label class="study-field">理论依据<textarea v-model="task.theory" rows="2"></textarea></label>
      <label class="study-field">我的理解<textarea v-model="task.notes" rows="3" placeholder="核对摘要，补上自己的解释"></textarea></label>
      <label class="study-field">结论<input v-model="task.conclusion" placeholder="没有验证的结论可以留空"></label>
      <label class="study-field">下一步<input v-model="task.next"></label>
    </section>
  </section>
</template>
<style scoped>
.task-actions {justify-content:space-between;}
.task-actions h2 {margin:0 auto 0 0;}
.filters {display:grid;grid-template-columns:auto minmax(0,1fr);gap:var(--space-2);margin-bottom:var(--space-3);}
.save-option,.save-option label {display:flex;align-items:center;gap:var(--space-2);}
.save-option {padding-block:var(--space-2);border-bottom:1px solid var(--line);}
.save-option label {flex:1;min-width:0;cursor:pointer;}
.save-option small {display:block;font-size:var(--type-meta);}
.task-editor pre {padding:var(--space-3);border:1px solid var(--line);background:var(--shell);font:inherit;font-family:var(--mono);max-height:26vh;overflow:auto;white-space:pre-wrap;}
</style>

