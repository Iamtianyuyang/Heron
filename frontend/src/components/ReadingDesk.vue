<script setup lang="ts">
import { computed, defineAsyncComponent, inject, nextTick, onBeforeUnmount, onMounted, provide, ref, watch, watchEffect } from "vue";
import { researchAgent, ResearchAgentKey } from "../composables/useResearchAgent";
import { localResearch } from "../lib/researchStore";
import { coverage, inspectGoal, type Goal } from "../lib/researchGoals";
import { goalProgress } from "../lib/milestones";
import { BridgeKey } from "../lib/bridge";
import { NavigationKey } from "../composables/useNavigation";
import { WorkspaceKey } from "../composables/useWorkspace";
import ProjectExplorer from "../features/explorer/ProjectExplorer.vue";
import SourceTree from "../features/explorer/SourceTree.vue";
import CodeOutline from "../features/explorer/CodeOutline.vue";
import { SourceActionsKey } from "../composables/sourceActions";
import NewSourceDialog from "./NewSourceDialog.vue";
import ReadingIndex from "./ReadingIndex.vue";
import UnifiedWorkspace from "./UnifiedWorkspace.vue";
import { useLibraryWidth } from "../composables/useLibraryWidth";

const ResearchPanel = defineAsyncComponent(() => import("./ResearchPanel.vue"));
const ResearchReturn = defineAsyncComponent(() => import("./ResearchReturn.vue"));
import type {HistoryPointer,ReturnTarget} from "../lib/goalActivity";
const resume = ref<{ paper: string; card: string; link?: string; entry?:HistoryPointer }>();
const selectedHistory=ref<HistoryPointer>();
const outline=ref<import("../lib/researchResume").SavedOutline>();
watch(resume,()=>{outline.value=undefined;},{flush:"sync"});
const studying = ref(false);
const pinVersion = ref(0);
const studyTab = ref("");
const defineFor = ref<string>();
const currentGoal = ref("");
const goalDetails = ref<{title:string;paper:string;next:string;labels:{name:string;value:string}[];steps:{title:string;id:string;status:string;link?:string}[]}>();
const inspectingGoal=ref(false);
const keepGoal=ref(false);
function toggleGoal() {
  inspectingGoal.value=!inspectingGoal.value;
  void nextTick(()=>sidebar.value?.querySelector<HTMLButtonElement>(inspectingGoal.value?".goal-back":".study-progress")?.focus());
}
function pinGoal() {
  keepGoal.value=!keepGoal.value;
  try { localStorage.setItem("heron.pinGoal:"+root,keepGoal.value?"1":"0"); } catch { /* single session */ }
}
function showStep(id:string,link?:string) {
  if (!goalDetails.value || !id) {openStudy("目标与复核");return;}
  if (goalDetails.value.paper!==workspace.state.theoryPath) {
    navigation.openTheory(goalDetails.value.paper);
    window.dispatchEvent(new CustomEvent("heron-focus-region",{detail:{path:goalDetails.value.paper,regionId:id}}));
  }
  openCard(id,link);
}
function openStudy(tab = "研究记录", regionId?: string, historyEntry?:HistoryPointer) {
  selectedHistory.value=historyEntry;
  dismiss();
  defineFor.value = regionId;
  studyTab.value = tab;
  studying.value = true;
}
const bridge = inject(BridgeKey);
let readingGoal = 0;
async function reloadGoal() {
  const generation = ++readingGoal;
  if (typeof indexedDB === "undefined") return;
  try {
    const goal = (await localResearch.get<Goal[]>("study", ["goals", root]))?.[0];
    if (!goal || !bridge || workspace.state.project?.root !== root) return;
    const pinned=goal.tracking==="frozen" && goal.milestones[0];
    if (pinned && pinned.status) {
      if (generation!==readingGoal) return;
      const result=pinned.status;
      currentGoal.value=goal.title+" · 固定于完成时版本";
      goalDetails.value={
        title:goal.title,paper:pinned.paper??goal.paper,next:pinned.next??"",
        labels:[{name:"已定位",value:result.linked},{name:"已复核",value:result.reviewed},{name:"已验证",value:result.verified}]
          .map(m=>({name:m.name,value:`${m.value} / ${result.total}` })),
        steps:pinned.steps.map(s=>({title:s.title,id:"",status:result.verifiedIds.includes(s.id)?"当时已验证":"查看里程碑"})),
      };
      return;
    }
    const view = await bridge.loadTheoryLinks?.();
    if (!view || workspace.state.project?.root !== root) return;
    const {sources,proofs} = await inspectGoal(bridge,goal,view.file);
    if (generation !== readingGoal || workspace.state.project?.root !== root) return;
    const result=coverage(goal,view.file.links,sources,proofs);
    currentGoal.value = goal.title + " · " + goalProgress(goal,result).label;
    goalDetails.value={
      title:goal.title,paper:goal.paper,next:goal.next,
      labels:[{name:"已定位",value:result.linked},{name:"已复核",value:result.reviewed},{name:"已验证",value:result.verified}]
        .map(m=>({name:m.name,value:`${m.value} / ${result.total}` })),
      steps:goal.steps.map((s,i)=>({title:s.title,id:s.card,status:result.rows[i].label,link:result.rows[i].confirmed[0]?.id})),
    };
  } catch { if (generation===readingGoal) { currentGoal.value = ""; goalDetails.value=undefined; } }
}
const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const root = workspace.state.project!.root;
// Warm the external code structure index while the project opens.
if (bridge?.codeMemoryPrepare) void bridge.codeMemoryPrepare().catch(() => {});
function refreshCodeMemory() {
  if (workspace.state.project?.root === root && bridge?.codeMemoryRefresh) {
    void bridge.codeMemoryRefresh().catch(() => {});
  }
}
const connection=bridge && researchAgent(bridge,root,()=>workspace.state.project?.root===root);
if(connection) provide(ResearchAgentKey,connection);
const taskStatus=computed(()=>{
  const state=connection?.state;
  if (!state) return "";
  const access=connection?.knowledge.view;
  if(access?.request&&!access.paused&&!access.strict&&!state.permission&&!state.studyRows.length)return "有资料请求";
  if(state.studyRows.length) return state.permission?"分组等待授权":state.running?"正在整理修改…":"查看分组回复";
  return state.permission ? "Agent 等待授权" : state.running ? "正在查找实现…" :
    state.packet ? state.display==="batch"?"批量审阅":state.display==="quiet"?"有回复":"有新的候选建议" : state.reply || state.error ? "查看 Agent 回复" : "";
});
try { keepGoal.value=localStorage.getItem("heron.pinGoal:"+root)==="1"; } catch { /* leave collapsed */ }
void reloadGoal();
const desk = ref<InstanceType<typeof UnifiedWorkspace>>();
const sidebar = ref<HTMLElement>();
const {
  width: libraryWidth,
  resizing: resizingLibrary,
  start: startLibraryResize,
  nudge: nudgeLibraryWidth,
  reset: resetLibraryWidth,
  restore: restoreLibraryWidth,
  onWindowResize: onLibraryWindowResize,
} = useLibraryWidth(() => sidebar.value);
function libraryResizeKeydown(event: KeyboardEvent): void {
  if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
  event.preventDefault();
  const step = event.shiftKey ? 40 : 12;
  nudgeLibraryWidth(event.key === "ArrowRight" ? step : -step);
}
const switchPointer = ref(false);
// On a second open the desk can mount before the file tree arrives.
// Follow loaded documents until the reader explicitly picks a view.
const filePreference = ref<boolean>();
const structure = ref(false);
const files = computed({
  get: () => filePreference.value ?? (!workspace.state.theoryPaths.length && !workspace.state.theoryPath),
  set: (value: boolean) => {
    filePreference.value = value;
    if (value) structure.value = false;
  },
});
function showStructure() {
  structure.value = true;
  filePreference.value = false;
}
watch(files, (value) => { if (value) structure.value = false; });
const narrow = window.matchMedia("(max-width: 1149px)");
const compact = ref(narrow.matches);
const NAV_OPEN_KEY = "heron.navigation.open";
function readNavOpen() {
  try { return window.localStorage.getItem(NAV_OPEN_KEY) === "1"; } catch { return false; }
}
function storeNavOpen(value: boolean) {
  try { window.localStorage.setItem(NAV_OPEN_KEY, value ? "1" : "0"); } catch { /* session only */ }
}
const wideVisible = ref(readNavOpen());
const drawer = ref(false);
const visible = computed(() => compact.value ? drawer.value : wideVisible.value);
function fit() {
  compact.value = narrow.matches;
  drawer.value = false;
}
function dismiss() {
  if (!drawer.value) return;
  drawer.value = false;
  document.querySelector<HTMLButtonElement>(".desk-toggle")?.focus({ preventScroll: true });
}
function toggleNav() {
  if (!compact.value) {
    wideVisible.value = !wideVisible.value;
    storeNavOpen(wideVisible.value);
  }
  else if (drawer.value) dismiss();
  else {
    drawer.value = true;
    void nextTick(() => sidebar.value?.querySelector<HTMLButtonElement>('[aria-pressed="true"]')?.focus());
  }
}
const creatingSource = ref(false);
if (bridge?.mode==="tauri" && bridge.applyAgentChange) {
  provide(SourceActionsKey,{
    browse() {
      files.value=true;
      if (!visible.value) toggleNav();
      void nextTick(() => sidebar.value?.querySelector<HTMLInputElement>(".explorer-search input")?.focus());
    },
    create() {
      dismiss();
      creatingSource.value=true;
    },
  });
}
function openCard(id: string, link?: string, pinned = false) {
  const paper = workspace.state.theoryPath;
  resume.value = pinned && paper && typeof indexedDB !== "undefined" ? { paper, card: id, link } : undefined;
  desk.value?.openCard(id, link, !!resume.value);
  dismiss();
}
function resumeRecord(target:ReturnTarget){
  if (target.paper!==workspace.state.theoryPath) return;
  resume.value=target;
  desk.value?.openCard(target.card,target.link,true);
  dismiss();
}
function resetLayout() {
  wideVisible.value = false;
  storeNavOpen(false);
  filePreference.value = undefined;
  structure.value = false;
  resetLibraryWidth();
  fit();
  window.dispatchEvent(new CustomEvent("heron-reading-reset", { detail: { root } }));
}
function keydown(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing || document.querySelector("dialog[open]")) return;
  if (event.key==="Escape" && inspectingGoal.value && !files.value && sidebar.value?.contains(document.activeElement)) {
    event.preventDefault();toggleGoal();return;
  }
  if (event.key === "Escape" && drawer.value) dismiss();
  if ((event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey && event.key.toLowerCase() === "b") {
    event.preventDefault();
    toggleNav();
  }
}
watch(navigation.readingTarget, dismiss);
watch(() => workspace.state.theoryPath, () => { resume.value = undefined; });
watchEffect(() => navigation.setNavigationVisible(visible.value));
narrow.addEventListener("change", fit);
window.addEventListener("keydown", keydown);
window.addEventListener("resize", onLibraryWindowResize);
window.addEventListener("heron:source-written",reloadGoal);
window.addEventListener("heron:source-written",refreshCodeMemory);
onMounted(() => {
  restoreLibraryWidth();
});
onBeforeUnmount(() => {
  connection?.dispose();
  narrow.removeEventListener("change", fit);
  window.removeEventListener("keydown", keydown);
  window.removeEventListener("resize", onLibraryWindowResize);
  window.removeEventListener("heron:source-written",reloadGoal);
  window.removeEventListener("heron:source-written",refreshCodeMemory);
});
defineExpose({ resetLayout, toggleNav, openStudy });
</script>

