<script setup lang="ts">
import { computed, inject, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { BridgeKey } from "../lib/bridge";
import { WorkspaceKey } from "../composables/useWorkspace";
import { errorMessage } from "../lib/errors";
import { localResearch } from "../lib/researchStore";
import { inspectComparison, lineEvidence, optionsFor, readPair, type ComparisonSide } from "../lib/implementationCompare";
import { basename } from "../lib/files";
import { displaySource, readResearchSource, folderFrom } from "../lib/sourceFolders";
import type { ReviewPart, TheoryLink, TheoryRegion } from "../lib/types";
import type { WireRecord } from "../lib/wireReview";
import DiffViewer from "./DiffViewer.vue";
import SourceExcerpt from "./SourceExcerpt.vue";

import ImplementationEvidence from "./ImplementationEvidence.vue";
import {aspects,type Aspect} from "../lib/implementationEvidence";

const props=defineProps<{
  region: TheoryRegion;
  links: TheoryLink[];
  current?: string;
  dirty?: (path:string)=>boolean;
}>();
const emit=defineEmits<{ close:[]; jump:[id:string, line?:number, path?:string] }>();
const bridge=inject(BridgeKey)!;
const {state}=inject(WorkspaceKey)!;
const root=state.project?.root;
const dialog=ref<HTMLDialogElement>();
const choices=computed(()=>optionsFor(props.region.id,props.links));
const selected=ref<string[]>([]);
const sourceLabel=(path:string)=>displaySource(path,state.sourceFolders);
const comparesReference=computed(()=>sides.value.some(side=>folderFrom(side.link.code.path)));
const aspect=ref<Aspect>(aspects[0]);
const drafts=new Map<string,{selection:number[];note:string;reply:string;machine:boolean;basis:string}>();
const modes=["按原理","行差异","调用关系","实现细节"] as const;
const mode=ref<typeof modes[number]>("按原理");
const sides=shallowRef<ComparisonSide[]>([]);
const notes=shallowRef<(WireRecord|undefined)[]>([]);
const loading=ref(false);
const deep=ref(false);
const warning=ref("");
type Calls={parts:ReviewPart[]; files?:Map<string,string>; warning?:string};
const analysis=shallowRef<Calls[]>([]);
const inspecting=ref(false);
const focus=ref([0,0]);
let request=0,checking=0;

function choose() {
  const links=choices.value.links;
  const first=links.find(l=>l.id===props.current) ?? links[0];
  const second=links.find(l=>l.id!==first?.id);
  selected.value = first && second ? [first.id,second.id] : [];
}

function select(index:number,event:Event) {
  const value=(event.target as HTMLSelectElement).value;
  const next=[...selected.value];
  if (value===next[1-index]) next.reverse();
  else next[index]=value;
  selected.value=next;
}

async function refresh() {
  const turn=++request;
  warning.value="";
  checking++;
  analysis.value=[];
  focus.value=[0,0];
  notes.value=[];
  sides.value=[];
  inspecting.value=loading.value=false;
  const [a,b]=selected.value.map(id=>choices.value.links.find(l=>l.id===id));
  if (!a || !b || a.id===b.id || !root || state.project?.root!==root) return;
  loading.value=true;
  const [result,records]=await Promise.all([
    readPair([a,b],async path=>(await readResearchSource(bridge,root,path)).content),
    Promise.all([a,b].map(l=>localResearch.get<WireRecord>("study",["implementation",root,l.id]).catch(()=>undefined))),
  ]);
  if (turn!==request || state.project?.root!==root) return;
  sides.value=result;
  notes.value=records;
  loading.value=false;
  if (mode.value==="调用关系") void inspect();
}

async function inspect() {
  const turn=++checking;
  const keep=analysis.value.map((side,index)=>side.parts[focus.value[index]]?.name);
  analysis.value=[];
  if (!sides.value.length) return;
  inspecting.value=true;
  const depth=deep.value?3:1;
  const result=await Promise.all(sides.value.map(async side=>{
    if (side.error) return {parts:[],warning:side.error};
    try {
      const files=new Map<string,string>();
      const proof=await inspectComparison(side,props.region,bridge,depth,files);
      return {parts:proof.parts,files,warning:proof.method==="text"?"该语言仅支持文本对比。":undefined};
    } catch (e) { return {parts:[],warning:errorMessage(e)}; }
  }));
  if (turn!==checking) return;
  analysis.value=result;
  focus.value=result.map((side,index)=>Math.max(0,side.parts.findIndex(p=>p.name===keep[index])));
  inspecting.value=false;
}

function partAt(i:number) {
  return mode.value==="调用关系" ? analysis.value[i]?.parts[focus.value[i]] : undefined;
}
function selectCall(i:number,slot:number) {
  warning.value="";
  focus.value[i]=slot;
  const part=analysis.value[i].parts[slot];
  const options=analysis.value[1-i]?.parts??[];
  const matched=options.filter(p=>(p.member??p.name)===(part.member??part.name));
  const peer=matched.length===1?options.indexOf(matched[0]):-1;
  if (peer != null && peer>=0) focus.value[1-i]=peer;
}

async function go(id:string,i:number) {
  if (state.project?.root!==root) return;
  const part=partAt(i);
  const source=sides.value[i];
  if (part?.level && source) {
    const path=part.path??source.link.code.path;
    const turn=request;
    const saved=await readResearchSource(bridge,root,path).catch(()=>undefined);
    if (turn!==request || state.project?.root!==root || part!==partAt(i)) return;
    const prior=part.path?analysis.value[i]?.files?.get(path):source.content;
    if (!saved||!prior||props.dirty?.(path)||saved.content!==prior) {
      warning.value="源码已变或有草稿，请保存并重读后再定位调用。";
      return;
    }
  }
  dialog.value?.close();
  emit("jump",id,part?.level ? part.start : undefined,part?.path);
  emit("close");
}

const usable=computed(()=>sides.value.length===2 && sides.value.every(s=>!s.error));
const evidence=computed(()=>{
  if (!usable.value) return "";
  const [a,b]=panes.value;
  const result=lineEvidence(a,b);
  if (result.kind==="same") return "所选行的文字一致";
  return "首处行差异　"+(result.left?"左 L"+result.left:"左侧已结束")+" · "+(result.right?"右 L"+result.right:"右侧已结束");
});
const panes=computed(()=>sides.value.map((side,i)=>{
  const part=partAt(i);
  const start=part?.start ?? side.start, end=part?.end ?? side.end;
  const body=part?.path?analysis.value[i]?.files?.get(part.path)??"":side.content;
  const text=part ? body.split(/\r?\n/).slice(start-1,end).join("\n") : side.text;
  return {path:part?.path??side.link.code.path,start,end,text,from:part?undefined:side.column,to:part?undefined:side.endColumn};
}));

function caption(link:TheoryLink) {
  const c=link.code;
  const other=choices.value.links.some(l=>l.code.path!==c.path && basename(l.code.path)===basename(c.path));
  const name=other ? displaySource(c.path,state.sourceFolders) : basename(c.path);
  return [c.symbol, name, "L"+c.start+(c.end!==c.start?"–"+c.end:c.startColumn?" · 列 "+c.startColumn:"")].filter(Boolean).join(" · ");
}

watch(()=>choices.value.links.map(link=>link.id).join("|"),choose,{immediate:true});
watch(selected,refresh,{immediate:true});
watch(mode,value=>{ if(value==="调用关系" && !analysis.value.length) void inspect(); });
watch(deep,inspect);
watch(()=>state.project?.root,r=>{ if (r!==root) emit("close"); });
onMounted(()=>dialog.value?.showModal());
onBeforeUnmount(()=>{request++;checking++;dialog.value?.close();});
</script>

<template>
  <dialog ref="dialog" class="compare-impl" aria-label="对照实现" @keydown.esc.stop @cancel.prevent="emit('close')">
    <header>
      <div class="subject">
        <h2>{{ region.label || "对照实现" }}</h2>
        <span v-if="region.theory.area">第 {{ region.theory.area.page }} 页</span>
        <span>{{ choices.links.length }} 处实现</span>
        <span v-if="choices.suggestions">{{ choices.suggestions }} 条候选未计入</span>
      </div>
      <button type="button" :disabled="loading" @click="refresh">重读源码</button>
      <button class="close" type="button" aria-label="关闭实现对照" @click="emit('close')">×</button>
    </header>
    <div class="intro">
      <nav aria-label="对照方式">
        <button v-for="label in modes" :key="label" type="button" :aria-pressed="mode===label" @click="mode=label">{{ label }}</button>
      </nav>
      <p class="excerpt" :title="region.summary || region.theory.start.text">{{ region.summary || region.theory.start.text }}</p>
    </div>
    <div v-if="selected.length===2" class="impl-cols selectors">
      <div v-for="(id,i) in selected" :key="i">
        <select :value="id" :aria-label="i?'右侧实现':'左侧实现'" @change="select(i,$event)">
          <option v-for="link in choices.links" :key="link.id" :value="link.id">{{ caption(link) }}</option>
        </select>
        <button type="button" :aria-label="i?'打开右侧实现':'打开左侧实现'" @click="go(id,i)" :disabled="loading || inspecting">{{ partAt(i)?.level?"定位调用":"打开" }} ↗</button>
      </div>
    </div>
    <div v-if="sides.length" class="impl-cols attributions">
      <div v-for="(side,i) in sides" :key="side.link.id">
        <span :title="sourceLabel(panes[i].path)">{{ sourceLabel(panes[i].path) }}</span>
        <strong v-if="!side.error">L{{ panes[i].start }}–{{ panes[i].end }}</strong>
        <em v-if="side.moved">位置已变</em>
        <em v-if="dirty?.(panes[i].path)">有草稿</em>
        <small v-if="notes[i]" :title="notes[i]?.detail">{{ notes[i]?.intent }} · {{ notes[i]?.completion }}</small>
      </div>
    </div>
    <p v-if="warning" role="alert" class="compare-warning">{{ warning }}</p>
    <div class="main">
      <p v-if="loading" role="status">正在重读两份源码…</p>
      <p v-else-if="!sides.length">请先给同一个原文块连上两处不同的实现。</p>
      <template v-else>
        <template v-if="mode==='调用关系'">
          <div class="call-toolbar">
            <span v-if="comparesReference">外部源码只分析文件内的调用。实际执行次序需运行验证。</span>
            <span v-else>按能定位的调用分层，含项目内明确引用的文件。实际执行次序需运行验证。</span>
            <label><input v-model="deep" type="checkbox">追到第三层</label>
          </div>
          <p v-if="inspecting" role="status">正在核对调用…</p>
          <div v-else class="impl-cols calls">
            <div v-for="(side,i) in analysis" :key="i" :class="i?'right-calls':'left-calls'">
              <p v-if="side.warning">{{ side.warning }}</p>
              <template v-else>
                <button v-for="(part,j) in side.parts" :key="j" type="button" :aria-pressed="focus[i]===j"
                  :style="{'--level':part.level}" @click="selectCall(i,j)">
                  <span>{{ j?part.name:"原关联块" }}</span><small>L{{ part.start }}–{{ part.end }}</small>
                </button>
                <p v-if="side.parts.length===1">未定位到可核对的直接调用。</p>
              </template>
            </div>
          </div>
        </template>
        <ImplementationEvidence v-if="mode==='实现细节'&&root&&usable" :key="selected.join('|')"
          :title="region.label" :region="region.id" :root="root" :sides="sides" :dirty="dirty" :drafts="drafts" v-model:aspect="aspect"/>
        <DiffViewer v-else-if="mode==='行差异' && usable" :key="selected.join('|')"
          class="two-way" focus-change side-by-side :path="sides[0].link.code.path" :modified-path="sides[1].link.code.path"
          :first-line="sides[0].start" :modified-first-line="sides[1].start" :original="sides[0].text" :modified="sides[1].text"/>
        <div v-else class="impl-cols previews">
          <article v-for="(side,i) in sides" :key="side.link.id" :aria-label="i?'右侧源码':'左侧源码'">
            <p v-if="side.error" role="alert">{{ side.error }}</p>
            <template v-else>
              <p v-if="mode==='按原理' && notes[i]?.detail" class="reason">{{ notes[i]?.detail }}</p>
              <SourceExcerpt :path="panes[i].path" :text="panes[i].text" :first="panes[i].start"
                :from="panes[i].from" :to="panes[i].to" :label="i?'右侧已保存源码':'左侧已保存源码'"/>
            </template>
          </article>
        </div>
      </template>
    </div>
    <footer><strong>{{ evidence }}</strong><span>仅对照已保存的源码，数学等价性和运行结果需另行验证。</span></footer>
  </dialog>
</template>

<style scoped>
.compare-impl {
  color:var(--pair-ink); background:var(--surface); padding:0;
  width:min(94vw,1620px); height:min(86vh,1050px);
  border:1px solid var(--line); border-radius:var(--radius-sheet); box-shadow:var(--shadow-popover);
  font-size:var(--type-ui); line-height:var(--line-ui); text-align:left; overflow:hidden;
}
.compare-impl[open],.main { display:flex; flex-direction:column; }
.compare-impl::backdrop { background:rgb(15 24 40 / 30%); }
header,footer,.subject,.intro,nav,.call-toolbar,.selectors>div,.attributions>div { display:flex; align-items:center; gap:var(--space-2); }
header,.intro,footer,.call-toolbar { padding:var(--space-2) var(--space-4); flex:none; }
header { border-bottom:1px solid var(--line); }
.subject { flex:1; min-width:0; gap:var(--space-3); }
h2,.subject span,.excerpt,.attributions span,.calls span { overflow:hidden; white-space:nowrap; text-overflow:ellipsis; }
h2 { font-size:var(--type-section); margin:0; line-height:var(--line-section); }
.subject span,.excerpt,.call-toolbar,small,footer,.attributions { font-size:var(--type-meta); color:var(--pair-muted); }
.intro { justify-content:space-between; gap:var(--space-4); }
p { margin:0; }
nav { gap:var(--space-1); flex-shrink:0; }
button,select { border:0; background:transparent; color:var(--pair-action); font:inherit; padding:var(--space-1) var(--space-2);
  border-radius:var(--radius-control); min-height:var(--control-default); cursor:pointer; white-space:nowrap; }
button:hover:enabled,button[aria-pressed=true] { background:var(--accent-soft); color:var(--accent-strong); }
button:focus-visible,select:focus-visible,article:focus-within { outline:2px solid var(--accent); outline-offset:-2px; }
button.close { font-size:var(--type-heading); color:var(--pair-muted); }
.impl-cols { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); }
.impl-cols> :last-child { border-left:1px solid var(--line); }
.selectors>div,.attributions>div { padding:var(--space-2) var(--space-4); min-width:0; }
.selectors { border-top:1px solid var(--line); }
select { min-width:0; width:100%; background:var(--surface); border:1px solid var(--line-strong); font-family:var(--mono); color:var(--ink); }
.attributions>div { padding-top:0; }
.attributions span { font-family:var(--mono); min-width:0; }
.attributions :is(small,em,strong) { flex:none; }
.attributions strong { color:var(--pair-action); font-weight:500; }
.attributions em { font-style:normal; color:var(--danger); }
.compare-warning,article [role=alert] { color:var(--danger); padding:var(--space-2) var(--space-4); }
.main { flex:1; min-height:0; border-top:1px solid var(--line); }
.main>p,.previews p,.calls p { padding:var(--space-3) var(--space-4); overflow-wrap:anywhere; }
.previews,.two-way { flex:1; min-height:0; }
.previews { overflow:hidden; }
article { min-height:0; display:flex; flex-direction:column; }
article p.reason { white-space:pre-wrap; max-height:24%; flex:none; overflow:auto; background:var(--canvas); }
.call-toolbar,footer { justify-content:space-between; }
.call-toolbar label { display:flex; gap:var(--space-1); align-items:center; white-space:nowrap; }
.calls { border-block:1px solid var(--line); min-height:0; max-height:34%; }
.calls>div { overflow:auto; padding:var(--space-1) var(--space-3); }
.calls button { display:flex; justify-content:space-between; align-items:center; width:100%;
  padding-left:calc(var(--space-2) + var(--level) * var(--space-4)); font-family:var(--mono); }
.calls small { flex:none; }
footer { border-top:1px solid var(--line); }
footer strong { font-weight:500; color:var(--ink); font-variant-numeric:tabular-nums; }
@media (max-width:1100px) {
  .attributions small { display:none; }
  .selectors>div,.attributions>div { padding-inline:var(--space-2); }
}
</style>
