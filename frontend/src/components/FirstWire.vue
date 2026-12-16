<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import { wireDrop } from "../lib/blockDrawing";
import { connectorPath } from "../lib/connectorGeometry";
import WireTrace from "./WireTrace.vue";

// Only the bundled FlashAttention excerpt lives here. There is no project or bridge.
const formula = String.raw`\tilde{P}_{ij} = \exp(S_{ij} - m_{ij})`;
const rows = [
  { id:"qk", symbol:"Sᵢⱼ", name:"分块打分", line:211, text:"qk * softmax_scale + bias", tone:0 },
  { id:"p", symbol:"P̃ᵢⱼ", name:"在线 softmax 概率", line:213, text:"tl.exp(qk - m_ij[:, None])", tone:2 },
] as const;
type Row = typeof rows[number];
type Side = "theory" | "code";
interface End { row: Row; side: Side }
interface Site extends End { rect: DOMRect }
const stage = ref<HTMLElement>();
const cue = ref<InstanceType<typeof WireTrace>>();
const complete = ref(false);
const selected = ref<End>();
const tip = ref("");
const active = ref("qk");
const sites = shallowRef<Site[]>([]);
const drag = shallowRef<{start:End; pointer:number; x:number; y:number}>();
const pointer = shallowRef<{x:number;y:number}>();
const target = computed(() => {
  if (!pointer.value || !drag.value) return;
  const start = drag.value.start;
  return wireDrop(sites.value.filter(s => s.side !== start.side), pointer.value, start.side === "theory" ? "left" : "right");
});
const status = computed(() => {
  if (target.value && target.value.row.id === drag.value?.start.row.id) return "松开连线";
  if (tip.value) return tip.value;
  const from = drag.value?.start || selected.value;
  if (from) return from.side === "theory" ? "选择右侧第 " + from.row.line + " 行" : "选择左侧「" + from.row.name + "」";
  if (complete.value) return "两块都连好了，FlashAttention 用一个内核完成分块注意力。";
  return "把「在线 softmax 概率 P̃」的圆点拖到第 213 行 p = …，也可以依次点选两块。";
});

function measure() {
  const el = stage.value;
  if (!el) return;
  const base = el.getBoundingClientRect();
  // Absolute SVG layers start inside the stage's border.
  const left = base.left + el.clientLeft;
  const top = base.top + el.clientTop;
  sites.value = Array.from(el.querySelectorAll<HTMLElement>("[data-example]")).map(button => {
    const r = button.getBoundingClientRect();
    return { side: button.dataset.side as Side, row: rows.find(x => x.id === button.dataset.example)!,
      rect:new DOMRect(r.left-left, r.top-top, r.width, r.height) };
  });
}
const port = (site:Site) => ({
  x:site.side === "theory" ? site.rect.right : site.rect.left,
  y:site.rect.top + site.rect.height/2, side:null, visible:true,
});
function route(row:Row) {
  const a=sites.value.find(s=>s.side==="theory" && s.row.id===row.id);
  const b=sites.value.find(s=>s.side==="code" && s.row.id===row.id);
  if (!a || !b || b.rect.left <= a.rect.right) return "";
  return connectorPath(port(a), port(b), a.rect.right+1, b.rect.left-1);
}
const lines = computed(() => rows.filter(r=>r.id==="qk" || complete.value)
  .map(r=>({id:r.id, tone:r.tone, d:route(r)})).filter(line=>line.d));