<template>
  <main class="reading-desk" :class="{ 'is-drawer': drawer }">
    <Transition name="desk-scrim">
      <div v-if="drawer" class="desk-scrim" aria-hidden="true" @click="dismiss" />
    </Transition>
    <Transition name="desk-drawer">
    <aside v-show="visible" id="desk-library" ref="sidebar" class="desk-library" aria-label="项目导航">
      <div class="library-switch" :class="{'is-files':files,'is-structure':structure,'use-motion':switchPointer}" role="group" aria-label="导航视图"
        @click.capture="switchPointer=$event.detail>0" @keydown="switchPointer=false" @focusout="switchPointer=false">
        <button type="button" :aria-pressed="!files && !structure" @click="files = false; structure = false">
          <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M10 5Q6 2 2 4v12q4-2 8 1 4-3 8-1V4q-4-2-8 1v12" /></svg>
          目录
        </button>
        <button type="button" :aria-pressed="files" @click="files = true; structure = false">
          <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M2 5q0-1.5 1.5-1.5H8l2 2h6.5Q18 5.5 18 7v8q0 1.5-1.5 1.5h-13Q2 16.5 2 15zM2 8h16"/></svg>
          全部文件
        </button>
        <button type="button" :aria-pressed="structure" title="当前源码的类、函数和方法" @click="showStructure">
          <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M4.5 4.5h3v3h-3zM12 3h4.5v4H12zM12 8.5h4.5v3H12zM12 14h4.5v3H12zM7.5 6h2q2.5 0 2.5 2.5v2M10 11v4.5h2M3 10h3M3 15.5h3"/></svg>
          代码结构
        </button>
      </div>
      <button v-if="taskStatus" class="study-progress" @click="openStudy(connection?.state.studyRows.length?'整理记录':'Agent 审阅')">{{taskStatus}}</button>
      <button v-if="currentGoal && !files && !structure && !inspectingGoal" class="study-progress" :title="currentGoal" @click="toggleGoal">{{ currentGoal }}</button>
      <section v-if="goalDetails && !files && !structure && (inspectingGoal || keepGoal)" class="goal-rail" :class="{'is-pinned':!inspectingGoal}" aria-label="研究进度">
        <header>
          <button v-if="inspectingGoal" class="goal-back" @click="toggleGoal">← 返回导航</button>
          <button :aria-pressed="keepGoal" @click="pinGoal">{{ keepGoal ? '取消常驻' : '常驻清单' }}</button>
        </header>
        <template v-if="inspectingGoal">
          <h2>{{ goalDetails.title }}</h2>
          <p>{{ goalDetails.paper.split('/').at(-1) }}</p>
          <div class="goal-stats">
            <span v-for="metric in goalDetails.labels" :key="metric.name">{{ metric.name }}<strong>{{ metric.value }}</strong></span>
          </div>
          <p>研究步骤</p>
        </template>
        <button v-for="(step,index) in goalDetails.steps" :key="index" class="goal-step" :aria-current="step.id && step.id===desk?.activeCardId ? 'step':undefined" :title="step.title" @click="showStep(step.id,step.link)">
          <span>{{ step.title }}</span><small>{{ step.status }}</small>
        </button>
        <p v-if="inspectingGoal && goalDetails.next">下一步 · {{ goalDetails.next }}</p>
        <button class="goal-overview" @click="openStudy('目标与复核')">项目概览与复核 ↗</button>
      </section>
      <ReadingIndex v-show="!files && !structure && !inspectingGoal" :outline="desk?.outline" @visit="desk?.visitPaper($event); dismiss()" :pin-version="pinVersion" :cards="desk?.documentCards ?? []" :sources="desk?.documentSources ?? []"
        :loose="desk?.looseBlocks" :active-block="desk?.looseTarget?.id" @block="desk?.openBlock($event); dismiss()"
        :current="desk?.activeCardId" :current-link="desk?.currentCardLink" @document="navigation.openTheory" @files="files = true"
        @card="openCard" @trace="desk?.traceWire($event,'theory')" @source="desk?.openSource($event); dismiss()" />
      <KeepAlive>
        <SourceTree v-if="files && bridge?.getProjectDirectory" />
        <ProjectExplorer v-else-if="files" />
      </KeepAlive>
      <KeepAlive><CodeOutline v-if="structure" /></KeepAlive>
      <div
        v-if="!drawer"
        class="library-resize-handle"
        :class="{ 'is-active': resizingLibrary }"
        role="separator"
        aria-orientation="vertical"
        aria-label="调整项目导航宽度"
        title="拖动调整宽度 · 双击恢复默认"
        tabindex="0"
        aria-valuemin="204"
        aria-valuemax="540"
        :aria-valuenow="libraryWidth ?? undefined"
        @pointerdown="startLibraryResize"
        @keydown="libraryResizeKeydown"
        @dblclick="resetLibraryWidth"
      />
    </aside>
    </Transition>
    <div class="desk-content" :inert="drawer || undefined">
      <UnifiedWorkspace ref="desk" reading-desk :outline="outline" :preview-paused="studying || !!resume || drawer || creatingSource" @agent-review="openStudy('Agent 审阅')" @resume="openCard" @define-symbol="openStudy('关联与符号', $event)" />
    <ResearchReturn v-if="resume" :key="JSON.stringify(resume)" v-bind="resume" @outline="outline=$event"
      :has-draft="(path: string) => !!desk?.hasDraft(path)" @close="resume = undefined"
      @fallback="openCard(resume.card,resume.link)" @history="openStudy('研究记录',undefined,$event)" />
    </div>
    <NewSourceDialog v-if="creatingSource" @close="creatingSource=false" />
    <ResearchPanel v-if="studying" :history-entry="selectedHistory" @resume="resumeRecord" :initial="studyTab" :define-for="defineFor" @page="desk?.visitPaper({page:$event})" @locate="desk?.visitPaper({occurrence:$event})" @saved="reloadGoal" @pin="pinVersion++" :active="desk?.activeCardId" :link="desk?.currentCardLink"
      :has-draft="(path: string) => !!desk?.hasDraft(path)" @card="openCard" @close="studying = false" />
  </main>
