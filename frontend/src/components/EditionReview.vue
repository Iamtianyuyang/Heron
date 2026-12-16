<script setup lang="ts">
import { computed,ref,watch,nextTick } from "vue";
import { useEditions,type EditionPair } from "../composables/useEditions";
import type { affectedImplementations } from "../lib/editionLinks";
import EditionPage from "./EditionPage.vue";

const props=defineProps<EditionPair & {oldBytes:string;newBytes:string;impacts:ReturnType<typeof affectedImplementations>;project?:string}>();
const emit=defineEmits<{busy:[value:boolean]}>();
const {before,after,oldPage,newPage,oldCards,active,card,ready,anchorPage,linked,missing,history,changes,diff,notice,
  selected,translated,explanation,pending,saving,hasTarget,currentTarget,clear,jump,locate,select,draw,confirm}
  = useEditions(props,b=>emit("busy",b));
const affected=computed(()=>props.impacts.filter(l=>l.card===active.value));
const showText=ref(true);
const showMarks=ref(true);
const textPane=ref<HTMLElement>();
function nextDifference(event:Event){
  const choice=event.target as HTMLSelectElement;
  if(choice.value!=="")jump(Number(choice.value));
  choice.value="";
}
watch([diff,showText],async()=>{
  await nextTick();
  for(const pane of textPane.value?.querySelectorAll("article")??[]){
    const mark=pane.querySelector("mark");
    pane.scrollTop=mark?Math.max(0,mark.offsetTop-pane.clientHeight/3):0;
  }
},{flush:"post"});
</script>

<template>
  <div class="editions">
    <div class="texts">
      <div class="pages" :aria-busy="!before?.ready||!after?.ready">
        <EditionPage ref="before" :paper="old" :data="oldBytes" :differences="showMarks?diff.old:undefined" :active="active" @page="oldPage=$event"/>
        <EditionPage ref="after" current :paper="current" :data="newBytes" :differences="showMarks?diff.current:undefined" :active="linked?.id" @page="newPage=$event"
          :editable="!!card&&!linked&&!saving" @notice="notice=$event" @selection="select" @area="draw"/>
      </div>
      <div class="compare-tools">
        <button type="button" :aria-expanded="showText" @click="showText=!showText">{{showText?'收起差异':'展开差异'}}</button>
        <label class="mark-toggle"><input v-model="showMarks" type="checkbox">原文标记</label>
        <select aria-label="跳到变化页" :disabled="!ready||!changes.length" @change="nextDifference">
          <option value="">{{ready?changes.length+" 组待对照页":"正在载入文字…"}}</option>
          <option v-for="(row,i) in changes" :key="i" :value="i">旧 {{row.old||'—'}} · 新 {{row.current||'—'}}</option>
        </select>
        <span>{{diff.limited?'长页仅标出变化范围，请看原文':'仅比对可提取的文字，图表和公式请核对原文'}}</span>
      </div>
      <div v-if="showText" ref="textPane" class="page-comparison">
        <article v-for="side in (['old','current'] as const)" :key="side" tabindex="0"
          :aria-label="side==='old'?'旧版文字差异':'新版文字差异'">
          <strong>{{side==='old'?'旧 · '+oldPage:'新 · '+newPage}}</strong>
          <span v-if="!ready">正在排版…</span>
          <span v-else-if="!diff[side].length">本页没有可提取的文字</span>
          <template v-else v-for="(part,i) in diff[side]" :key="i"><mark v-if="part.changed" :class="{gap:part.gap}" :aria-label="part.gap?'此处仅另一版有内容':undefined">{{part.text}}</mark><template v-else>{{part.text}}</template></template>
        </article>
      </div>
    </div>
    <aside class="decision">
      <h3>对照理论卡片 <span>{{oldCards.length}}</span></h3>
      <p v-if="!card">旧版没有卡片，可直接对照两版论文。</p>
      <template v-else>
        <select v-model="active" aria-label="旧版卡片" :disabled="saving">
          <option v-for="c in oldCards" :key="c.id" :value="c.id">{{c.label}}</option>
        </select>
        <button :disabled="!ready" @click="locate">定位两版原文 ↗</button>
        <p v-if="anchorPage&&anchorPage!==oldPage" class="off-page">当前卡片来自旧版第 {{anchorPage}} 页。正在查看第 {{oldPage}} 页。</p>
        <blockquote>{{card.summary||card.theory.start.text||card.label}}</blockquote>
        <div v-if="affected.length" class="related">
          <h4>可能受影响的实现 · {{affected.length}}</h4>
          <p :title="project">当前项目 · {{project?.split(/[\\/]/).pop()}}</p>
          <code v-for="link in affected" :key="link.id" :title="link.path">{{link.path.split('/').pop()}} · L{{link.start}}–{{link.end}}</code>
        </div>
        <p v-if="!ready" role="status">正在核对原文…</p>
        <template v-else-if="linked">
          <h4>{{linked.translated?'译版 · ':''}}{{linked.shared?'两版共享解释':'新版独立解释'}}</h4>
          <blockquote>{{current.cards.find(c=>c.id===linked?.id)?.summary}}</blockquote>
          <button v-if="linked.shared" :disabled="saving" @click="pending='separate'">停止共享解释</button>
        </template>
        <template v-else>
          <h4 v-if="missing">待复核 · 新版未找到原文</h4>
          <p class="target">{{currentTarget}}</p>
          <blockquote v-if="selected">{{selected.quote.text}}</blockquote>
          <label class="check"><input v-model="translated" type="checkbox" :disabled="saving">所选新版是译本</label>
          <button class="option" :disabled="saving||!hasTarget" @click="pending='share'">含义相同，共享解释</button>
          <button class="option" :disabled="saving||!hasTarget" @click="pending='independent'">另写新版解释</button>
          <button v-if="!missing" class="option" :disabled="saving" @click="pending='missing'">新版未找到，留待复核</button>
        </template>
        <div v-if="pending" class="confirm">
          <p v-if="pending==='share'">确认两版含义相同。以后修改标题或解释将同步，原文位置和代码连线分别保留。</p>
          <p v-else-if="pending==='separate'">两份解释都会保留，以后分别修改。</p>
          <p v-else-if="pending==='missing'">保留旧版卡片，找到位置后可以继续迁移。</p>
          <label v-else>新版解释<textarea v-model="explanation" :disabled="saving" rows="5" maxlength="1200"/></label>
          <button class="primary-button" :disabled="saving||pending==='independent'&&!explanation.trim()" @click="confirm">确认{{pending==='share'?'共享':pending==='missing'?'标记':pending==='separate'?'分开':'保存新版'}}</button>
          <button :disabled="saving" @click="pending=''" >取消</button>
        </div>
        <button v-if="!linked&&hasTarget&&!pending" :disabled="saving" @click="clear">重选位置</button>
        <p v-if="notice" class="message" role="status">{{notice}}</p>
        <details v-if="history.length" class="timeline">
          <summary>演变记录 · {{history.length}}</summary>
          <div v-for="(h,i) in history" :key="i">
            <strong>{{h.action}}</strong> · {{new Date(h.time).toLocaleString()}}
            <p v-if="h.prior">之前 · {{h.prior.label}} {{h.prior.summary}}</p>
            <p v-if="h.next">之后 · {{h.next.label}} {{h.next.summary}}</p>
          </div>
        </details>
      </template>
    </aside>
  </div>
