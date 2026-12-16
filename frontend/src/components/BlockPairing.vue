<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { outerCell, suggestCells } from "../lib/blockPairs";
import type { BlockPair, selections } from "../lib/blockMap";
import { basename } from "../lib/files";
import { displaySource } from "../lib/sourceFolders";
import type { SourceFolder } from "../lib/types";

const props = defineProps<{
  group: ReturnType<typeof selections>;
  busy: boolean;
  sourceFolders?: SourceFolder[];
  error: string;
}>();
const emit = defineEmits<{ confirm: [pairs: BlockPair[]]; close: [] }>();
const dialog = ref<HTMLDialogElement>();
const checked = ref<string[]>([]);
const outer = computed(() => outerCell(props.group));
function suggest(outerOnly = false) {
  checked.value = suggestCells(props.group, outerOnly);
}
const pairs = computed(() => props.group.paper.flatMap(r => props.group.source.flatMap((s, i) =>
  checked.value.includes(r.id + ":" + i) && !s.existing.includes(r.id) ? [{ paper: r.id, source: s.id }] : [])));
onMounted(() => {
  suggest();
  dialog.value?.showModal();
});
onBeforeUnmount(() => dialog.value?.close());
</script>

<template>
  <dialog ref="dialog" class="block-pairing" aria-labelledby="pairing-title" @cancel.prevent="!busy && emit('close')">
    <header>
      <h2 id="pairing-title">确认块之间的连线</h2>
      <p>{{ group.paper.length }} 个原文块，{{ group.source.length }} 个代码块。勾选交叉处建立连线，已有的线会保留。</p>
    </header>
    <div class="block-grid">
      <table>
        <thead>
          <tr>
            <th scope="col">原文</th>
            <th v-for="({id,code}, column) in group.source" :key="id" scope="col" :title="displaySource(code.path,sourceFolders) + '\n' + code.snippet.slice(0,240)">
              <bdi><span v-if="outer?.column === column">外层 · </span>{{ code.symbol || basename(code.path) }}</bdi>
              <small>{{ basename(code.path) }} · L{{ code.start }}{{ code.end === code.start ? '' : '–' + code.end }}</small>
            </th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="region in group.paper" :key="region.id">
            <th scope="row" :title="region.label">
              <i :style="{ background: 'var(--region-' + (region.color ?? 0) + ')' }"></i><span v-if="outer?.paperId === region.id">外层 · </span>{{ region.label }}
            </th>
            <td v-for="(item,i) in group.source" :key="item.id">
              <span v-if="item.existing.includes(region.id)">已连线</span>
              <label v-else>
                <input v-model="checked" type="checkbox" :disabled="busy" :value="region.id + ':' + i"
                  :aria-label="region.label + ' ↔ ' + displaySource(item.code.path,sourceFolders) + ' L' + item.code.start" />
              </label>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <p v-if="error" role="alert">{{ error }}</p>
    <footer>
      <button type="button" :disabled="busy" @click="suggest()">{{ outer ? '外层和细节' : '按顺序建议' }}</button>
      <button v-if="outer && !outer.saved" type="button" :disabled="busy" @click="suggest(true)">只连外层</button>
      <button type="button" :disabled="busy" @click="$emit('close')">继续选择</button>
      <button type="button" class="primary-button" :disabled="!pairs.length || busy" @click="$emit('confirm', pairs)">
        确认 {{ pairs.length }} 条连线
      </button>
    </footer>
  </dialog>
</template>

<style scoped>
.block-pairing {
  width: min(760px, 92vw);
  max-height: 80vh;
  padding: 0;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--surface);
  color: var(--ink);
  box-shadow: var(--shadow-popover);
  font-size: var(--type-ui);
}
.block-pairing[open] { display: flex; flex-direction: column; gap: var(--space-3); }
.block-pairing::backdrop { background: color-mix(in srgb, var(--ink) 22%, transparent); }
header { padding: var(--space-5) var(--space-5) 0; }
h2 { margin: 0; font-size: var(--type-section); }
p { margin: var(--space-2) 0 0; color: var(--muted); }
p[role=alert] { color: var(--danger); padding-inline: var(--space-5); }
.block-grid { overflow: auto; max-height: 55vh; border-block: 1px solid var(--line); }
table { width: 100%; border-spacing: 0; }
th, td { padding: var(--space-2) var(--space-3); border-bottom: 1px solid var(--line); text-align: center; }
th { font-weight: 500; }
th span { color: var(--accent-strong); font-family: var(--font-ui, inherit); }
thead th { position: sticky; top: 0; background: var(--shell); z-index: 1; }
th:first-child { position: sticky; left: 0; text-align: left; background: var(--canvas); min-width: 150px; }
thead th:first-child { z-index: 2; }
th bdi, small { display: block; max-width: 220px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
th bdi { font-family: var(--mono); }
th i { display: inline-block; width: 8px; height: 8px; border-radius: 2px; margin-right: var(--space-2); }
small, td span { color: var(--muted); font-size: var(--type-meta); }
td label { display: grid; place-items: center; min-height: var(--control-default); cursor: pointer; }
td:has(input:checked) { background: var(--accent-soft); }
input { width: 16px; height: 16px; margin: 0; accent-color: var(--accent); cursor: pointer; }
footer { display: flex; flex-wrap: wrap; gap: var(--space-2); align-items: center; padding: 0 var(--space-5) var(--space-4); }
button { cursor: pointer; font-size: var(--type-ui); min-height: var(--control-default); }
footer button:nth-last-child(2) { margin-left: auto; }
button:not(.primary-button) { color: var(--ink); background: var(--surface); border: 1px solid var(--line); border-radius: 6px; padding-inline: var(--space-3); }
button:not(:disabled):hover { filter: brightness(.96); }
</style>