</template>

<style>
.reading-desk { position: relative; flex: 1; min-height: 0; display: flex; background: var(--surface); }
.desk-content { display:flex; flex:1; min-width:0; flex-direction:column; }
.desk-content > .unified-workspace { flex: 1; min-height: 0; min-width: 0; }
.study-progress { display: block; min-height: var(--control-default); margin: var(--space-2) var(--space-3) 0; padding-inline: var(--space-3); text-align: left; text-overflow: ellipsis; white-space: nowrap; overflow: hidden; font: inherit; font-size: var(--type-ui); color: var(--accent); background: var(--shell); border-radius: var(--radius-control); border: 0; cursor: pointer; }
.study-progress:hover { background: var(--shell-strong); }
.goal-rail { min-height:0; overflow:auto; flex:1; padding:var(--space-3); border-bottom:1px solid var(--line); font-size:var(--type-ui); }
.goal-rail.is-pinned { flex:none; max-height:32%; }
.goal-rail header,.goal-rail .goal-step { display:flex; align-items:center; justify-content:space-between; gap:var(--space-2); }
.goal-rail button { border:0; cursor:pointer; background:transparent; color:var(--muted); padding:var(--space-1) var(--space-2); min-height:var(--control-default); font:inherit; border-radius:var(--radius-control); }
.goal-rail button:hover { background:var(--shell-strong); color:var(--ink); }
.goal-rail h2 { margin:var(--space-4) var(--space-2) var(--space-2); font-size:var(--type-label); overflow-wrap:anywhere; }
.goal-rail p { color:var(--muted); margin:var(--space-2); overflow-wrap:anywhere; }
.goal-rail .goal-step { width:100%; color:var(--body); }
.goal-rail .goal-step[aria-current] { background:var(--accent-soft); color:var(--ink); }
.goal-stats { display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); text-align:center; margin:var(--space-4) var(--space-2); padding-block:var(--space-3); border-block:1px solid var(--line); font-size:var(--type-meta); color:var(--muted); }
.goal-stats strong { display:block; margin-top:var(--space-1); font-size:var(--type-label); color:var(--ink); font-variant-numeric:tabular-nums; }
.goal-stats span + span { border-left:1px solid var(--line); }
.goal-step span { white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
.goal-step small { font-size:var(--type-meta); color:var(--muted); flex:none; }
.goal-rail .goal-overview { color:var(--accent); margin-top:var(--space-2); }
.desk-library {
  width: var(--library-width);
  flex: none;
  display: flex;
  flex-direction: column;
  position: relative;
}
.library-resize-handle {
  position: absolute; top: 0; right: -4px; bottom: 0; width: 8px; z-index: 8;
  cursor: col-resize; touch-action: none; outline: none;
}
.library-resize-handle::before {
  content: ""; position: absolute; top: 50%; right: 1px; width: 4px; height: 34px; border-radius: 999px;
  background: var(--surface); box-shadow: 0 0 0 1px var(--line-strong), var(--elevation-low);
  opacity: 0; transform: translateY(-50%) scaleY(.55); transform-origin: center;
  transition: opacity var(--duration-select) ease, transform var(--duration-select) var(--ease-settle);
}
.library-resize-handle::after {
  content: ""; position: absolute; top: 0; bottom: 0; left: 3px; width: 2px;
  background: var(--accent); opacity: 0; transform: scaleY(.94); transform-origin: center;
  transition: opacity var(--duration-select) ease, transform var(--duration-select) var(--ease-settle),
    box-shadow var(--duration-select) ease;
}
.library-resize-handle:hover::before, .library-resize-handle:focus-visible::before,
.library-resize-handle.is-active::before { opacity: 1; transform: translateY(-50%) scaleY(1); }
.library-resize-handle:hover::after, .library-resize-handle:focus-visible::after,
.library-resize-handle.is-active::after { opacity: .78; transform: scaleY(1); box-shadow: 0 0 0 1px color-mix(in srgb, var(--accent) 16%, transparent); }
.library-resize-handle:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
body.is-resizing-column, body.is-resizing-column * { cursor: col-resize !important; user-select: none !important; }
body.is-resizing-row, body.is-resizing-row * { cursor: row-resize !important; user-select: none !important; }
.desk-scrim { position: absolute; inset: 0; z-index: 60; background: rgb(21 28 46 / 16%); }
.desk-scrim-enter-active, .desk-scrim-leave-active { transition: opacity var(--duration-select) ease; }
.desk-scrim-enter-from, .desk-scrim-leave-to { opacity: 0; }
.is-drawer .desk-library {
  position: absolute; inset: 0 auto 0 0; z-index: 61; width: var(--drawer-width);
  box-shadow: 5px 0 24px rgb(10 17 40 / 14%);
}
@media (max-width: 1149px) {
  .desk-drawer-enter-active, .desk-drawer-leave-active {
    transition: transform var(--duration-drawer) var(--ease-drawer), opacity var(--duration-drawer) ease;
  }
  .desk-drawer-enter-from, .desk-drawer-leave-to { transform: translateX(-100%); opacity: .82; }
  .desk-scrim-enter-active, .desk-scrim-leave-active { transition: opacity var(--duration-select) ease; }
  .desk-scrim-enter-from, .desk-scrim-leave-to { opacity: 0; }
}
@media (max-width: 1149px) and (prefers-reduced-motion: reduce) {
  .desk-drawer-enter-active, .desk-drawer-leave-active {
    transition-property: opacity !important;
    transition-duration: var(--duration-select) !important;
  }
  .desk-drawer-enter-from, .desk-drawer-leave-to { transform: none; opacity: 0; }
}
.library-switch {
  display:flex; align-items:center; position:relative; isolation:isolate; flex:none;
  margin:calc((var(--bar-pair) - var(--control-default) - 4px) / 2) var(--space-3);
  padding:2px; background:var(--rail-field); border-radius:var(--radius-group);
}
.library-switch::before {
  content:""; position:absolute; inset:2px auto 2px 2px; width:calc((100% - 4px) / 3);
  z-index:-1; background:var(--surface); box-shadow:var(--elevation-low),inset 0 0 0 1px var(--line);
  border-radius:var(--radius-control);
}
.library-switch.is-files::before { transform:translateX(calc(100% + 2px)); }
.library-switch.is-structure::before { transform:translateX(calc(200% + 4px)); }
.library-switch button {
  display:flex; flex:1; min-width:0; align-items:center; justify-content:center; white-space:nowrap; gap:3px;
  height:var(--control-default); padding:0 2px; border:0; cursor:pointer; font:inherit; color:var(--muted);
  font-size:var(--type-ui); border-radius:var(--radius-control); background:transparent;
}
.library-switch svg {width:13px; height:13px; flex:none; stroke:currentColor; fill:none; stroke-width:1.45; stroke-linecap:round; stroke-linejoin:round;}
.library-switch button:focus-visible {outline:2px solid var(--accent);outline-offset:-2px;}
.library-switch button:hover, .library-switch [aria-pressed=true] {color:var(--ink);}
.library-switch [aria-pressed=true] {font-weight:600;}
.library-switch [aria-pressed=true] svg {color:var(--accent);}
@media (prefers-reduced-motion:no-preference) {
  .library-switch.use-motion::before {transition:transform var(--duration-select) var(--ease-settle);}
}
.desk-library .explorer-panel { background: var(--canvas); min-height: 0; flex: 1; }
.desk-library .explorer-toolbar { border: 0; height: 48px; }
.desk-library .explorer-tree { padding: 4px 8px; }
.desk-library .explorer-row { border-radius: var(--radius-control); height: var(--control-default); }
.desk-library .deep-explorer .explorer-toolbar { height: 44px; }
.desk-library .deep-explorer .deep-tree { padding: 0; }
.desk-library .deep-explorer .explorer-row { height: 28px; }
.desk-library .explorer-row.is-selected { box-shadow:inset 2px 0 0 var(--accent); color:var(--accent); background:var(--rail-active); }
.desk-library .deep-explorer .explorer-row { transition: background-color var(--duration-select) ease, color var(--duration-select) ease, box-shadow var(--duration-select) ease; }
.desk-library .explorer-foot:not(.is-notice) { display: none; }
.app .app-bar { padding: 0; gap: var(--space-3); background: var(--surface); }
.app .app-bar .window-controls { margin-left: var(--space-2); }
.reading-history { display: flex; margin-left: auto; align-items: center; }
.app .reading-history button {
  width: var(--control-dense); height: var(--control-dense); color: var(--muted);
  background: transparent; padding: 0; border-radius: var(--radius-control);
}
.app .reading-history button:disabled { opacity: .36; }
.app .reading-history button:enabled:hover { color: var(--ink); background: var(--shell); }
.reading-history svg { width: 16px; height: 16px; fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; stroke-linejoin: round; }
.desk-brand {
  display: flex; align-items: center; justify-content: space-between; flex: none; gap: var(--space-2);
  width: var(--library-width); padding: 0 var(--space-3) 0 var(--space-5);
}
.has-navigation .desk-brand { height: var(--bar-app); align-self: flex-start; }
.app .brand-lockup {gap:var(--space-2);}
.app .brand-name { font-size: var(--type-heading); font-weight: 600; letter-spacing: -.6px; }
.has-navigation .desk-brand { border-right:1px solid var(--line); }
.app .app-bar:has(.desk-brand) {box-shadow:0 1px 0 rgb(18 32 66 / 3%);}
.desk-library { border-right:1px solid var(--line); }
.app .brand-mark { width:26px; height:26px; }
.has-navigation .brand-mark { padding: 2px; background: var(--surface); border-radius: var(--radius-group); }
.app .desk-toggle { flex: none; color: var(--muted); border-radius: var(--radius-control); }
.app .desk-toggle:hover { color: var(--ink); background: var(--shell); }
.app .desk-toggle:focus-visible { outline: 2px solid var(--accent); }
.app .project-switcher { gap: var(--space-2); height: var(--control-default); }
.app .project-switcher svg { flex: none; color: var(--muted); }
.app .project-switcher-name { font-size: var(--type-label); font-weight: 600; }
.app .app-bar-center { justify-content:center; align-items:center; }
@media(min-width:1320px) {
  .app:not(.is-start) .app-bar {
    display:grid;
    grid-template-columns:var(--library-width) minmax(0,1fr) minmax(288px,26vw) minmax(260px,1fr);
  }
  .app .app-bar-left {min-width:0;}
  .app .app-bar-right {justify-content:flex-end;}
  .app .app-bar .project-switcher-wrap, .app .app-bar .project-switcher {max-width:100%;}
}
.app .desk-search, .app .desk-cards, .app .desk-papers {
  display: inline-flex; align-items: center; white-space: nowrap;
  gap: var(--space-2); height: var(--control-default); border: 1px solid transparent; border-radius: var(--radius-control);
  font: inherit; font-size: var(--type-ui); cursor: pointer; color: var(--muted); padding: 0 var(--space-3);
}
.app .desk-search {
  width:clamp(244px,22vw,344px); max-width:100%; background:var(--canvas);
  border-color:var(--line); box-shadow:0 1px 2px rgb(19 36 72 / 3%);
}
.app .desk-search kbd {
  margin-left: auto; font: inherit; font-size: var(--type-meta);
  border: 1px solid var(--line); background: var(--surface); padding-inline: var(--space-1); border-radius: var(--space-1);
}
.app .desk-papers svg {
  width: 17px; height: 17px; fill: none; stroke: currentColor;
  stroke-width: 1.65; stroke-linejoin: round; stroke-linecap: round;
}
.app .desk-cards { background:var(--surface); color:var(--body); }
.app .app-bar .desk-cards:hover { background:var(--shell); color:var(--accent); }
.app .desk-search { padding-right:var(--space-2); }
.app .desk-papers { padding-inline: var(--space-2); }
.app .desk-papers { background: transparent; color: var(--body); }
.app :is(.desk-search,.desk-cards,.desk-papers):hover { border-color: var(--accent-line); color: var(--accent); }
.reading-desk .unified-workspace { --frame-indigo: var(--pair-highlight); }
.reading-desk .panel-head .file-tab.is-active { font-weight:600; }
.reading-desk .panel-head .file-tabs .is-active {
  color:var(--ink); box-shadow:inset 0 -2px var(--accent);
}
.reading-desk .unified-pane .panel-head { border-top:1px solid var(--line); }
.reading-desk .unified-workspace .unified-panes { background: var(--surface); }
.reading-desk .unified-workspace.has-pair-theory .doc-footer-context { display: none; }
.reading-desk .doc-footer { background: var(--surface); gap: var(--space-2); }
.reading-desk .doc-footer .doc-footer-count {
  border-color: transparent; color: var(--muted); border-radius: var(--radius-control); background: transparent;
}
.reading-desk .doc-footer .doc-footer-count:is(:hover, :focus-visible, [aria-expanded=true]) {
  color: var(--accent-strong); background: var(--accent-soft);
}
.reading-desk .panel-head { flex: none; }
.reading-desk .doc-reading-frame .theory-scroll { padding-inline: var(--space-8) var(--space-6); }
.reading-desk .theory-scroll.has-pdf-reader { padding: 0; }
.reading-desk .pdf-page.is-quote-target:has(.theory-region-mark) { outline: 0; }
@media (min-width: 1500px) and (min-height: 780px) {
  .app .project-switcher-wrap, .app .project-switcher {max-width:min(30vw, 580px);}
  .app .project-switcher-name {max-width:none;}
  .app .project-switcher {gap:var(--space-3);padding-inline:var(--space-3);}
  .app .desk-search {width:clamp(300px,20vw,420px);}
  .app .app-bar-right {gap:var(--space-1);}
}
@media (max-width: 1149px) {
  .desk-brand { width: var(--drawer-width); }
  .app .app-bar-left { flex: 1; }
  .app .app-bar-center { flex: 0 1 auto; }
}
@media (max-width: 1000px) {
  .app .desk-search { width: var(--control-default); padding: 0; justify-content: center; font-size: 0; gap: 0; }
  .app .desk-search kbd { display: none; }
}
</style>
