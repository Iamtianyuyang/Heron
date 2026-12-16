<script setup lang="ts">
import { computed, inject, onActivated, onMounted, ref, shallowRef, watch } from "vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { basename } from "../lib/files";
import ProjectCopies from "./ProjectCopies.vue";
import SnapshotView from "./SnapshotView.vue";
import { freezeProject } from "../lib/projectSnapshot";
import { reversedGroup, revisionGroup, writeGroup, recoverGroup, type Recovery } from "../lib/revisionGroup";
import { localResearch } from "../lib/researchStore";
import { revision, revisions, storeRevision, writeRevision, type Revision } from "../lib/researchHistory";
import { saveTheoryRegistry } from "../lib/theoryRegistrySave";
import { changeModes, changePreference, startPreference, startModes, type StartMode } from "../lib/readingPreferences";
import { readTasks,activeTask } from "../lib/researchTasks";
import type { Goal } from "../lib/researchGoals";
import {goalCheckpoint, selectedGoal, type ActivityRequest, type ReturnTarget} from "../lib/goalActivity";
import { snapshotDefault, snapshotTargets } from "../lib/researchResume";
import { storeReadingModes, storeReadingPosition } from "../lib/researchPins";
import { editableText } from "../lib/projectText";
import type { TheoryLinksView } from "../lib/types";
import DiffViewer from "./DiffViewer.vue";

const props = defineProps<{ review?:ActivityRequest; view: TheoryLinksView; active?: string | null; link?: string; hasDraft: (path: string) => boolean }>();
const emit = defineEmits<{ resume:[target:ReturnTarget]; reviewed:[]; run: [action: () => Promise<void>, refresh?: boolean]; notice: [message: string]; pin: []; tasks: []; jump: [id: string, link?: string] }>();
const workspace = inject(WorkspaceKey)!;
const { state } = workspace;
const project = state.project!;
const root = project.root;
const startMode = ref<StartMode>(startPreference(root));
const changeMode=ref(changePreference(root));
async function rememberChangeMode() {
  try {await storeReadingModes(root,startMode.value,changeMode.value);}
  catch {changeMode.value=changePreference(root);emit("notice","未能保存恢复偏好。");}
}
async function changeStartMode() {
  try {
    await storeReadingModes(root,startMode.value,changeMode.value);
    emit("pin");
  } catch {
    startMode.value=startPreference(root);
    emit("notice","无法保存项目启动设置。");
  }
}
const bridge = inject(BridgeKey)!;
const history = shallowRef<Revision[]>([]);
const collecting=ref("");
const goals=shallowRef<Goal[]>([]);
const pickedGoal=ref<string>();
const taskGoal=ref("");
const goalId=computed({
  get:()=>pickedGoal.value??taskGoal.value,
  set:(id:string)=>{pickedGoal.value=id;},
});
async function taskContext(){
  const [book,available]=await Promise.all([readTasks(root),localResearch.get<Goal[]>("study",["goals",root])]);
  const current=activeTask(book);
  collecting.value=current?.title??"";
  goals.value=(available??[]).filter(g=>g.paper===state.theoryPath);
  taskGoal.value=goals.value.some(g=>g.id===current?.goal)?current!.goal:"";
}
function resumeRecord(row:Revision){
  if(!row.card||!row.paper||row.status!=="saved")return;
  emit("resume",{paper:row.paper,card:row.card,link:row.link,entry:{path:row.path,id:row.id}});
}
async function reviewEntry(){
  const request=props.review;
  if (request?.kind!=="entry")return false;
  const row=history.value.find(r=>r.id===request.id && r.status==="saved");
  emit("reviewed");
  if (!row){emit("notice","未找到指定的研究记录。");return false;}
  mode.value="before";
  await inspect(row);
  return true;
}
const selected = shallowRef<Revision>();
const path = ref(state.file?.path ?? "");
const file = ref("");
const mode = ref<"before"|"base"|"latest">("base");
const baseline = ref("");
const action = ref("");
const restoringBase = ref(false);
const restoring = computed(() => restoringBase.value ? base.value : selected.value?.after);
function prepareRestore(initial: boolean) {
  restoringBase.value = initial;
  action.value="restore";
  mode.value="latest";
}
const form = ref<HTMLDetailsElement>();
const reason = ref(""), next = ref(""), conclusion = ref("");
const post = ref(false);
const projectWide=ref(true);
const makePin = ref(true);
const copyPath = ref("");
const active = ref(props.active ?? "");
const cards = computed(() => props.view.file.regions.filter(r => r.theory.path === state.theoryPath));
const targets = computed(()=>snapshotTargets(props.view.file,active.value,path.value,file.value,rows.value));
const pickedTarget = ref<string>();
watch([active,path],()=>{pickedTarget.value=undefined;},{flush:"sync"});
const targetId=computed({
  get:()=>pickedTarget.value??snapshotDefault(targets.value,state.activeLine,props.link),
  set:(value:string)=>{pickedTarget.value=value;},
});
const linked=computed(()=>targets.value.find(item=>item.id===targetId.value));
const labels = { save: "保存", create:"新建文件", snapshot: "研究快照", restore: "回退", copy: "另存副本", agent: "Agent · 待复核" };
const rows = computed(() => history.value.filter(r => r.path === path.value));
const candidates = computed(() => rows.value.filter(r => r.status === "saved"));
const base = computed(() => candidates.value.find(r => r.id === baseline.value)?.after ?? candidates.value.at(-1)?.before ?? file.value);
const original = computed(() => action.value === "restore" ? restoring.value : mode.value === "base" ? base.value : mode.value === "before" ? selected.value?.before : selected.value?.after);
const modified = computed(() => mode.value === "latest" ? file.value : selected.value?.after);
const canSnapshot = computed(() => !!path.value && state.file?.path === path.value && editableText(path.value) && !props.hasDraft(path.value));