const preview = computed(() => {
  const a=drag.value?.start;
  const p=pointer.value;
  if (!a || !p) return;
  if (target.value?.row.id===a.row.id) return route(a.row);
  const site=sites.value.find(s=>s.row.id===a.row.id && s.side===a.side);
  if (!site) return;
  const start=port(site);
  const mid=(start.x+p.x)/2;
  return "M"+start.x+" "+start.y+" C"+mid+" "+start.y+" "+mid+" "+p.y+" "+p.x+" "+p.y;
});
function link(a:End, b:End, motion:boolean) {
  if (a.row.id!==b.row.id) {
    selected.value=a;
    tip.value="「"+a.row.name+"」对应第 "+a.row.line+" 行，再选一次。";
    return;
  }
  selected.value=undefined;
  active.value=a.row.id;
  if (a.row.id==="p") complete.value=true;
  tip.value=a.row.id==="qk" ? "S 块在片上算完立即做在线 softmax，不写回 HBM。" : "";
  if (motion) cue.value?.show(a.row.id,a.side);
}
function choose(end:End, motion:boolean) {
  const from=selected.value;
  tip.value="";
  if (from && from.side!==end.side) return link(from,end,motion);
  if (from?.row.id===end.row.id) { selected.value=undefined; return; }
  if (end.row.id==="qk" || complete.value) return link(end,end,motion);
  selected.value=end;
}
function begin(e:PointerEvent, row:Row, side:Side) {
  if (!e.isPrimary || e.button!==0 || drag.value) return;
  const button=e.currentTarget as HTMLButtonElement;
  button.setPointerCapture(e.pointerId);
  tip.value="";
  measure();
  drag.value={ start:{row,side}, pointer:e.pointerId, x:e.clientX, y:e.clientY };
}
function move(e:PointerEvent) {
  const g=drag.value;
  if (!g || g.pointer!==e.pointerId || !stage.value) return;
  if (!pointer.value && Math.hypot(e.clientX-g.x,e.clientY-g.y)<4) return;
  const r=stage.value.getBoundingClientRect();
  pointer.value={x:e.clientX-r.x-stage.value.clientLeft,y:e.clientY-r.y-stage.value.clientTop};
}
function finish(e:PointerEvent) {
  const g=drag.value;
  if (!g || g.pointer!==e.pointerId) return;
  move(e);
  const next=target.value;
  const moved=!!pointer.value;
  cancel();
  if (!moved) choose(g.start,true);
  else if (next) link(g.start,next,true);
}
function cancel(e?:PointerEvent) {
  if (e && drag.value?.pointer!==e.pointerId) return;
  drag.value=pointer.value=undefined;
}
function clear() {
  cancel();
  selected.value=undefined;
  tip.value="";
}
function reset() {
  clear();
  active.value="qk";
  complete.value=false;
  stage.value?.querySelector<HTMLElement>('[data-example="p"]')?.focus();
}
let observer: ResizeObserver | undefined;
onMounted(() => {
  if (stage.value && typeof ResizeObserver!=="undefined") {
    measure();
    observer=new ResizeObserver(()=>{ cancel(); measure(); });
    observer.observe(stage.value);
    stage.value.querySelectorAll("[data-example]").forEach(el=>observer!.observe(el));
  }
  window.addEventListener("blur",clear);
});
onBeforeUnmount(()=>{
  window.removeEventListener("blur",clear);
  observer?.disconnect();
});
</script>
<template>
  <section class="first-wire" aria-label="连线练习" @keydown.esc.stop="clear">
    <div class="practice-head">
      <h2>连线练习</h2>
      <span role="status" :class="{'is-complete':complete}">{{status}}</span>
      <button v-if="complete" class="practice-reset" type="button" @click="reset">重来</button>
    </div>
    <div ref="stage" class="practice-stage" :class="{'is-dragging': pointer}"
      @pointermove="move" @pointerup="finish" @pointercancel="cancel" @lostpointercapture="cancel">
      <div v-for="side in (['theory','code'] as const)" :key="side" class="practice-sheet" :class="side">
        <header>
          <svg v-if="side==='theory'" aria-hidden="true" viewBox="0 0 20 20">
            <path d="M10 5Q6 2 2 4v12q4-2 8 1 4-3 8-1V4q-4-2-8 1v12"/>
          </svg>
          <svg v-else aria-hidden="true" viewBox="0 0 20 20"><path d="m6 6-4 4 4 4m8-8 4 4-4 4m-2-11-4 14"/></svg>
          <strong>{{ side==='theory' ? "FlashAttention 论文" : "flash_attn_triton.py" }}</strong>
          <span>{{ side==='theory' ? "§3.1" : "_fwd_kernel" }}</span>
        </header>
        <div v-if="side==='theory'" class="practice-formula">
          <!-- The launcher has one fixed expression. Load the document typesetter only for documents. -->
          <math xmlns="http://www.w3.org/1998/Math/MathML" display="inline">
            <semantics>
              <mrow>
                <msub><mover accent="true"><mi>P</mi><mo>~</mo></mover><mrow><mi>i</mi><mi>j</mi></mrow></msub>
                <mo>=</mo><mi>exp</mi><mo>(</mo>
                <msub><mi>S</mi><mrow><mi>i</mi><mi>j</mi></mrow></msub><mo>−</mo>
                <msub><mi>m</mi><mrow><mi>i</mi><mi>j</mi></mrow></msub><mo>)</mo>
              </mrow>
              <annotation encoding="application/x-tex">{{ formula }}</annotation>
            </semantics>
          </math>
        </div>
        <div v-else class="practice-signature"><code><em>def</em> _fwd_kernel(…)</code></div>
        <button v-for="row in rows" :key="row.id" class="practice-piece"
          :style="{'--marker':'var(--region-'+row.tone+')'}"
          :class="{
            'is-linked':complete || row.id==='qk',
            'is-live': (drag?.start || selected)?.row.id===row.id || (complete && active===row.id),
            'is-target': target?.side===side && target.row.id===row.id && drag?.start.row.id===row.id
          }"
          type="button" :data-example="row.id" :data-side="side"
          :aria-label="side==='theory' ? row.symbol+' '+row.name : row.id+' 第 '+row.line+' 行'"
          :aria-pressed="selected?.row.id===row.id && selected.side===side"
          @pointerdown="begin($event,row,side)" @click="!$event.detail && choose({row,side},false)"
          @dragstart.prevent>
          <template v-if="side==='theory'">
            <i>{{ row.symbol }}</i><span>{{ row.name }}</span>
          </template>
          <template v-else>
            <small>{{ row.line }}</small>
            <code><b>{{ row.id }}</b> = {{ row.text }}</code>
          </template>
          <span aria-hidden="true" class="practice-port" />
        </button>
      </div>
      <svg class="practice-lines" width="100%" height="100%" aria-hidden="true">
        <path v-for="line of lines" :key="line.id" :d="line.d" :stroke="'var(--region-'+line.tone+')'" />
        <path v-if="preview && drag" :d="preview" :stroke="'var(--region-'+drag.start.row.tone+')'"
          :stroke-dasharray="target?.row.id===drag.start.row.id ? undefined : '4 4'"/>
      </svg>
      <WireTrace ref="cue" :lines="lines" :active="active" />
    </div>
    <footer><span>示例会同时打开 FlashAttention 论文与官方源码。</span><slot /></footer>
  </section>
