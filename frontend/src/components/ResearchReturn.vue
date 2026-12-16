<script setup lang="ts">
import { computed, inject, onMounted, onBeforeUnmount, ref, shallowRef } from "vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { NavigationKey } from "../composables/useNavigation";
import type { HistoryPointer } from "../lib/goalActivity";
import { localResearch } from "../lib/researchStore";
import { lineMatches,resumeRange,type Revision } from "../lib/researchHistory";
import { readReadingPin } from "../lib/theorySession";
import { type SavedOutline, readSuggestion, findMovedSource, reviewResume, restoredSelection,type MovedChoice } from "../lib/researchResume";
import { changePreference } from "../lib/readingPreferences";
import type {CodeSelection} from "../lib/types";
import SourceExcerpt from "./SourceExcerpt.vue";
import { errorMessage } from "../lib/errors";
import DiffViewer from "./DiffViewer.vue";

const props = defineProps<{ entry?:HistoryPointer; paper: string; card: string; link?: string; hasDraft: (path: string) => boolean }>();
const emit = defineEmits<{ close: []; fallback: []; history: [entry:HistoryPointer]; outline:[mark:SavedOutline] }>();
const { state } = inject(WorkspaceKey)!;
const root = state.project!.root;
const navigation = inject(NavigationKey)!;
const bridge = inject(BridgeKey)!;
const snapshot = shallowRef<Revision>();
const range = ref<ReturnType<typeof resumeRange>>();
const message = ref("");
const expanded = ref(false);
let disposed = false;
const valid = () => !disposed && state.project?.root === root && state.theoryPath === props.paper;
const target=ref("");
const dependency=shallowRef<Awaited<ReturnType<typeof reviewResume>>["dependency"]>();
const moved=ref<MovedChoice[]>([]);
const savedOnly=ref(false);
const note=ref("");
const hint=ref(false);
const movedPath=computed(()=>snapshot.value&&target.value&&target.value!==snapshot.value.path?target.value:"");
const preference=changePreference(root);
let selection:CodeSelection|undefined;
let cursor=1;
let originalStart=1;
let originalEnd=1;
const title = computed(() => {
  if (message.value) return message.value;
  if (dependency.value) return "直接调用 "+dependency.value.name+" 已变化 · 请复核";
  switch (range.value?.status) {
    case "ambiguous": return "有多处相同代码，请选择位置";
    case "unknown": return "原函数无法可靠定位，请核对快照和当前位置";
    case "changed": return "源码已变化 · 请复核";
    default: return (hint.value?"最近修改 · L":"研究位置 · L") + range.value?.line;
  }
});
const original=computed(()=>dependency.value?.original??range.value?.original??"");
const latest=computed(()=>dependency.value?.latest??range.value?.latest??"");
function open(line:number,restoreCursor=false){
  if(!valid()||!target.value)return;
  if (props.hasDraft(target.value)){message.value="已有草稿，保留当前编辑位置";return;}
  navigation.openCode(target.value,line,restoreCursor?selection:undefined);
}
async function openCall(){
  const call=dependency.value;
  if(!call||!valid())return;
  if(!call.path){open(call.afterLine);return;}
  const file=await bridge.readProjectFile(call.path).catch(()=>undefined);
  if(!valid()||dependency.value!==call)return;
  if(!file||props.hasDraft(call.path)||
     file.content.split(/\r?\n/).slice(call.afterLine-1,call.afterLine-1+call.latest.split("\n").length).join("\n")!==call.latest){
    message.value="调用位置已变化或存在草稿，请重新核对。";return;
  }
  navigation.openCode(call.path,call.afterLine);
}
async function show(row:Revision,path:string,text:string) {
  const result=await reviewResume(bridge,row,text,originalStart,originalEnd,path);
  if(!valid()) return;
  if(props.hasDraft(path)){message.value="已有草稿，保留当前编辑位置";return;}
  target.value=path;
  note.value=result.warning??"";
  const current=range.value=result.location;
  dependency.value=result.dependency;
  const unchanged=current.status==="located"&&!result.dependency&&!result.warning;
  if(current.status==="located"){
    if (unchanged && props.link && path===row.path && current.original===current.latest && current.latest.trim()) {
      emit("outline",{paper:props.paper,card:props.card,link:props.link,path,
        start:current.line,end:current.line+current.latest.split("\n").length-1,snippet:current.latest});
    }
    selection=restoredSelection(row,path,text,originalStart,originalEnd,current.line);
    cursor=current.line+Math.max(0,Math.min(originalEnd-originalStart,row.line-originalStart));
  }else{
    selection=undefined;
    cursor=current.line;
  }
  if (current.status==="ambiguous")return;
  savedOnly.value=!unchanged&&(preference==="snapshot"||current.status==="unknown"||!!result.warning);
  expanded.value=!unchanged&&preference!=="notice";
  if(unchanged || (preference==="diff" && current.status!=="unknown")) open(cursor,true);
}
async function acceptMoved(option:MovedChoice){
  const row=snapshot.value;
  if(!row || !valid())return;
  try{
    const {content}=await bridge.readProjectFile(option.path);
    if(!valid())return;
    const needle=row.after.split(/\r?\n/).slice(originalStart-1,originalEnd).join("\n");
    if (option.exact?content!==row.after:!lineMatches(content,needle).includes(option.line)) {
      message.value="候选位置已变化，请重新打开断点。";return;
    }
    moved.value=[];
    message.value="";
    await show(row,option.path,content);
    if(range.value?.status==="ambiguous") open(option.line);
  }catch(e){message.value=errorMessage(e);}
}
async function findAlternative(row:Revision){
  if(!valid())return;
  const scan=await findMovedSource(bridge,state.project!,row,originalStart,originalEnd,valid);
  if(!valid())return;
  if(scan.unique) {await acceptMoved(scan.choices[0]);return;}
  savedOnly.value=true;
  expanded.value=preference!=="notice";
  range.value=resumeRange(row.after,row.after,originalStart,originalEnd);
  moved.value=scan.choices;
  message.value=scan.choices.length?"原文件已移走，选择可能的新位置":"原文件未找到，已保留只读快照";
  note.value=(scan.complete?"":"仅检查了部分同类型源码。")+"打开位置不会改写原连线。需要更新时，可在「连线」里改接。";
}
async function restore(){
  const key=root+"::"+props.paper;
  const pinned=readReadingPin(key);
  const suggested=readSuggestion(key);
  let pointer=props.entry??(pinned?await localResearch.get<HistoryPointer>("study",["resume",key]):undefined);
  if(!pinned&&!pointer&&suggested?.card===props.card&&suggested.link===props.link){
    pointer=suggested;hint.value=!pinned && !suggested.recovered;
  }
  const row=pointer&&await localResearch.get<Revision>("history",[root,pointer.path,pointer.id]);
  if (!valid())return;
  if(!row||row.status!=="saved"||row.paper!==props.paper||row.path!==pointer?.path||row.id!==pointer?.id||row.card!==props.card||row.link!==props.link){emit("fallback");return;}
  snapshot.value=row;
  if(props.hasDraft(row.path)){message.value="已有草稿，保留当前编辑位置";return;}
  const anchor=row.range??row.registry?.links.find(l=>l.id===row.link)?.code;
  originalStart=anchor?.start??Math.max(1,row.line-3);
  originalEnd=anchor?.end??row.line+4;
  let content:string;
  try{content=(await bridge.readProjectFile(row.path)).content;}
  catch(e){
    if(errorMessage(e).includes("文件不存在")){
      await findAlternative(row);return;
    }
    savedOnly.value=expanded.value=true;
    range.value=resumeRange(row.after,row.after,originalStart,originalEnd);
    message.value="无法打开原文件，已保留只读快照";
    note.value=errorMessage(e);return;
  }
  await show(row,row.path,content);
}
onMounted(() => { void restore().catch(e => { message.value = errorMessage(e); }); });
onBeforeUnmount(() => { disposed = true; });
</script>
<template>
  <section v-if="snapshot || message" class="return-note" :class="{expanded}" aria-label="研究断点">
    <header>
      <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true">
        <path d="M3 4v5h5M3 9a7 7 0 1 1 1.6 5.6M10 6v4l3 2"/>
      </svg>
      <strong>{{ title }}</strong><button v-if="snapshot" @click="emit('history',{id:snapshot.id,path:snapshot.path})">查看历史</button>
      <button v-if="range && range.status !== 'ambiguous'" @click="expanded = !expanded">{{ expanded ? '收起' : '查看原处' }}</button>
      <button v-if="range&&target&&expanded&&range.status!=='ambiguous'&&!note" @click="savedOnly=!savedOnly">{{savedOnly?'对比最新版':'只读快照'}}</button>
      <button v-if="range&&target&&range.status!=='ambiguous'&&(range.status!=='located'||dependency||note)" @click="open(cursor,true)">继续到最新版</button>
      <button v-if="dependency" @click="openCall">查看调用 L{{dependency.afterLine}}</button>
      <button aria-label="收起研究断点" @click="emit('close')">×</button></header>
    <p v-if="movedPath">已定位到 {{movedPath}}，原连线未改动。</p>
    <p v-if="note">{{note}}</p>
    <div v-if="moved.length" class="moved-choices">
      <button v-for="choice in moved" :key="choice.path+':'+choice.line" @click="acceptMoved(choice)">{{choice.path}} · L{{choice.line}}</button>
    </div>
    <p v-if="snapshot?.reason">{{ snapshot.reason }}</p>
    <p v-if="snapshot?.goal">目标 · {{snapshot.goal.title}}{{snapshot.goal.questions?' · '+snapshot.goal.questions:''}}</p>
    <p v-if="snapshot?.next||snapshot?.goal?.next">下一步 · {{snapshot.next||snapshot.goal?.next}}</p>
    <template v-if="range?.status === 'ambiguous'">
      <button v-for="n in range.matches" :key="n" @click="open(n); emit('close')">L{{ n }}</button>
    </template>
    <SourceExcerpt v-else-if="expanded&&range&&snapshot&&savedOnly" class="return-change" label="断点只读快照"
      :path="dependency?.path??snapshot.path" :text="original" :first="dependency?.beforeLine??originalStart"/>
    <DiffViewer v-else-if="expanded&&range&&snapshot" side-by-side focus-change class="return-change"
      :first-line="dependency?.beforeLine??originalStart" :modified-first-line="dependency?.afterLine??range.line"
      :path="dependency?.path??snapshot.path" :original="original" :modified="latest"/>
  </section>
</template>
<style scoped>
.return-note {
  flex:none; padding:var(--space-2) var(--space-5); max-height:34%; overflow:auto;
  background:var(--surface); border-top:1px solid var(--pair-rule);
  color:var(--body); font-size:var(--type-ui); overflow-wrap:anywhere;
}
.return-note.expanded { max-height:44%; }
header { display:flex; align-items:center; flex-wrap:wrap; gap:var(--space-2); }
header svg { color:var(--pair-action); flex:none; }
strong { margin-right:auto; color:var(--ink); font-size:var(--type-label); }
.return-note p { display:inline; margin-right:var(--space-4); line-height:var(--line-section); }
.return-note p + p { color:var(--pair-ink); font-weight:500; }
@media (max-height:740px) {
  .return-note { padding:var(--space-1) var(--space-4); }
}
button { border: 0; color: var(--accent-strong); background: transparent; min-height: var(--control-default); cursor: pointer; font: inherit; }
button:hover { background: var(--accent-soft); }
p { margin: var(--space-1) 0; line-height: 1.6; }
.return-change { height: 24vh; }
</style>
