<script setup lang="ts">
import { inject, onMounted, ref, shallowRef } from "vue";
import { BridgeKey } from "../lib/bridge";
import { WorkspaceKey } from "../composables/useWorkspace";
import { NavigationKey } from "../composables/useNavigation";
import type { TheoryLinksView } from "../lib/types";
import { errorMessage } from "../lib/errors";
import ResearchHistory from "./ResearchHistory.vue";
import ResearchTasks from "./ResearchTasks.vue";
import AgentReview from "./AgentReview.vue";
import AiCenter from "./AiCenter.vue";
import {ResearchAgentKey} from "../composables/useResearchAgent";
import WritingDesk from "./WritingDesk.vue";
import GoalReview from "./GoalReview.vue";
import MatchTable from "./MatchTable.vue";
import type {PaperOccurrence} from "../lib/symbolOccurrences";
import type {CodeSelection} from "../lib/types";
import type {ActivityRequest,HistoryPointer,ReturnTarget} from "../lib/goalActivity";

const props = defineProps<{ historyEntry?:HistoryPointer; defineFor?: string; initial?: string; active?: string | null; link?: string; hasDraft: (path: string) => boolean }>();
const emit = defineEmits<{ close: []; pin: []; saved: []; resume:[target:ReturnTarget]; page:[n:number]; locate:[hit:PaperOccurrence]; card: [id: string, link?: string] }>();
const { state } = inject(WorkspaceKey)!;
const bridge = inject(BridgeKey)!;
const navigation = inject(NavigationKey)!;
const dialog = ref<HTMLDialogElement>();
const connection=inject(ResearchAgentKey,null);
const tabs = ["研究记录", "关联与符号", "目标与复核", "写作", "Agent 审阅",...(connection?["AI 能力"]:[])];
const tab = ref(props.initial ?? tabs[0]);
const view = shallowRef<TheoryLinksView>();
const ready = ref(false);
const notice = ref("");
const busy = ref(false);
const dirtyTask=ref(false);
const discardTask=ref(false);
const review=ref<ActivityRequest|undefined>(props.historyEntry?{kind:"entry",id:props.historyEntry.id}:undefined);
function activity(request:ActivityRequest){
  notice.value="";
  review.value=request;
  tab.value=request.kind==="entry"?"研究记录":"整理记录";
}
function continueEntry(target:ReturnTarget){
  if(dirtyTask.value){closeStudy();return;}
  const card=view.value?.file.regions.find(r=>r.id===target.card && !r.muted && r.theory.path===target.paper);
  if(!card){notice.value="原卡片已移走，可在这里查看保留的快照。";return;}
  if(target.paper!==state.theoryPath){
    notice.value="请先打开 "+target.paper+"，再继续此断点。";
    return;
  }
  emit("resume",target);
  emit("close");
}
function closeStudy(){
  if(busy.value)return;
  if(dirtyTask.value){tab.value="整理记录";discardTask.value=true;return;}
  emit("close");
}
async function load() {
  const latest = await bridge.loadTheoryLinks?.();
  if (!latest) throw new Error("无法读取项目关联。");
  view.value = latest;
}
async function perform(action: () => Promise<void>, refresh = false) {
  if (busy.value) return;
  busy.value = true;
  notice.value = "";
  try {
    await action();
    if (refresh) await load();
  } catch (e) { notice.value = errorMessage(e); }
  finally { busy.value = false; ready.value = true; }
}
function locate(hit:PaperOccurrence|CodeSelection){
  if(dirtyTask.value){closeStudy();return;}
  if("path" in hit)navigation.openCode(hit.path,hit.startLine,hit);
  else emit("locate",hit);
  emit("close");
}
function jump(id: string, link?: string, line?: number) {
  if(dirtyTask.value){closeStudy();return;}
  const card = view.value?.file.regions.find(r => r.id === id);
  if (!card) return;
  if (card.theory.path !== state.theoryPath) navigation.openTheory(card.theory.path);
  window.dispatchEvent(new CustomEvent("heron-focus-region", { detail: { path: card.theory.path, regionId: id } }));
  const implementation=line && view.value?.file.links.find(l=>l.id===link && l.regionId===id);
  if (implementation) navigation.openCode(implementation.code.path,line);
  else emit("card", id, link);
  emit("close");
}
onMounted(() => {
  dialog.value?.showModal();
  void perform(load);
});
</script>
<template>
  <dialog ref="dialog" class="study" :class="{ 'is-glossary': defineFor && tab === '关联与符号', 'is-writing':tab==='写作' }" aria-label="研究" @cancel.prevent="closeStudy">
    <header><strong>研究</strong>
      <nav><button v-for="name in tabs" :key="name" :disabled="busy" :aria-pressed="tab === name || (tab === '整理记录' && name === '研究记录')"
        @click="tab = name; notice = ''">{{ name }}</button></nav>
      <button :disabled="busy" aria-label="关闭研究" @click="closeStudy">×</button>
    </header>
    <p v-if="discardTask&&dirtyTask" role="alert">研究记录尚未保存。
      <button @click="discardTask=false">继续整理</button>
      <button :disabled="busy" @click="emit('close')">放弃这次整理并关闭</button>
    </p>
    <p v-if="notice || busy" role="status">{{ busy ? '正在处理…' : notice }}</p>
    <div v-if="ready && view" class="study-pages" :inert="busy || undefined">
      <KeepAlive>
        <ResearchHistory v-if="tab === '研究记录'" :review="review" @reviewed="review=undefined" @resume="continueEntry" :has-draft="props.hasDraft" :active="props.active" :link="props.link" :view="view" @pin="emit('pin')" @tasks="tab='整理记录';notice=''"
          @run="perform" @notice="notice = $event" @jump="jump" />
        <ResearchTasks v-else-if="tab==='整理记录'" :review="review" @reviewed="review=undefined" @dirty="dirtyTask=$event;discardTask=false" :active="props.active" :view="view" @back="tab='研究记录';notice=''"
          @run="perform" @notice="notice=$event" @jump="jump" />
        <AiCenter v-else-if="tab==='AI 能力'&&connection" :view="view" :active="props.active"
          @agent="tab='Agent 审阅';notice=''" @run="perform" @jump="jump"/>
        <AgentReview v-else-if="tab === 'Agent 审阅'" :has-draft="props.hasDraft" :active="props.active" :view="view"
          @run="perform" @notice="notice = $event" />
        <WritingDesk v-else-if="tab === '写作'" :has-draft="props.hasDraft" :view="view"
          @run="perform" @notice="notice = $event" @jump="jump" />
        <GoalReview v-else-if="tab === '目标与复核'" @activity="activity" :has-draft="props.hasDraft" :active="props.active" :view="view"
          @run="perform" @notice="notice = $event" @saved="emit('saved')" @page="emit('page',$event); emit('close')" @jump="jump" />
        <MatchTable v-else-if="tab === '关联与符号'" :has-draft="props.hasDraft" :active="props.active" :define-for="props.defineFor" :view="view" @locate="locate" @source="locate"
        @run="perform" @notice="notice = $event" @jump="jump" /></KeepAlive>
    </div>
    <button v-else-if="!busy" @click="perform(load)">重新读取</button>
  </dialog>