</template>
<style scoped>
.first-wire {
  container-type:inline-size;
  margin-top:clamp(24px,5vh,56px);
  font-size:var(--type-ui); color:var(--body);
}
.practice-head, .practice-sheet header, footer {display:flex; align-items:center; gap:var(--space-3);}
.practice-head { margin-bottom:var(--space-3); min-height:var(--control-default); }
.practice-head h2 {margin:0; font-size:var(--type-section); line-height:var(--line-section); font-weight:600; color:var(--ink); white-space:nowrap;}
.practice-head span {line-height:var(--line-ui); color:var(--muted);}
.practice-head .is-complete {color:var(--accent-strong);}
.practice-reset {
  margin-left:auto; padding:0 var(--space-2); min-height:var(--control-dense); font:inherit; white-space:nowrap;
  border:0; background:transparent; color:var(--accent); border-radius:var(--radius-control); cursor:pointer;
}
.practice-reset:hover {background:var(--accent-soft);}
.practice-stage {
  position:relative; display:grid; grid-template-columns:minmax(0, .89fr) minmax(0, 1.11fr);
  gap:clamp(54px,10cqw,112px); padding:clamp(16px,3cqw,32px); isolation:isolate;
  background:radial-gradient(circle at center, var(--line-strong) .7px, transparent .9px) center / 14px 14px, var(--canvas);
  border:1px solid var(--line); border-radius:var(--radius-sheet) var(--radius-sheet) 0 0;
  user-select:none;
}
.practice-sheet {
  display:flex; flex-direction:column; gap:var(--space-2); align-self:center;
  min-width:0; border-radius:var(--radius-group); background:var(--surface);
  border:1px solid var(--line); box-shadow:var(--elevation-low); padding:var(--space-4);
}
.practice-sheet.theory { margin-bottom:var(--space-6); }
.practice-sheet.code { margin-top:var(--space-6); }
.practice-sheet header { color:var(--body); gap:var(--space-2); }
.practice-sheet header svg {flex:none; width:16px; height:16px;stroke:var(--muted); fill:none;stroke-width:1.5;stroke-linecap:round;stroke-linejoin:round;}
.practice-sheet header strong {font-weight:600;}
.practice-sheet header span, .practice-piece small {
  color:var(--muted);font-size:var(--type-meta);font-family:var(--mono); font-weight:400;
}
.practice-sheet header span { margin-left:auto; }
.practice-formula, .practice-signature {display:flex;align-items:center;min-height:44px; color:var(--ink);}
.practice-formula {justify-content:center;font-size:var(--type-heading);}
.practice-formula math {font-family:"Cambria Math","STIX Two Math",math;}
.practice-signature {padding-left:var(--space-3);font-family:var(--mono);}
.practice-signature em {font-style:normal;color:var(--region-2);}
.practice-piece {
  position:relative; min-width:0; display:flex; align-items:center; gap:var(--space-3);
  padding:var(--space-2) var(--space-3); min-height:40px;
  cursor:crosshair; border:1px dashed color-mix(in srgb,var(--marker) 62%,white);
  border-radius:var(--radius-control); background:var(--surface); font:inherit; text-align:left; color:var(--ink);
  touch-action:none;
}
.practice-piece:focus-visible, .practice-reset:focus-visible {outline:2px solid var(--accent); outline-offset:2px;}
.practice-piece.is-linked { border-style:solid; background:color-mix(in srgb,var(--marker) 6%,white); }
.practice-piece:is(:hover,:focus-visible,.is-live,.is-target) {
  border-color:var(--marker); background:color-mix(in srgb,var(--marker) 10%,white);
}
.practice-piece.is-target {outline:1px solid var(--marker);}
.practice-piece code,.practice-signature code {font:var(--type-ui)/var(--line-ui) var(--mono); overflow-wrap:anywhere;}
.practice-piece i {font-family:"Cambria Math","STIX Two Math",serif; font-size:var(--type-heading); line-height:var(--line-ui);min-width:18px;text-align:center;}
.practice-piece i, .practice-piece b {color:color-mix(in srgb,var(--marker) 80%,var(--ink));}
.practice-piece b {font-weight:600;}
.practice-port {
  display:grid; place-items:center; position:absolute; top:50%; transform:translateY(-50%);
  width:24px; height:24px; z-index:2;
}
.theory .practice-port {right:-13px;} .code .practice-port {left:-13px;}
.practice-port::before {
  content:""; width:10px; height:10px; background:var(--surface); border-radius:50%;
  border:1.5px solid var(--marker); box-shadow:0 0 0 2px var(--surface);
}
.is-linked .practice-port::before, .practice-piece:is(:hover,:focus-visible,.is-live) .practice-port::before {
  background:var(--marker); border-color:var(--surface); box-shadow:0 0 0 1.5px var(--marker), 0 0 0 3px var(--surface);
}
.is-target .practice-port::before {transform:scale(1.25);}
.practice-lines {position:absolute;inset:0; fill:none; stroke-width:1.8; pointer-events:none; stroke-linecap:round;}
footer {
  justify-content:space-between; padding:var(--space-3) var(--space-5);
  border:1px solid var(--line); border-top:0; border-radius:0 0 var(--radius-sheet) var(--radius-sheet);
  font-size:var(--type-meta); color:var(--muted);
}
@container (max-width:735px) {
  .practice-sheet {padding:var(--space-3);}
  .practice-signature,.practice-piece {padding-inline:var(--space-2);}
  .practice-sheet header span {display:none;}
  .practice-formula {font-size:var(--type-ui);}
  .practice-head span,.practice-piece code,.practice-signature code {font-size:var(--type-meta);}
  .practice-piece {gap:var(--space-2);}
  footer {padding-inline:var(--space-3);}
}
@container (max-width:540px) {
  .practice-stage {padding-inline:var(--space-2);gap:var(--space-8);}
  .practice-formula, .practice-signature, footer span {display:none;}
  .practice-sheet {padding:var(--space-2);}
  .practice-sheet header, .practice-piece {gap:var(--space-1);}
  .practice-piece small {display:none;}
  footer {justify-content:flex-end;}
}
</style>
