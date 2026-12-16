<script setup lang="ts">
import { computed, inject, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { displaySource } from "../lib/sourceFolders";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { localResearch } from "../lib/researchStore";
import { errorMessage } from "../lib/errors";
import {
  differences, inspectWire, newWireRecord, saveWireRecord, wireStatus,
  type ScopeDepth, type WireProof, type WireRecord, type WireTarget,
} from "../lib/wireReview";

const props = defineProps<{
  root: string;
  target: WireTarget;
  content?: string;
  dirty: boolean;
  read: (path: string) => Promise<string>;
}>();
const emit = defineEmits<{ rewire: [id:string] }>();
const bridge = inject(BridgeKey)!;
const workspace = inject(WorkspaceKey, null);
const dialog = ref<HTMLDialogElement>();
const saved = ref<WireRecord>();
const conflict=ref<{latest?:WireRecord}>();
const conflictPanel=ref<HTMLElement>();
const combined=computed(()=>{
  const fresh=conflict.value?.latest?.detail.trim()??"";
  const mine=fields.value.detail.trim();
  return fresh&&mine&&fresh!==mine ? fresh+"\n\n"+mine : fresh||mine;
});
const fields = ref(newWireRecord());
const proof = ref<WireProof>();
const lines = ref<string[]>([]);
const expanded = ref<string>();
const imports=ref(new Map<string,string>());
const partsChanged = computed(() => fields.value.depth === saved.value?.depth ? summary.value?.changed : undefined);
const checked = ref(false);
const warning = ref("");
const failure = ref("");
const busy = ref(false);
const submitting = ref(false);
const opened = ref(false);
const path = computed(() => props.target.link.code.path);
const key = ["implementation", props.root, props.target.link.id];
const summary = computed(() => saved.value && wireStatus(saved.value, proof.value));
const label = computed(() => {
  if (!saved.value) return "";
  if (props.dirty) return "有草稿";
  if (busy.value && !opened.value) return "核对中";
  return summary.value?.display ?? "";
});

let request = 0;
async function check(depth: ScopeDepth, load = false) {
  const turn = ++request;
  busy.value = true;
  checked.value = false;
  warning.value = failure.value = "";
  proof.value = undefined;
  expanded.value = undefined;
  lines.value = [];
  try {
    if (load) {
      const record = await localResearch.get<WireRecord>("study", key);
      if (turn !== request) return;
      saved.value = record;
      fields.value = { ...(record ?? newWireRecord()) };
      depth = fields.value.depth;
    }
    if (!opened.value && !saved.value) return;
    if (props.dirty) throw new Error("源码有未保存的更改。保存后可重新核对。");
    const text = await props.read(path.value);
    if (turn !== request) return;
    const files=new Map<string,string>();
    const result = await inspectWire(props.target, text, depth, bridge,{files,read:props.read});
    if (turn !== request) return;
    imports.value=opened.value?files:new Map();
    proof.value = result;
    if (opened.value) lines.value = text.split(/\r?\n/);
    checked.value = !!summary.value?.reviewed && depth === saved.value?.depth;
  } catch (error) {
    if (turn === request) warning.value = errorMessage(error);
  } finally {
    if (turn === request) busy.value = false;
  }
}
async function show() {
  if (!dialog.value || opened.value) return;
  opened.value = true;
  dialog.value.showModal();
  await check(1,true);
}
function close() {
  if (submitting.value) return;
  opened.value = false;
  lines.value = [];
  imports.value.clear();
  dialog.value?.close();
  const reload=conflict.value||busy.value||fields.value.depth!==saved.value?.depth;
  conflict.value=undefined;
  if(reload)void check(1,true);
}
async function resolveConflict(append:boolean){
  if(!conflict.value||busy.value||submitting.value)return;
  const next=conflict.value.latest;
  const text=combined.value;
  if(append&&text.length>4000)return;
  conflict.value=undefined;
  saved.value=next;
  fields.value={...(next??newWireRecord())};
  if(append)fields.value.detail=text;
  await check(fields.value.depth);
  if(append)checked.value=false;
}
async function submit() {
  if (busy.value || submitting.value || conflict.value) return;
  const turn = ++request;
  submitting.value = true;
  failure.value = "";
  try {
    if (checked.value) {
      const current = await inspectWire(props.target, await props.read(path.value), fields.value.depth, bridge,{read:props.read});
      if (turn !== request) return;
      if (!proof.value || differences(proof.value,current).length) {
        proof.value = undefined;
        lines.value = [];
        warning.value = "源码在复核期间发生变化，请重新打开复核。";
        checked.value = false;
        throw new Error("源码在复核期间发生变化，请重新核对。");
      }
    }
    const record = saveWireRecord(fields.value,checked.value,proof.value);
    if (turn !== request) return;
    if (!await localResearch.putIfCurrent("study",key,saved.value,record)) {
      const latest=await localResearch.get<WireRecord>("study",key);
      if(turn!==request)return;
      conflict.value={latest};
      checked.value=false;
      await nextTick();
      conflictPanel.value?.scrollIntoView({block:"nearest"});
      conflictPanel.value?.focus();
      return;
    }
    if (turn !== request) return;
    saved.value = record;
    lines.value = [];
    imports.value.clear();
    opened.value = false;
    dialog.value?.close();
  } catch (error) {
    if (turn === request) failure.value = errorMessage(error);
  } finally {
    submitting.value = false;
  }
}

function recheck(event:Event){
  if(opened.value||busy.value||submitting.value||!saved.value?.approved)return;
  const changed=(event as CustomEvent<{root:string;path:string}>).detail;
  if(event.type==="heron:source-written"&&
     (changed?.root!==props.root||!proof.value?.parts.some(p=>p.path===changed?.path)))return;
  void check(1,true);
}
onMounted(()=>{
  window.addEventListener("heron:source-written",recheck);
  window.addEventListener("focus",recheck);
  void check(1,true);
});
watch([() => props.dirty, () => props.dirty ? undefined : props.content,
  () => props.target.link.updatedAt, () => props.target.region.updatedAt], () => {
  if (!opened.value) void check(1,true);
  else void check(fields.value.depth);
});
onBeforeUnmount(()=>{
  window.removeEventListener("heron:source-written",recheck);
  window.removeEventListener("focus",recheck);
  request++;dialog.value?.close();
});
defineExpose({ show, label });
</script>

<template>
  <dialog ref="dialog" class="wire-review" role="dialog" aria-labelledby="wire-check-title"
    @cancel.prevent="close">
    <form @submit.prevent="submit">
      <header>
        <h2 id="wire-check-title">实现状态</h2>
        <button type="button" aria-label="关闭实现状态" :disabled="submitting" @click="close">×</button>
      </header>
      <div class="wire-route">
        <strong :title="target.region.label">{{ target.region.label }}</strong>
        <span aria-hidden="true">→</span>
        <code :title="displaySource(path,workspace?.state.sourceFolders)">{{ target.link.code.symbol || path.split('/').at(-1) }}</code>
      </div>
      <div class="wire-scroll">
        <section v-if="conflict" class="wire-conflict" role="alert" ref="conflictPanel" tabindex="-1">
          <strong>另一处已修改这条记录，本次未写入。</strong>
          <template v-if="conflict.latest">
            <div>已存 · {{conflict.latest.intent}} · {{conflict.latest.completion}} · {{new Date(conflict.latest.updatedAt).toLocaleString()}}</div>
            <p>{{conflict.latest.detail||"未填说明"}}</p>
          </template>
          <p v-else>原记录已移除。</p>
          <small>下方保留了你刚写的内容。选好后仍需手动保存。</small>
          <div>
            <button type="button" :disabled="submitting||busy" @click="resolveConflict(false)">采用已存状态</button>
            <button type="button" :disabled="submitting||busy||!fields.detail.trim()||combined.length>4000" @click="resolveConflict(true)">沿用已存状态并附上我的说明</button>
          </div>
          <small v-if="combined.length>4000">合并后超过 4000 字，请先精简下方说明。</small>
        </section>
        <fieldset :disabled="busy || submitting">
          <div class="wire-fields">
            <label>实现意图
              <select v-model="fields.intent">
                <option>对照原文</option><option>自定义改进</option><option>待适配</option>
              </select>
            </label>
            <label>完成程度
              <select v-model="fields.completion">
                <option>未判定</option><option>未实现</option><option>部分实现</option><option>已实现</option>
              </select>
            </label>
          </div>
          <label>修改理由与待确认的问题
            <textarea v-model="fields.detail" rows="3" maxlength="4000" placeholder="例如，保留论文里的均值计算，改用固定方差。"></textarea>
          </label>
          <div class="wire-scope">
            <label>复核范围
              <select v-model.number="fields.depth" @change="check(fields.depth)">
                <option :value="0">仅关联代码</option>
                <option :value="1">包括直接调用</option>
                <option :value="3">向下检查三层</option>
              </select>
            </label>
            <small v-if="proof?.method === 'syntax'">按保存的源码核对可定位的调用，含明确引用的本地文件</small>
            <small v-else-if="proof">此文件按选中行的文本核对</small>
          </div>
          <div class="wire-inspection">
            <p v-if="busy" role="status">正在读取已保存的源码…</p>
            <p v-else-if="warning" role="alert">{{ warning }}</p>
            <template v-else-if="proof">
              <p v-if="partsChanged?.length" class="wire-warning" role="status">{{ partsChanged.join("，") }}</p>
              <p v-else-if="saved?.approved && fields.depth !== saved.depth" role="status">范围已调整，请核对后再确认。</p>
              <div v-for="part in proof.parts" :key="part.name">
                <button type="button" class="wire-part" :aria-expanded="expanded === part.name"
                  :title="'查看源码 · ' + (part.name || path)" @click="expanded = expanded === part.name ? undefined : part.name">
                  <span>{{ ['已关联', '直接调用', '第二层', '第三层'][part.level] }}</span>
                  <code>{{ part.name || path.split('/').at(-1) }}</code>
                  <span>L{{ part.start }}–{{ part.end }}</span>
                  <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
                    <path d="m4 2 4 4-4 4" fill="none" stroke="currentColor" stroke-width="1.5"/>
                  </svg>
                </button>
                <pre v-if="expanded === part.name" tabindex="0">{{ (part.path ? (imports.get(part.path)??"").split(/\r?\n/) : lines).slice(part.start-1,part.end).join("\n") }}</pre>
              </div>
            </template>
          </div>
        </fieldset>
      </div>
      <label class="wire-confirm">
        <input v-model="checked" type="checkbox" :disabled="!!conflict || !proof || busy || submitting">
        我已复核这条连线所对应的实现
      </label>
      <p v-if="failure" role="alert">{{ failure }}</p>
      <footer>
        <small>只记在本机，其他连线保持原样</small>
        <button type="button" v-if="!proof && warning && !dirty" :disabled="busy || submitting"
          @click="close();emit('rewire',target.link.id)">改接</button>
        <button type="button" :disabled="submitting" @click="close">取消</button>
        <button class="primary-button" type="submit" :disabled="!!conflict || busy || submitting">保存状态</button>
      </footer>
    </form>
  </dialog>
</template>

<style scoped>
.wire-review {
  width: min(510px, 90vw); max-height: calc(100vh - 24px); padding: var(--space-5);
  border: 1px solid var(--line); border-radius: 12px;
  box-shadow: var(--shadow-popover); background: var(--surface);
  color: var(--ink); font-size: var(--type-ui);
}
.wire-conflict {display:grid;gap:var(--space-2);padding:var(--space-3);background:var(--accent-soft);
  margin-block-end:var(--space-4);border-radius:var(--radius-control);overflow-wrap:anywhere;}
.wire-conflict div {display:flex;gap:var(--space-2);flex-wrap:wrap;}
.wire-conflict p {margin:0;white-space:pre-wrap;max-height:7rem;overflow:auto;}
.wire-review::backdrop { background: color-mix(in srgb, var(--ink) 22%, transparent); }
form, fieldset, label { display: grid; gap: var(--space-3); min-width: 0; }
form {
  display: flex; flex-direction: column;
  max-height: min(85vh, calc(100vh - 2 * var(--space-5) - 30px));
}
form > :not(.wire-scroll) { flex-shrink: 0; }
.wire-scroll { min-height: 0; overflow: auto; }
fieldset { margin: 0; padding: 2px; border: 0; }
header, footer, .wire-confirm, .wire-route, .wire-scope, .wire-scope label {
  display: flex; align-items: center; gap: var(--space-2); min-width: 0;
}
header { justify-content: space-between; }
h2 { margin: 0; font-size: var(--type-section); }
label { font-weight: 500; gap: var(--space-1); }
.wire-route, .wire-part, small { font-size: var(--type-meta); color: var(--muted); }
.wire-route strong { color: var(--ink); font-weight: 600; }
.wire-route strong, code { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
code { font-family: var(--mono); color: var(--pair-ink); }
.wire-fields { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-3); }
select, textarea, button:not(.primary-button) {
  font: inherit; font-weight: 400; color: var(--ink); border: 1px solid var(--line);
  border-radius: var(--radius-control); padding: var(--space-1) var(--space-2);
  background: var(--surface); min-height: var(--control-default);
}
button { cursor: pointer; }
button:not(.primary-button):hover { color: var(--accent); background: var(--accent-soft); }
header button:not(.primary-button) { border: 0; width: var(--control-default); font-size: var(--type-section); }
textarea { resize: vertical; line-height: var(--line-ui); }
.wire-inspection {
  min-width: 0; padding: var(--space-2) var(--space-3);
  border-radius: var(--radius-control); background: var(--shell);
}
.wire-scope { flex-wrap: wrap; }
@media (max-height: 720px) {
  form, fieldset { gap: var(--space-2); }
  textarea { height: 52px; }
}
button.wire-part:not(.primary-button) {
  display: grid; grid-template-columns: 4.6em 1fr max-content 12px; align-items: center;
  gap: var(--space-2); padding: var(--space-1); width: 100%; font-size: var(--type-meta);
  color: var(--muted); text-align: left; border: 0; background: transparent;
}
button.wire-part:not(.primary-button):is(:hover, [aria-expanded=true]) { background: var(--accent-soft); color: var(--pair-action); }
.wire-part[aria-expanded=true] svg { transform: rotate(90deg); }
.wire-part span:nth-last-child(2) { font-family: var(--mono); }
pre {
  white-space: pre-wrap; overflow-wrap: anywhere; margin: 0; color: var(--ink);
  padding: var(--space-2); font-family: var(--mono); font-size: var(--type-ui);
  line-height: var(--line-ui); background: var(--surface); tab-size: 4;
}
.wire-warning, [role=alert] { color: var(--danger); }
p { margin: 0; word-break: break-word; }
footer { border-top: 1px solid var(--line); padding-top: var(--space-3); }
footer small { flex: 1; }
input { accent-color: var(--accent); }
</style>