async function inspect(row?: Revision) {
  action.value = "";
  if (row) path.value = row.path;
  selected.value = row;
  if(row?.status==="pending"&&row.group)mode.value="before";
  file.value = "";
  baseline.value = await localResearch.get<string>("study",["baseline",root,path.value]) ?? "";
  if (path.value) file.value = (await bridge.readProjectFile(path.value)).content;
}
const interruptions=shallowRef(new Map<string,Recovery>());
const groupGuard=(file:string)=>state.project?.root===root&&!props.hasDraft(file);
function interrupted(rows:Revision[],id:string){
  return rows.filter(r=>r.group?.id===id);
}
async function rollbackPartial(){
  const id=selected.value?.group?.id;
  if(!id||interruptions.value.get(id)!=="mixed")return;
  const rows=interrupted(history.value,id);
  const outcome=await recoverGroup(bridge,root,rows,groupGuard,true);
  if(outcome==="rolled-back"&&state.selectedPath&&rows.some(r=>r.path===state.selectedPath))
    workspace.selectCode(state.selectedPath);
  await load();
  emit("notice",outcome==="rolled-back"?"已将中断的修改组退回写入前。":"磁盘状态已变化，请再次核对。");
}
async function load() {
  await taskContext();
  const initial=await revisions(root);
  const ids=new Set(initial.flatMap(r=>r.status==="pending"&&r.group?[r.group.id]:[]));
  const unresolved=new Map<string,Recovery>();
  let recorded=0;
  for(const id of ids){
    try{
      const result=await recoverGroup(bridge,root,interrupted(initial,id),groupGuard);
      if(result==="changed"||result==="mixed")unresolved.set(id,result);
      else recorded++;
    }catch{unresolved.set(id,"changed");}
  }
  interruptions.value=unresolved;
  if(recorded)emit("notice","已核对 "+recorded+" 组中断记录，源码保持原样。");
  history.value = recorded?await revisions(root):initial;
  if (!await reviewEntry())await inspect(rows.value[0] ?? (!path.value ? history.value[0] : undefined));
}
let mounted = false;
onMounted(() => emit("run", load));
onActivated(() => {
  if (mounted) emit("run", async () => {
    await taskContext();
    const rows=await revisions(root);
    const changed=rows.length!==history.value.length||rows[0]?.id!==history.value[0]?.id;
    history.value=rows;
    if(!await reviewEntry() && changed)await inspect(rows[0]);
  });
  mounted=true;
});
const groupRows = computed(()=>selected.value ? revisionGroup(selected.value,history.value) : []);
const outcomes = { approved:"已复核", changes:"需修改", reverted:"已回退" };
async function reviewGroup(outcome:keyof typeof outcomes) {
  const rows=groupRows.value;
  if (!rows.length || state.project?.root !== root) return;
  if (outcome==="reverted") {
    const recorded=await writeGroup(bridge,root,reversedGroup(project,rows),p=>state.project?.root===root&&!props.hasDraft(p));
    if (state.selectedPath && rows.some(r=>r.path===state.selectedPath)) workspace.selectCode(state.selectedPath);
    if (!recorded) { await load(); throw new Error("整组已回退，快照状态需核对。"); }
  }
  const reviewAt=new Date().toISOString();
  if(!await localResearch.reconcileHistory(root,rows,rows.map(r=>({...r,group:{...r.group!,outcome,reviewAt}}))))
    throw new Error("修改组已有新的复核记录，请重新打开查看。");
  await load();
  emit("notice","修改组"+outcomes[outcome]+"。");
}
async function setBase() {
  await localResearch.put("study",["baseline",root,path.value],baseline.value);
  mode.value = "base";
  emit("notice","已切换此文件的对比基准。");
}
async function snapshot() {
  if (!canSnapshot.value || state.project?.root !== root) throw new Error("请先打开目标文件并保存草稿。");
  const disk = await bridge.readProjectFile(path.value);
  if (disk.content !== state.file?.content) throw new Error("磁盘文件已改变，请重新打开文件核对。");
  const card = cards.value.find(r => r.id === active.value);
  const row = revision(project, path.value, base.value, disk.content, state.theoryPath ?? "", state.activeLine, "snapshot");
  row.status = "saved";
  row.reason = reason.value.trim();
  row.next = next.value.trim();
  row.conclusion = conclusion.value.trim();
  row.card = card?.id;
  const goal=selectedGoal(goals.value,row.paper,goalId.value);
  if(goalId.value&&!goal)throw new Error("目标有变化，请重新选择。");
  if(goal) {
    const latest=await localResearch.get<Goal[]>("study",["goals",root]);
    const confirmed=selectedGoal(latest??[],row.paper,goal.id);
    if(!confirmed||JSON.stringify(confirmed)!==JSON.stringify(goal))
      throw new Error("目标已更新，请重新打开研究记录再创建快照。");
    row.goal=goalCheckpoint(goal);
  }
  const target=linked.value;
  row.link=target?.id;
  if (target) row.range={start:target.start,end:target.end};
  row.selection = state.codeSelection;
  row.registry = props.view.file;
  if (projectWide.value && bridge.captureProjectSnapshot) {
    row.snapshot=await freezeProject(bridge,project,props.view,{[row.path]:row.after},props.hasDraft);
    if (state.project?.root!==root) throw new Error("已经切换项目。");
    row.git={branch:row.snapshot.branch,revision:row.snapshot.revision,dirty:row.snapshot.dirty};
  }
  await storeRevision(root,row);
  await load();
  let message = row.snapshot?"已保存项目快照，共 "+Object.keys(row.snapshot.files).length+" 个文件。":"已保存源码、关联与研究笔记的本机快照。";
  if (card && makePin.value) {
    try {
      await storeReadingPosition(root,row.paper,{card:card.id,link:row.link},{path:row.path,id:row.id});
      emit("pin");
      message += "已固定研究位置。";
    } catch {message += "未能固定研究位置。";}
  }
  if (post.value && card && row.reason) {
    const summary = [card.summary, row.reason, row.next && "下一步 · " + row.next].filter(Boolean).join("\n");
    const updated = { ...card, summary, updatedAt: row.date };
    const registry = { ...props.view.file, regions: props.view.file.regions.map(r => r.id === card.id ? updated : r) };
    if (props.view.warnings.length || props.view.skippedRecords || !await saveTheoryRegistry(registry, root, props.view)) {
      throw new Error(message + "关联已变化或无法写入，原卡片未追加。");
    }
    message += "已追加到原文卡片。";
  }
  reason.value = next.value = conclusion.value = "";
  if (form.value) form.value.open = false;
  post.value = false;
  emit("notice",message);
}
async function reloadSnapshot() {
  const id=selected.value?.id;
  history.value=await revisions(root);
  await inspect(history.value.find(row=>row.id===id));
}
async function seedCopy(destination:string) {
  const selectedRow=selected.value;
  if (!selectedRow?.snapshot) return;
  const copy:Revision={...selectedRow,id:new Date().toISOString()+"-"+crypto.randomUUID(),snapshot:undefined,
    group:undefined,reason:[selectedRow.reason,"来自项目快照 "+selectedRow.snapshot.id.slice(0,10)].filter(Boolean).join("\n")};
  await storeRevision(destination,copy);
  if (copy.card && copy.paper) {
    await storeReadingPosition(destination,copy.paper,{card:copy.card,link:copy.link},{path:copy.path,id:copy.id});
  }
}
async function restore(copy: boolean) {
  const row = selected.value;
  if (!row || row.status !== "saved" || state.project?.root !== root) return;
  const name = copy ? copyPath.value.trim() : row.path;
  if (!name || props.hasDraft(name)) throw new Error("请先处理目标文件的草稿。");
  const target = copy ? row.after : restoring.value;
  if (target === undefined) return;
  const change = revision(project, name, copy ? "" : file.value, target, row.paper, row.line, copy ? "copy" : "restore");
  const recorded = await writeRevision(bridge, root, change);
  if (state.project?.root !== root) return;
  await workspace.refresh();
  if (!copy && state.selectedPath === name) workspace.selectCode(name);
  path.value = name;
  await load();
  emit("notice",(copy ? "已创建源码副本。" : "已回退当前文件，保留现有卡片和笔记，请复核关联。") + (recorded ? "" : "本次记录待核对。"));
}
</script>
<template>
  <section class="study-grid">
    <aside>
      <button class="study-item" @click="emit('tasks')">
        <strong>整理研究记录 ↗</strong>
        <small>{{collecting?"正在收集 · "+collecting:"选择多次保存，或先指定研究任务"}}</small>
      </button>
      <h2>本机历史</h2>
      <label class="study-field">重新打开项目时
        <select v-model="startMode" aria-label="重新打开项目时" @change="changeStartMode">
          <option v-for="(label,mode) in startModes" :key="mode" :value="mode">{{ label }}</option>
        </select>
      </label>
      <label class="study-field">断点代码有变化时
        <select v-model="changeMode" @change="rememberChangeMode">
          <option v-for="(label,mode) in changeModes" :key="mode" :value="mode">{{label}}</option>
        </select>
      </label>
      <ProjectCopies :row="selected" @run="emit('run',$event)" />
      <button v-if="state.file" class="study-item" :aria-pressed="!selected" @click="path = state.file.path; emit('run',() => inspect())">
        当前文件<small>{{ state.file.path }}</small>
      </button>
      <p v-if="!history.length">首次保存前会自动保留原始版本。研究快照可以补充修改理由和下一步。</p>
      <button v-for="row in history" :key="row.id" class="study-item" :aria-pressed="selected?.id === row.id"
        :title="row.path" @click="emit('run',() => inspect(row))">
        {{ row.status === 'pending' ? '未确认' : row.group?.outcome ? (row.kind==='agent'?'Agent · ':'')+outcomes[row.group.outcome] : labels[row.kind] }} · {{ basename(row.path) }}
        <small>{{ new Date(row.date).toLocaleString() }} · L{{ row.line }}</small>
        <span v-if="row.reason">{{ row.reason.slice(0,65) }}</span>
      </button>
    </aside>
    <section>
      <h2>{{ path || '请先打开源码' }}</h2>
      <details ref="form" v-if="path" :open="!selected">
        <summary>创建研究快照</summary>
        <p v-if="!canSnapshot">请先在工作台打开这个文件并保存草稿。</p>
        <form v-else @submit.prevent="emit('run',snapshot,true)">
          <div v-if="bridge.captureProjectSnapshot" class="study-row">
            <label><input type="checkbox" v-model="projectWide">保存整个项目</label>
            <small v-if="projectWide">按磁盘内容保存，跳过隐藏文件、Git 历史和构建目录。仅在本机保留。</small>
            <small v-else>只存当前文件、关联和本次笔记。</small>
          </div>
          <label v-if="goals.length" class="study-field">所属研究目标<select v-model="goalId" aria-label="所属研究目标">
            <option value="">独立保存</option>
            <option v-for="g in goals" :key="g.id" :value="g.id">{{g.title}}</option>
          </select></label>
          <label class="study-field">论文位置<select v-model="active">
            <option value="">只记录文件</option><option v-for="c in cards" :key="c.id" :value="c.id">{{ c.label }}</option>
          </select></label>
          <label v-if="targets.length" class="study-field">源码位置<select v-model="targetId" aria-label="源码位置">
            <option value="">当前光标 · L{{ state.activeLine }}</option>
            <option v-for="t in targets" :key="t.id" :value="t.id">{{ t.symbol || '代码块' }} · L{{ t.start }}–{{ t.end }}</option>
          </select></label>
          <label class="study-field">修改理由与理论依据<textarea v-model="reason" rows="2" placeholder="为什么做这次改动？"></textarea></label>
          <div class="study-row">
            <label class="study-field">结论<input v-model="conclusion" placeholder="可留空"></label>
            <label class="study-field">下一步<input v-model="next" placeholder="下次要解决的问题"></label>
          </div>
          <div v-if="active" class="study-row">
            <label><input v-model="makePin" type="checkbox">固定为研究位置</label>
            <label><input v-model="post" type="checkbox" :disabled="!reason.trim()">将理由和下一步追加到原文卡片</label>
          </div>
          <button class="primary-button">保存研究快照</button>
        </form>
      </details>
      <template v-if="selected">
        <SnapshotView v-if="selected.snapshot" :key="selected.id" :base="selected.snapshot" :has-draft="hasDraft"
          :seed-copy="seedCopy" :reload="reloadSnapshot" @run="emit('run',$event)" @notice="emit('notice',$event)"/>
        <div v-if="selected.goal" class="study-row checkpoint-goal">
          <strong>{{selected.goal.title}}</strong>
          <small>{{selected.goal.kind}} · {{selected.goal.steps}} 步</small>
          <span v-if="selected.goal.questions">当时的问题 · {{selected.goal.questions}}</span>
        </div>
        <blockquote v-if="selected.reason || selected.next || selected.conclusion">{{ [selected.reason, selected.conclusion, selected.next && '下一步 · ' + selected.next].filter(Boolean).join('\n') }}</blockquote>
        <section v-if="selected.status==='pending'&&selected.group" class="group-recovery">
          <h3>写入中断 · {{selected.group.files.length}} 份文件</h3>
          <p v-for="file in selected.group.files" :key="file">{{file}}</p>
          <template v-if="interruptions.get(selected.group.id)==='mixed'">
            <p>只有部分文件已写入。回退仅还原仍与本次修改完全相同的文件。</p>
            <button v-if="action!=='undo-partial'" @click="action='undo-partial'">回退已写入的部分…</button>
            <template v-else>
              <button @click="emit('run',rollbackPartial)">确认还原中断的修改组</button>
              <button @click="action=''">取消</button>
            </template>
          </template>
          <p v-else>文件已变化、有未保存内容或记录不全。请逐个查看差异，原稿和当前文件均已保留。</p>
          <button @click="emit('run',load)">重新核对磁盘</button>
        </section>
        <details v-if="groupRows.length">
          <summary>修改组 · {{ groupRows.length }} 个文件 · {{ selected.group?.outcome ? outcomes[selected.group.outcome] : '待复核' }}</summary>
          <p v-if="selected.group?.recovery">从中断中核对 · {{ new Date(selected.group.recovery.at).toLocaleString() }}</p>
          <p v-if="selected.group?.agent">{{ selected.group.agent.label }} · {{selected.group.agent.fingerprint}}</p>
          <p>关联 {{ selected.group?.links.join("、") }}</p>
          <p v-if="selected.group?.origin">来源 · {{ selected.group.origin.label }}</p>
          <p v-for="part in selected.group?.parts" :key="part.links[0]">
            {{part.title}} · {{part.links.join("、")}}<span v-if="part.requires.length"> · 依赖 {{part.requires.join("、")}}</span>
          </p>
          <p v-if="selected.group?.deferred.length">另行处理 {{ selected.group.deferred.join("、") }}</p>
          <p v-if="selected.group?.reviewAt">{{ new Date(selected.group.reviewAt).toLocaleString() }}</p>
          <button v-for="member in groupRows" :key="member.id" class="study-item" @click="emit('run',() => inspect(member))">{{ member.path }}</button>
          <div v-if="selected.group?.outcome!=='reverted'" class="study-row">
            <button @click="emit('run',()=>reviewGroup('approved'))">整组通过</button>
            <button @click="emit('run',()=>reviewGroup('changes'))">需要修改</button>
            <button @click="action='group'">整组回退…</button>
          </div>
        </details>
        <p v-if="selected.git.revision">{{ selected.git.branch }} · {{ selected.git.revision }}</p>
        <div class="study-row">
          <button v-if="selected.status==='saved'&&selected.kind==='snapshot'&&selected.card" @click="resumeRecord(selected)">从此断点继续</button>
          <button v-if="selected.card" @click="emit('jump',selected.card,selected.link)">回到原文 ↗</button>
          <button :aria-pressed="mode==='base'" @click="action='';mode='base'">与基准对比</button>
          <button :aria-pressed="mode==='before'" @click="action='';mode='before'">本次改动</button>
          <button :aria-pressed="mode==='latest'" @click="action='';mode='latest'">与磁盘对比</button>
          <select v-if="mode==='base'" v-model="baseline" aria-label="对比基准" @change="emit('run',setBase)">
            <option value="">初始基准</option>
            <option v-for="r in candidates" :key="r.id" :value="r.id">{{ labels[r.kind] }} · {{ new Date(r.date).toLocaleString() }}</option>
          </select>
        </div>
        <p v-if="original === modified">所选版本内容相同。</p>
        <DiffViewer v-else-if="original !== undefined && modified !== undefined" class="history-diff" focus-change :original="original" :modified="modified" :path="path"/>
        <div v-if="selected.status === 'saved'" class="study-row">
          <button :disabled="selected.after === file" @click="prepareRestore(false)">回退当前文件…</button>
          <button :disabled="base === file" @click="prepareRestore(true)">回到对比基准…</button>
          <button @click="action='copy'">另存源码副本…</button>
        </div>
        <form v-if="action==='group'" @submit.prevent="emit('run',()=>reviewGroup('reverted'))">
          <p>将还原 {{ groupRows.map(r=>r.path).join('、') }}。有后续修改时整组停止。</p>
          <button class="primary-button">确认回退整组</button><button type="button" @click="action=''">取消</button>
        </form>
        <form v-else-if="selected.status==='saved'&&(action==='copy'||action==='restore')" @submit.prevent="emit('run',() => restore(action==='copy'))">
          <label v-if="action==='copy'" class="study-field">项目内新路径<input v-model="copyPath" required placeholder="code/variant.py"></label>
          <p v-else>将用{{ restoringBase ? "所选对比基准" : "左侧所选版本" }}替换 {{ path }}，保留卡片和笔记。写入前会记录当前版本。</p>
          <button class="primary-button">{{ action==='copy' ? '确认新建副本' : '确认回退文件' }}</button>
          <button type="button" @click="action=''">取消</button>
        </form>
      </template>
    </section>
  </section>
</template>
<style scoped>
.group-recovery { padding:var(--space-3); margin-bottom:var(--space-4); background:var(--shell); border-radius:var(--radius-group); }
.group-recovery h3 { margin-top:0; }
details { margin: var(--space-3) 0; }
summary { color: var(--accent-strong); cursor: pointer; padding-block: var(--space-2); }
.history-diff { height: clamp(220px,42vh,560px); border: 1px solid var(--line); border-radius: var(--radius-control); margin-bottom: var(--space-3); }
</style>
