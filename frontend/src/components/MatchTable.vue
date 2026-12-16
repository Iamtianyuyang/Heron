<script setup lang="ts">
import { computed, inject, nextTick, onMounted, ref, watch } from "vue";
import SymbolOccurrences from "./SymbolOccurrences.vue";
import type { PaperOccurrence } from "../lib/symbolOccurrences";
import { termUses } from "../lib/symbolUsage";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { basename } from "../lib/files";
import { localResearch } from "../lib/researchStore";
import { matchSelections, suggestPairs, type Definition } from "../lib/matchTable";
import { saveTheoryRegistry } from "../lib/theoryRegistrySave";
import type { CodeSelection, TheoryLinksView } from "../lib/types";

const props = defineProps<{ defineFor?: string; active?: string | null; view: TheoryLinksView; hasDraft: (path: string) => boolean }>();
const emit = defineEmits<{ run: [action: () => Promise<void>, refresh?: boolean]; notice: [message: string]; jump: [id: string, link?: string]; locate:[hit:PaperOccurrence]; source:[selection:CodeSelection] }>();
const { state } = inject(WorkspaceKey)!;
const bridge = inject(BridgeKey)!;
const root = state.project!.root;
const paper = state.theoryPath ?? "";
const key = ["matrix", root, paper];
const query = ref("");
const ids = ref<string[]>([]);
const sources = ref<CodeSelection[]>([]);
const cells = ref<string[]>([]);
const terms = ref<Definition[]>([]);
let loadedTerms: Definition[] | undefined;
const symbol = ref(""), variable = ref(""), dimensions = ref(""), meaning = ref(""), scope = ref("");
const cards = computed(() => props.view.file.regions.filter(r => r.theory.path === paper && !r.muted));
const filtered = computed(() => {
  if (!query.value) return cards.value;
  const matches = new Set(entries.value.flatMap(term => confirmed(term).map(item => item.region.id)));
  return cards.value.filter(r => matches.has(r.id) ||
    [r.label, r.summary, r.theory.start.text].join(" ").includes(query.value));
});
const chosen = computed(() => ids.value.flatMap(id => cards.value.filter(card => card.id === id)));
const entries = computed(() => terms.value.filter(t => [t.symbol, t.variable, t.scope, t.meaning].join(" ").includes(query.value)));
const selection = state.codeSelection ? { ...state.codeSelection } : null;
const selectedName=selection?.text.trim();
const canReverse=selectedName&&selectedName.length<=128&&!/\s/.test(selectedName);
function suggest() { cells.value = suggestPairs(ids.value, sources.value); }
watch(ids, suggest);
function insert() {
  if (!selection?.text.trim() || sources.value.some(s => JSON.stringify(s) === JSON.stringify(selection))) return;
  sources.value.push(selection);
  suggest();
}
onMounted(() => emit("run", async () => {
  const staged = await localResearch.get<{ ids: string[]; sources: CodeSelection[] }>("study", key);
  ids.value = staged?.ids.filter(id => cards.value.some(r => r.id === id)) ?? (props.active ? [props.active] : []);
  sources.value = staged?.sources ?? [];
  insert();
  loadedTerms = await localResearch.get<Definition[]>("study", ["terms", root, paper]);
  terms.value = loadedTerms ?? [];
  if (props.defineFor) {
    const region = cards.value.find(r => r.id === props.defineFor);
    ids.value = region ? [region.id] : [];
    const token = region?.theory.start.text.trim() ?? "";
    if (token && token.length <= 12 && !/\s/.test(token)) symbol.value = token;
    const names = new Set(props.view.file.links.filter(l => !l.muted && l.regionId === props.defineFor &&
      l.code.startColumn != null && l.code.symbol === l.code.snippet).map(l => l.code.snippet));
    if (names.size === 1) variable.value = [...names][0];
    void nextTick(() => definitionForm.value?.querySelector("input")?.focus());
  }
}));
async function stage() {
  await localResearch.put("study", key, { ids: ids.value, sources: sources.value });
  emit("notice", "已暂存两侧选区。关闭窗口、更换文件并选中下一段源码，再打开研究。");
}
async function commit() {
  if (sources.value.some(s => props.hasDraft(s.path))) throw new Error("请先保存相关文件的草稿。");
  const file = await matchSelections(props.view, cells.value, sources.value, bridge);
  if (!await saveTheoryRegistry(file, root, props.view)) throw new Error("未写入，请检查关联版本后重试。");
  sources.value = [];
  cells.value = [];
  await localResearch.put("study", key, { ids: ids.value, sources: [] });
  emit("notice", "已建立关联。可以保留论文端，继续添加其他实现。");
}
const termPolicy = ref<NonNullable<Definition["policy"]>>("suggest");
const termBoundary = ref<NonNullable<Definition["boundary"]>>("paper");
const usage = computed(() => termUses(terms.value, props.view.file, paper));
const confirmed = (term: Definition) => (usage.value.get(term.id) ?? [])
  .filter(row => row.status === "confirmed" || row.status === "inherited");
