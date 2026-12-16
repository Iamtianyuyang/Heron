<script setup lang="ts">
import { computed, inject, onMounted, ref } from "vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import { NavigationKey } from "../composables/useNavigation";
import { BridgeKey } from "../lib/bridge";
import { errorMessage } from "../lib/errors";
import { cardDocument } from "../lib/cardDocument";
import { writeProjectText } from "../lib/projectText";
import type { TheoryRegion, TheoryLink } from "../lib/types";

const props = defineProps<{ cards: TheoryRegion[]; links: TheoryLink[] }>();
const emit = defineEmits<{ close: [] }>();
const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const bridge = inject(BridgeKey)!;
const dialog = ref<HTMLDialogElement>();
const query = ref("");
const title = ref("");
const error = ref("");
const saving = ref(false);
const selection = ref<string[]>([]);
const visible = computed(() => {
  const needle = query.value.trim().toLowerCase();
  return props.cards.filter(card =>
    [card.label, card.summary, card.theory.path, card.theory.start.text].some(value => value.toLowerCase().includes(needle))
  );
});
onMounted(() => dialog.value?.showModal());
function locate(card: TheoryRegion) {
  emit("close");
  window.dispatchEvent(new CustomEvent("heron-focus-region", {
    detail: { path: card.theory.path, regionId: card.id },
  }));
}
async function create() {
  const root = workspace.state.project?.root;
  if (!root || saving.value) return;
  saving.value = true;
  error.value = "";
  let written = "";
  try {
    const cards = new Map(props.cards.map(card => [card.id, card]));
    const chosen = selection.value.map(id => cards.get(id)).filter((c): c is TheoryRegion => !!c);
    if (chosen.length !== selection.value.length) throw new Error("卡片已发生变化，请重新打开列表。");
    const { path, text } = cardDocument(title.value, chosen, props.links);
    await writeProjectText(bridge, root, path, null, text);
    written = path;
    if (workspace.state.project?.root !== root) return;
    await workspace.refresh({ throwOnError: true });
    if (workspace.state.project?.root !== root) return;
    navigation.openTheory(path);
    emit("close");
  } catch (cause) {
    error.value = written ? "已写入 " + written + "，请刷新项目查看。" : errorMessage(cause);
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <Teleport to="body">
    <dialog ref="dialog" class="card-library" aria-label="我的卡片" @cancel.prevent="!saving && emit('close')">
      <header><h2>我的卡片 <small>{{ cards.length }}</small></h2>
        <button type="button" class="close" :disabled="saving" aria-label="关闭卡片库" @click="emit('close')">×</button>
      </header>
      <input v-model="query" type="search" placeholder="搜索标题、笔记或原文" aria-label="搜索卡片" />
      <div class="card-list">
        <p v-if="!cards.length">在论文中选中文字，点「贴卡片」写下你的理解。</p>
        <p v-else-if="!visible.length">没有找到相符的卡片。</p>
        <div v-for="card of visible" :key="card.id" class="library-entry">
          <label>
            <input v-model="selection" type="checkbox" :value="card.id" :disabled="saving" />
            <span><strong>{{ card.label }}</strong>
              <span class="excerpt">{{ card.summary || card.theory.start.text }}</span>
              <small>{{ card.theory.path }}</small>
            </span>
          </label>
          <button type="button" :disabled="saving" @click="locate(card)">回到原文 ↗</button>
        </div>
      </div>
      <form @submit.prevent="create">
        <span>按勾选顺序生成 Markdown 文档 · 已选 {{ selection.length }} 张</span>
        <div>
          <input v-model="title" :disabled="saving" required placeholder="新文档标题" aria-label="新文档标题" maxlength="120" />
          <button type="submit" :disabled="saving || !selection.length || !title.trim()">{{ saving ? '正在生成…' : '生成文档' }}</button>
        </div>
        <p v-if="error" role="alert">{{ error }}</p>
      </form>
    </dialog>
  </Teleport>
</template>

<style scoped>
.card-library { width: min(580px, 92vw); max-height: 85vh; margin:auto; padding: 24px; border: 1px solid var(--line); border-radius: 16px; color: var(--ink); background: var(--surface); box-shadow: 0 24px 80px #16203b2e; }
.card-library[open] { display:flex; flex-direction:column; gap:16px; }
dialog::backdrop { background: rgb(27 34 56 / 28%); }
header, form div, .library-entry { display:flex; align-items:center; justify-content:space-between; gap:12px; }
h2 { font-size:var(--type-heading); margin:0; }
small, form span { color:var(--muted); font-size:var(--type-meta); font-weight:400; }
input:not([type=checkbox]) { min-width:0; padding: 10px 12px; font: inherit; border-radius: var(--radius-group); border: 1px solid var(--line-strong); color: var(--ink); background: #fbfcfe; }
input:focus-visible { outline: 2px solid var(--accent-line); }
.card-list { min-height: 100px; max-height: 46vh; overflow:auto; }
.library-entry { padding: 14px 6px; border-bottom:1px solid var(--line); }
.library-entry:has(input:checked) { background: #f5f7ff; }
label { flex:1; min-width:0; display:flex; align-items:flex-start; gap:12px; cursor:pointer; }
label span { min-width:0; overflow-wrap:anywhere; }
input[type=checkbox] { margin-top:4px; accent-color:var(--accent); }
.excerpt { display:-webkit-box; -webkit-line-clamp:2; -webkit-box-orient: vertical; overflow:hidden; color:var(--body); margin:5px 0; font-size:var(--type-ui); line-height:1.6; }
button { border:none; color:var(--accent); background:none; cursor:pointer; font:inherit; font-size:var(--type-meta); }
.close { color:var(--muted); font-size:var(--type-title); }
form div { margin-top:10px; }
form input { flex:1; }
form button { height:39px; padding:0 18px; font-size:var(--type-ui); color:white; background:var(--accent); border-radius: var(--radius-group); }
button:disabled { opacity:.45; cursor:default; }
[role=alert] { color:var(--danger); }
</style>