</template>

<style scoped>
.editions,.texts,.pages,.page-comparison { display:grid; min-height:0; min-width:0; }
.editions { flex:1; grid-template-columns:minmax(0,1fr) clamp(286px,21vw,366px); }
.texts { grid-template-rows:minmax(0,1fr) auto auto; }
.pages,.page-comparison { grid-template-columns:repeat(2,minmax(0,1fr)); }
.compare-tools { display:flex; flex-wrap:wrap; gap:var(--space-2); align-items:center; padding:var(--space-1) var(--space-3);
  color:var(--muted); font-size:var(--type-meta); background:var(--shell); border-block:1px solid var(--line); }
.compare-tools span { margin-left:auto; }
.mark-toggle { display:flex; align-items:center; gap:var(--space-1); }
mark.gap { border-left:2px solid var(--frame-indigo); padding:0 1px; }
.off-page { padding:var(--space-2); background:var(--accent-soft); }
article { position:relative; overflow:auto; height:clamp(104px,17vh,210px); padding:var(--space-3) var(--space-4);
  white-space:pre-wrap; overflow-wrap:anywhere; font:inherit; line-height:var(--line-ui); color:var(--body); }
article:first-child { border-right:1px solid var(--line); }
article strong { font:var(--type-meta) var(--mono); margin-right:var(--space-2); color:var(--muted); }
mark { color:var(--ink); border-radius:2px; background:color-mix(in srgb,var(--frame-indigo) 17%,transparent); }
article:first-child mark { background:color-mix(in srgb,var(--warning,#cc8435) 24%,transparent); }
.decision { border-left:1px solid var(--line); padding:var(--space-4); overflow:auto; overflow-wrap:anywhere; min-width:0; }
.decision h3,.decision h4 { margin:0 0 var(--space-3); font-size:var(--type-label); font-weight:600; }
.decision h3 span, .decision p { color:var(--muted); font-size:var(--type-meta); }
.decision p { line-height:var(--line-ui); }
.decision .target { color:var(--accent-strong); }
.decision .message { background:var(--accent-soft); padding:var(--space-2); color:var(--ink); }
.decision blockquote { font:inherit; line-height:var(--line-ui); white-space:pre-wrap; margin:var(--space-2) 0 var(--space-4);
  padding:var(--space-2) var(--space-3); max-height:18vh; overflow:auto; border-left:2px solid var(--frame-indigo); background:var(--shell); }
button,select,textarea { min-height:var(--control-default); font:inherit; border-radius:var(--radius-control); }
button:not(.primary-button) { border:0; background:transparent; color:var(--pair-action); padding:var(--space-1) var(--space-2); }
button { cursor:pointer; }
button:disabled { cursor:default; opacity:.55; }
select,textarea { padding:var(--space-1) var(--space-2); color:var(--ink); border:1px solid var(--line-strong); background:var(--surface); }
.decision select,.decision textarea { width:100%; margin-bottom:var(--space-2); }
.decision .option { width:100%; text-align:left; background:var(--shell); margin-bottom:var(--space-1); }
button:enabled:not(.primary-button):hover { background:var(--accent-soft); }
.related,.timeline { padding-block:var(--space-3); margin-block:var(--space-3); border-top:1px solid var(--line); }
.related code { display:block; font-size:var(--type-meta); font-family:var(--mono); }
.check { display:flex; gap:var(--space-1); margin-bottom:var(--space-3); align-items:center; }
.timeline summary { cursor:pointer; color:var(--pair-action); }
.timeline div { padding-block:var(--space-2); font-size:var(--type-meta); }
.confirm { margin-top:var(--space-3); padding:var(--space-2); border:1px solid var(--line); border-radius:var(--radius-control); }
.confirm p { margin-top:0; }
@media(max-width:1100px){
  .editions { grid-template-columns:minmax(0,1fr) 252px; }
  .decision { padding:var(--space-3); }
  .compare-tools span { display:none; }
  article { padding:var(--space-2); font-size:var(--type-meta); }
}
</style>