const suggestions = (term: Definition) => (usage.value.get(term.id) ?? [])
  .filter(row => row.status === "suggested" || row.status === "ambiguous");
const boundaries = { paper: "本文", section: "当前章节", block: "所选块和子块", implementation: "同一源码文件和符号" };
const policies = { only: "仅已确认位置", suggest: "逐处推荐", inherit: "范围内自动沿用" };
const reviewable = (term: Definition) => suggestions(term).filter(row => row.status === "suggested").map(row => row.region.id);
const termEditing = ref("");
const definitionForm = ref<HTMLDetailsElement>();
function editDefinition(term: Definition) {
  termEditing.value = term.id;
  symbol.value = term.symbol;
  variable.value = term.variable;
  dimensions.value = term.dimensions;
  scope.value = term.scope;
  meaning.value = term.meaning;
  termBoundary.value = term.boundary ?? "paper";
  termPolicy.value = term.policy ?? "only";
  ids.value = [...term.ids];
  if (definitionForm.value) definitionForm.value.open = true;
  void nextTick(() => definitionForm.value?.querySelector("input")?.focus());
}
function clearDefinition() {
  termEditing.value = "";
  symbol.value = variable.value = dimensions.value = scope.value = meaning.value = "";
  termBoundary.value = "paper";
  termPolicy.value = "suggest";
  if (definitionForm.value) definitionForm.value.open = false;
}
async function saveTerm(term: Definition) {
  const exists = terms.value.some(t => t.id === term.id);
  const next = exists ? terms.value.map(t => t.id === term.id ? term : t) : [term,...terms.value];
  if (!await localResearch.putIfCurrent("study", ["terms", root, paper], loadedTerms, next)) {
    throw new Error("另一处更新了符号词典，请重新打开后核对。");
  }
  loadedTerms=next;
  terms.value = next;
  window.dispatchEvent(new Event("heron-dictionary-changed"));
}
function review(term: Definition, targets: string[], accept: boolean) {
  emit("run", async () => {
    const ids = accept ? [...new Set([...term.ids,...targets])] : term.ids.filter(id => !targets.includes(id));
    const ignored = accept ? (term.ignored ?? []).filter(id => !targets.includes(id))
      : [...new Set([...(term.ignored ?? []),...targets])];
    if (!ids.length) throw new Error("请至少保留一处已确认的位置。");
    await saveTerm({...term,ids,ignored});
    emit("notice", accept ? "已确认 " + targets.length + " 处释义。源码关联保持原样。" : "此处已停用这条释义。");
  });
}
async function defineTerm() {
  const previous = terms.value.find(t => t.id === termEditing.value);
  const anchors = chosen.value.map(r=>r.id);
  if (!anchors.length || !symbol.value.trim() || !meaning.value.trim()) throw new Error("请选择原文并填写符号和释义。");
  const term: Definition = { id: previous?.id ?? crypto.randomUUID(), symbol: symbol.value.trim(), variable: variable.value.trim(),
    dimensions: dimensions.value.trim(), scope: scope.value.trim(), meaning: meaning.value.trim(),
    paper, ids: anchors, ignored: previous?.ignored?.filter(id => !anchors.includes(id)),
    policy: termPolicy.value, boundary: termBoundary.value };
  await saveTerm(term);
  clearDefinition();
  query.value = "";
  emit("notice", "释义已保存在本机。可在块的圆点上悬停查看。");
}
</script>
<template>
  <section class="study-grid">
    <aside>
      <label class="study-field">文中卡片 · {{ cards.length }}<input v-model="query" placeholder="搜索原文、符号或变量"></label>
      <p v-if="!cards.length">先在论文中选择原文，贴上第一张卡片。</p>
      <label v-for="r in filtered" :key="r.id" class="matrix-card" :title="r.theory.start.text">
        <input v-model="ids" type="checkbox" :value="r.id"><span>{{ r.label }}<small>{{ r.theory.start.text.slice(0,65) }}</small></span>
      </label>
    </aside>
    <section>
      <template v-if="!defineFor">
      <h2>配对预览</h2>
      <p>在左侧勾选原文。源码选区会随窗口打开带入，可暂存后继续选择。只保存勾选的配对。</p>
      <div v-for="(s,i) in sources" :key="i" class="study-row">
        <strong>{{ i + 1 }} · {{ basename(s.path) }} L{{ s.startLine }}–{{ s.endLine }}</strong>
        <code :title="s.text">{{ s.text.trim().slice(0,48) }}</code>
        <button @click="sources.splice(i,1); suggest()">移出预览</button>
      </div>
      <table v-if="sources.length && chosen.length" class="matrix">
        <thead><tr><th>原文</th><th v-for="(_,i) in sources" :key="i">源码 {{ i+1 }}</th></tr></thead>
        <tbody><tr v-for="r in chosen" :key="r.id"><td>{{ r.label }}</td>
          <td v-for="(s,i) in sources" :key="i"><input v-model="cells" type="checkbox" :aria-label="r.label + ' ↔ ' + s.path + ' L' + s.startLine" :value="r.id+':'+i"></td>
        </tr></tbody>
      </table>
      <div class="study-row">
        <button class="primary-button" :disabled="!cells.length" @click="emit('run',commit,true)">确认 {{ cells.length }} 处关联</button>
        <button @click="emit('run', stage)">暂存选区</button>
        <button v-if="sources.length" @click="suggest">按顺序建议</button>
      </div>
      </template>
      <h3>符号词典</h3>
      <button v-if="canReverse" @click="query=selectedName??''">用选中的变量「{{selectedName}}」反查</button>
      <p v-if="query&&!entries.length">词典中还没有匹配的释义。</p>
      <details ref="definitionForm" :open="!!props.defineFor">
        <summary>{{ termEditing ? "编辑释义" : "为勾选的 " + chosen.length + " 处原文添加释义" }}</summary>
        <form @submit.prevent="emit('run',defineTerm)">
          <div class="study-row">
            <label class="study-field">符号<input v-model="symbol" maxlength="128" required></label>
            <label class="study-field">变量<input v-model="variable" maxlength="128"></label>
            <label class="study-field">维度<input v-model="dimensions" maxlength="100"></label>
            <label class="study-field">备注<input v-model="scope" maxlength="200" placeholder="章节或版本"></label>
          </div>
          <div class="study-row">
            <label class="study-field">同名符号<select v-model="termPolicy">
              <option v-for="(label,key) of policies" :key="key" :value="key">{{ label }}</option>
            </select></label>
            <label v-if="termPolicy !== 'only'" class="study-field">作用范围<select v-model="termBoundary">
              <option v-for="(label,key) of boundaries" :key="key" :value="key">{{ label }}</option>
            </select></label>
          </div>
          <small v-if="termPolicy !== 'only'">只检查已标记的原文片段和对应的代码摘录。遇到同名歧义或仅变量匹配时，等待你确认。</small>
          <label class="study-field">释义与推导<textarea v-model="meaning" maxlength="12000" required rows="3"></textarea></label>
          <div class="study-row">
            <button class="primary-button" :disabled="!chosen.length || !symbol.trim() || !meaning.trim()">保存释义</button>
            <button type="button" @click="clearDefinition">取消</button>
          </div>
        </form>
      </details>
      <article class="term-entry" v-for="term in entries" :key="term.id">
        <div class="study-row">
          <strong>{{ term.symbol }} {{ term.variable ? '↔ ' + term.variable : '' }}</strong>
          <small>{{ [term.dimensions,term.scope].filter(Boolean).join(" · ") }}</small>
          <button @click="editDefinition(term)">编辑释义</button>
        </div>
        <p>{{ term.meaning }}</p>
        <SymbolOccurrences :term="term" :links="view.file.links" :has-draft="hasDraft"
          @locate="emit('locate',$event)" @source="emit('source',$event)"/>
        <small>{{ policies[term.policy ?? 'only'] }} · {{ boundaries[term.boundary ?? 'paper'] }} · 已用 {{ confirmed(term).length }} 处</small>
        <div class="study-row" v-for="row in confirmed(term)" :key="row.region.id">
          <small v-if="row.status === 'inherited'">沿用</small>
          <button @click="emit('jump',row.region.id)">{{ row.region.label }} ↗</button>
          <button v-for="l in row.links" :key="l.id" @click="emit('jump',row.region.id,l.id)">{{ basename(l.code.path) }} L{{ l.code.start }} ↗</button>
          <button v-if="row.status==='inherited' || term.ids.length>1" @click="review(term,[row.region.id],false)">停用此处</button>
        </div>
        <div v-if="suggestions(term).length" class="term-suggest">
          <div class="study-row"><strong>可能的用法</strong>
            <button v-if="reviewable(term).length > 1" @click="review(term,reviewable(term),true)">确认 {{ reviewable(term).length }} 处无歧义建议</button>
          </div>
          <div v-for="row in suggestions(term)" :key="row.region.id" class="study-row">
            <button @click="emit('jump',row.region.id)">{{ row.region.label }} ↗</button>
            <small>{{ row.reason }}</small>
            <button @click="review(term,[row.region.id],true)">确认此处</button>
            <button @click="review(term,[row.region.id],false)">忽略</button>
          </div>
        </div>
        <details v-if="term.ignored?.length">
          <summary>已停用 {{ term.ignored.length }} 处</summary>
          <button v-for="r in cards.filter(c => term.ignored?.includes(c.id))" :key="r.id" @click="review(term,[r.id],true)">恢复「{{ r.label }}」</button>
        </details>
      </article>
    </section>
  </section>
</template>
<style scoped>
.matrix-card { display: flex; align-items: flex-start; gap: var(--space-2); padding-block: var(--space-3); cursor: pointer; }
.matrix-card small { display: block; }
.matrix { width: 100%; margin-bottom: var(--space-4); }
.matrix :is(td,th) { text-align: left; padding: var(--space-2); border-bottom: 1px solid var(--line); }
summary { padding-block: var(--space-3); cursor: pointer; }
.term-entry { margin-top: var(--space-4); padding-block: var(--space-4); border-top: 1px solid var(--line); }
.term-entry > .study-row:first-child button { margin-inline-start: auto; }
.term-entry p { white-space: pre-wrap; color: var(--ink); }
.term-entry > small { display: block; margin-block: var(--space-2); }
.term-suggest { border-inline-start: 2px solid var(--accent); padding-inline-start: var(--space-3); }
.term-entry button { overflow-wrap: anywhere; max-width: 100%; text-align: start; }
form > small { display: block; margin-bottom: var(--space-2); }
</style>