</template>
<style>
dialog.study { padding: 0; width: min(1250px,95vw); height: min(850px,92vh); border: 1px solid var(--line); border-radius: var(--radius-sheet); color: var(--ink); background: var(--surface); box-shadow: var(--shadow-popover); font-size: var(--type-ui); }
.study.is-writing { width:min(1840px,96vw); height:94vh; max-height:96vh; max-width:98vw; }
.study.is-writing .writer { grid-template-columns:minmax(310px,42%) minmax(0,1fr); }
.study.is-writing .writer > section { padding-inline:clamp(var(--space-4),3vw,72px); }
@media(max-width:1140px){ .study.is-writing .writer > section { padding-inline:var(--space-3); } }
.study.is-glossary { width: min(1000px, 94vw); height: min(630px, 88vh); }
.study::backdrop { background: rgb(15 24 40 / 30%); }
dialog.study[open] { display: flex; flex-direction: column; }
.study > header, .study nav, .study-row { display: flex; align-items: center; gap: var(--space-2); }
.study > header { padding: var(--space-3) var(--space-5); border-bottom: 1px solid var(--line); gap: var(--space-5); }
.study > header strong { font-size: var(--type-section); }
.study nav { margin-right: auto; flex-wrap: wrap; }
.study-pages { flex: 1; min-height: 0; display: flex; }
.study-grid { flex: 1; min-width: 0; display: grid; grid-template-columns: clamp(250px,28%,360px) minmax(0,1fr); }
.study-grid > * { padding: var(--space-5); overflow: auto; overflow-wrap: anywhere; }
.study-grid > aside { background: var(--shell); border-right: 1px solid var(--line); padding: var(--space-4); }
.study :is(h2,h3,p) { margin: 0 0 var(--space-3); }
.study h2 { font-size: var(--type-section); }
.study h3 { font-size: var(--type-label); margin-top: var(--space-5); }
.study :is(p,small,blockquote) { color: var(--muted); line-height: 1.6; }
.study > [role=status] { padding: var(--space-2) var(--space-5); margin: 0; color: var(--accent-strong); background: var(--accent-soft); }
.study blockquote { margin: var(--space-3) 0; padding: var(--space-2) var(--space-3); border-left: 2px solid var(--accent); background: var(--shell); white-space: pre-wrap; max-height: 160px; overflow: auto; }
.study-row { flex-wrap: wrap; margin-bottom: var(--space-3); }
.study .study-field { display: grid; gap: var(--space-1); margin-bottom: var(--space-3); flex: 1; min-width: 0; }
.study :is(input:not([type=checkbox]),textarea,select):not(.monaco-editor *) { box-sizing: border-box; font: inherit; min-width: 0; max-width: 100%; color: var(--ink); background: var(--surface); padding: var(--space-2); border-radius: var(--radius-control); border: 1px solid var(--line-strong); }
.study input[type=checkbox] { accent-color: var(--accent); }
.study button:not(.monaco-editor *) { font: inherit; border-radius: var(--radius-control); min-height: var(--control-default); cursor: pointer; }
.study button:not(.primary-button,.monaco-editor *) { color: var(--body); background: transparent; border: 0; padding: var(--space-1) var(--space-3); }
.study button:is(:hover:enabled,[aria-pressed=true]):not(.primary-button,.monaco-editor *) { background: var(--accent-soft); color: var(--accent-strong); }
.study button:disabled { cursor: default; opacity: .48; }
.study .study-item { display: grid; gap: var(--space-1); width: 100%; line-height: 1.5; text-align: left; overflow-wrap: anywhere; margin-bottom: var(--space-2); }
.study .study-item small { font-size: var(--type-meta); font-weight: normal; }
.study .study-item[aria-pressed=true] { box-shadow: inset 2px 0 var(--accent); }
.study :focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
</style>
