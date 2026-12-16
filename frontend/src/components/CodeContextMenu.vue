<script setup lang="ts">
import { computed, inject, nextTick, ref } from "vue";
import ContextMenu, { type ContextMenuState } from "./ContextMenu.vue";
import { AgentSessionKey } from "../composables/useAgentSession";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { buildCodeExplainRequest, type CodeAiIntent } from "../lib/agentDrafts";
import { errorMessage } from "../lib/errors";
import { LINK_ROLES } from "../lib/linkRoles";
import { codeAnchorFromSelection, normalizeCodeSelection, resolveCodeRange } from "../lib/codeAnchors";
import { saveTheoryRegistry } from "../lib/theoryRegistrySave";
import { suggestTheoryCandidates } from "../lib/theoryCandidates";
import type { CodeSelection, LinkRole, TheoryLink, TheoryLinksView, TheoryRegion } from "../lib/types";

const workspace = inject(WorkspaceKey)!;
const agent = inject(AgentSessionKey, null);
const bridge = inject(BridgeKey, null);
const props = defineProps<{
  links: TheoryLinksView | null;
  /** Reads the live primary selection so an extra cursor range is not mistaken for the menu range. */
  primarySelection?: () => CodeSelection | null;
}>();
const menu = ref<ContextMenuState | null>(null);
const snapshot = ref<{ selection: CodeSelection; rawSelection: CodeSelection; content: string; view: TheoryLinksView; projectRoot: string; baseHash: string | null } | null>(null);
const candidatesOpen = ref(false);
const editingId = ref<string | null>(null);
const role = ref<LinkRole>("implements");
const note = ref("");
const deleteArmed = ref(false);
const manualRegionId = ref("");
const notice = ref("");
const candidatePanel = ref<HTMLElement | null>(null);
const editorPanel = ref<HTMLElement | null>(null);
const pending = ref(false);

const selectedLinks = computed(() => {
  const current = snapshot.value;
  if (!current) return [];
  return current.view.file.links.filter(link => {
    if (link.muted || link.code.path !== current.selection.path) return false;
    const range = resolveCodeRange(current.content, link.code);
    return range.status !== "stale" && range.start <= current.selection.endLine && range.end >= current.selection.startLine;
  });
});
const firstLink = computed(() => selectedLinks.value[0] ?? null);
const regions = computed(() => snapshot.value?.view.file.regions ?? []);
const candidates = computed(() => snapshot.value ? suggestTheoryCandidates(snapshot.value.selection.text, regions.value) : []);
const editingLink = computed(() => selectedLinks.value.find(link => link.id === editingId.value) ?? null);
const editingRegion = computed(() => regions.value.find(region => region.id === editingLink.value?.regionId) ?? null);

function sameSelection(left: CodeSelection, right: CodeSelection): boolean {
  return left.path === right.path && left.startLine === right.startLine && left.startColumn === right.startColumn
    && left.endLine === right.endLine && left.endColumn === right.endColumn;
}

function open(position: { x: number; y: number }) {
  const stored = workspace.state.codeSelection;
  const live = props.primarySelection?.() ?? null;
  const selection = stored && live && sameSelection(live, stored) ? live : stored;
  const file = workspace.state.file;
  const view = props.links;
  if (!selection?.text.trim() || !file || selection.path !== file.path || !view || workspace.state.fileLoading) return;
  snapshot.value = { selection: normalizeCodeSelection(selection), rawSelection: selection, content: file.content, view, projectRoot: workspace.state.project?.root ?? "", baseHash: view.exists ? view.hash : null };
  candidatesOpen.value = false;
  editingId.value = null;
  manualRegionId.value = "";
  notice.value = "";
  const items = [
    { id: "copy", label: "复制代码", select: () => copySelection(false) },
    { id: "copy-location", label: "复制代码与位置", select: () => copySelection(true) },
    { kind: "separator" as const, id: "associations" },
    ...(firstLink.value ? [
      { id: "focus", label: "定位对应理论", select: () => focusRegion(firstLink.value!.regionId) },
      { id: "edit", label: "编辑关联", select: editSelectedLink },
      { id: "unlink", label: "解除关联", danger: true, select: removeSelectedLink },
    ] : []),
    { id: "search", label: "关联理论 / 检索候选", select: () => { candidatesOpen.value = true; } },
    ...(agent ? [
      { kind: "separator" as const, id: "ai" },
      {
        id: "ai-actions",
        label: "AI 解读",
        title: "只发送当前代码选区、位置和已有关联",
        children: [
          { id: "ai-explain", label: "解释代码", select: () => askAgent("explain") },
          { id: "ai-formula", label: "还原数学公式", select: () => askAgent("formula") },
          { id: "ai-algorithm", label: "分析算法流程", select: () => askAgent("algorithm") },
          { id: "ai-complexity", label: "时间与空间复杂度", select: () => askAgent("complexity") },
          { id: "ai-consistency", label: "检查理论与实现是否一致", select: () => askAgent("consistency") },
        ],
      },
      { id: "handoff", label: "发送至 Agent", select: handoff },
    ] : []),
    { kind: "separator" as const, id: "extension" },
    {
      id: "note",
      label: firstLink.value?.note.trim() ? "编辑笔记" : "添加笔记",
      title: "复用关联说明保存这段代码的笔记",
      disabledReason: firstLink.value ? undefined : "该代码选区还没有关联理论；先建立关联再添加笔记",
      select: editSelectedLink,
    },
  ];
  menu.value = { anchor: position, items, ariaLabel: "代码选区操作", returnFocus: document.activeElement instanceof HTMLElement ? document.activeElement : null };
}
defineExpose({ open });

async function copySelection(includeLocation: boolean) {
  const selection = snapshot.value?.selection;
  if (!selection) return;
  const value = includeLocation
    ? `${selection.path}:L${selection.startLine}-L${selection.endLine}\n\`\`\`\n${selection.text}\n\`\`\``
    : selection.text;
  try {
    if (!bridge?.copyText) throw new Error("当前环境不支持复制。");
    await bridge.copyText(value);
    notice.value = includeLocation ? "已复制代码与位置。" : "已复制代码。";
  } catch (cause) { notice.value = errorMessage(cause); }
}

function chooseNewTheorySelection() {
  const paths = workspace.state.theoryPaths;
  const path = workspace.state.theoryPath && paths.includes(workspace.state.theoryPath)
    ? workspace.state.theoryPath
    : paths[0];
  if (!path || !workspace.selectTheory) {
    notice.value = "项目中还没有可选择的理论文档。";
    return;
  }
  workspace.selectTheory(path);
  candidatesOpen.value = false;
  notice.value = "已保留代码选区；请在理论文档中选段建区域，再使用“关联代码”。";
}


function focusRegion(regionId: string | null, path?: string) {
  const region = regions.value.find(item => item.id === regionId);
  if (!region) return;
  window.dispatchEvent(new CustomEvent("heron-focus-region", { detail: { path: path ?? region.theory.path, regionId: region.id } }));
  candidatesOpen.value = false;
}

function editSelectedLink() {
  const link = firstLink.value;
  if (!link) return;
  editingId.value = link.id;
  role.value = link.role;
  note.value = link.note;
  deleteArmed.value = false;
}

/** Opens the editor with the destructive action armed, so deletion stays deliberate. */
function removeSelectedLink() {
  const link = firstLink.value;
  if (!link) return;
  editSelectedLink();
  deleteArmed.value = true;
  notice.value = "再次点击“确认解除关联”以删除；此操作可撤销。";
}

// Edits and removals target stable link IDs, not the active file; the snapshot baseHash guards a file
// switch through CAS. Only new links recheck the project and active file after their asynchronous anchor resolves.
async function saveFile(
  file: TheoryLinksView["file"],
  intent: "save" | "delete" = "save",
  panelKind: "candidates" | "editor" = "editor",
) {
  if (pending.value) return false;
  const current = snapshot.value;
  if (!current) return false;
  const samePanelSnapshot = (active: typeof current) =>
    active === current ||
    (active.projectRoot === current.projectRoot && sameSelection(active.selection, current.selection));
  const projectRoot = workspace.state.project?.root;
  let ok = false;
  try {
    if (!projectRoot) {
      notice.value = "项目尚未打开，关联未保存。";
      return false;
    }
    if (!current.projectRoot || current.projectRoot !== projectRoot) {
      notice.value = "项目已切换，关联未保存。";
      return false;
    }
    pending.value = true;
    ok = await saveTheoryRegistry(file, current.projectRoot, current.view);
    if (ok) {
      notice.value = "关联已保存，可撤销。";
      return true;
    }
    const load = bridge?.loadTheoryLinks;
    if (!load) {
      notice.value = "关联未保存；当前环境无法读取最新关联数据。";
      return false;
    }
    try {
      const refreshed = await load();
      const active = snapshot.value;
      if (!active || workspace.state.project?.root !== current.projectRoot || !samePanelSnapshot(active)) {
        return false;
      }
      const nextHash = refreshed.exists ? refreshed.hash : null;
      if (nextHash !== current.baseHash) {
        snapshot.value = { ...active, view: refreshed, baseHash: nextHash };
        if (editingId.value) {
          const refreshedLink = refreshed.file.links.find(item => item.id === editingId.value);
          if (!refreshedLink) {
            editingId.value = null;
            deleteArmed.value = false;
            notice.value = "该关联已被外部操作删除，编辑已关闭；未保存。";
          } else {
            role.value = refreshedLink.role;
            note.value = refreshedLink.note;
            deleteArmed.value = false;
            notice.value = intent === "delete"
              ? "外部改动已保留，已重新载入；请再次点击解除关联。"
              : "外部改动已保留，已重新载入；请确认更新后的角色和说明后再次保存。";
          }
        } else if (manualRegionId.value &&
          !refreshed.file.regions.some(item => item.id === manualRegionId.value && !item.muted)) {
          manualRegionId.value = "";
          notice.value = "外部改动已保留，已重新载入；所选区域已不存在，请重新选择区域后确认。";
        } else {
          notice.value = "外部改动已保留，已重新载入；请再次确认关联。";
        }
      } else {
        notice.value = "关联未保存；最新数据未变化，请检查理论区状态后重试。";
      }
    } catch (cause) {
      if (snapshot.value && workspace.state.project?.root === current.projectRoot && samePanelSnapshot(snapshot.value)) {
        notice.value = `关联未保存；读取最新数据失败：${errorMessage(cause)}`;
      }
    }
    return false;
  } finally {
    pending.value = false;
    if (!ok) {
      await nextTick();
      const panel = panelKind === "candidates" ? candidatePanel.value : editorPanel.value;
      panel?.querySelector<HTMLElement>(".source-context-notice")?.focus();
    }
  }
}

async function saveEdit() {
  const current = snapshot.value;
  const link = editingLink.value;
  if (!current || !link) return;
  const now = new Date().toISOString();
  const file = { ...current.view.file, links: current.view.file.links.map(item => item.id === link.id ? { ...item, role: role.value, note: note.value.trim(), updatedAt: now } : item) };
  if (await saveFile(file)) editingId.value = null;
}

async function deleteLink() {
  const current = snapshot.value;
  const link = editingLink.value;
  if (!current || !link) return;
  if (!deleteArmed.value) { deleteArmed.value = true; return; }
  const file = { ...current.view.file, links: current.view.file.links.filter(item => item.id !== link.id) };
  if (await saveFile(file, "delete", "editor")) editingId.value = null;
}

function linkManualRegion() {
  const region = regions.value.find(item => item.id === manualRegionId.value && !item.muted);
  if (region) createLink(region);
}

async function createLink(region: TheoryRegion) {
  const current = snapshot.value;
  if (!current) return;
  const selection = current.selection;
  if (current.view.file.links.some(link => link.regionId === region.id && link.code.path === selection.path && link.code.start <= selection.endLine && link.code.end >= selection.startLine)) {
    notice.value = "该区域已有关联覆盖此代码选区，未重复创建。";
    return;
  }
  let code;
  const projectRoot = workspace.state.project?.root;
  const filePath = workspace.state.file?.path;
  try { code = await codeAnchorFromSelection(current.rawSelection); }
  catch (cause) { notice.value = `无法保存代码锚点：${errorMessage(cause)}`; return; }
  if (workspace.state.project?.root !== projectRoot || projectRoot !== current.projectRoot) {
    notice.value = "项目已切换，关联未保存。";
    return;
  }
  if (snapshot.value !== current) {
    notice.value = "关联数据已重新载入，请再次确认区域后保存。";
    return;
  }
  if (workspace.state.file?.path !== filePath || filePath !== selection.path) {
    notice.value = "文件已切换，关联未保存。";
    return;
  }
  const now = new Date().toISOString();
  const link: TheoryLink = {
    id: crypto.randomUUID(), regionId: region.id, role: "implements", note: "", source: "user", review: "confirmed", muted: false, createdAt: now, updatedAt: now,
    theory: { path: region.theory.path, heading: [...region.theory.heading], quote: { ...region.theory.start } },
    code,
  };
  void saveFile({ ...current.view.file, links: [...current.view.file.links, link] }, "save", "candidates").then(ok => { if (ok) candidatesOpen.value = false; });
}

function comparisonPrompt(intent: CodeAiIntent = "explain"): string | null {
  const current = snapshot.value;
  if (!current) return null;
  return buildCodeExplainRequest({
    path: current.selection.path, start: current.selection.startLine, end: current.selection.endLine, text: current.selection.text,
    links: selectedLinks.value.map(link => {
      const region = regions.value.find(item => item.id === link.regionId);
      return { path: region?.theory.path ?? link.theory.path, quote: region?.theory.start.text ?? link.theory.quote.text, label: region?.label ?? "未命名理论" };
    }),
    intent,
  });
}

async function askAgent(intent: CodeAiIntent = "explain") {
  const prompt = comparisonPrompt(intent);
  if (!agent || !prompt) return;
  if (!agent.configured.value) { agent.openSettings(); notice.value = "请先配置本地 Agent。"; return; }
  if (agent.state.running) { notice.value = "Agent 正在处理上一项请求。"; return; }
  agent.state.prompt = prompt;
  notice.value = "正在请求 Agent；请在 Agent 面板查看结果。";
  try { await agent.send(); } catch (cause) { notice.value = errorMessage(cause); }
}

function handoff() {
  const prompt = comparisonPrompt();
  if (!agent || !prompt) return;
  if (!agent.configured.value) { agent.openSettings(); notice.value = "请先配置本地 Agent。"; return; }
  agent.state.prompt = prompt;
  notice.value = "选区及上下文已填入 Agent 输入框，尚未发送。";
}
</script>

<template>
  <ContextMenu v-if="menu" :state="menu" @close="menu = null" />

  <section v-if="candidatesOpen && snapshot" ref="candidatePanel" class="source-theory-candidates" aria-label="理论候选">
    <header><strong>关联理论 / 检索候选</strong><button type="button" aria-label="关闭候选" @click="candidatesOpen = false">×</button></header>
    <p v-if="notice" class="source-context-notice is-inline" role="status" tabindex="-1">{{ notice }}</p>
    <div class="source-context-body">
      <p class="candidate-scope">仅检索已保存且未静音的理论区域，按真实原文匹配代码标识符。</p>
      <p v-if="!candidates.length" class="candidate-empty">没有足够明确的自动候选。仍可手动选择已有区域，或选择新理论选区。</p>
      <div class="manual-region-link">
        <label>已有理论区域
          <select v-model="manualRegionId" aria-label="选择已有理论区域">
            <option value="">请选择…</option>
            <option v-for="region in regions.filter(item => !item.muted)" :key="region.id" :value="region.id">{{ region.label }} · {{ region.theory.path }}</option>
          </select>
        </label>
        <button type="button" :disabled="!manualRegionId || pending" @click="linkManualRegion">关联所选区域</button>
        <button type="button" @click="chooseNewTheorySelection">选择新理论选区</button>
      </div>
      <article v-for="candidate in candidates" :key="candidate.region.id" class="theory-candidate">
        <button type="button" class="theory-candidate-open" @click="focusRegion(candidate.region.id)">{{ candidate.region.label }}</button>
        <span>{{ candidate.reason }}</span>
        <blockquote>{{ candidate.quote }}</blockquote>
        <button type="button" class="theory-candidate-link" :disabled="pending" @click="createLink(candidate.region)">关联代码选区</button>
      </article>
    </div>
  </section>

  <div v-if="editingLink" ref="editorPanel" class="source-link-editor" role="dialog" aria-modal="true" aria-label="编辑代码理论关联" @keydown.esc="editingId = null">
    <header><strong>{{ editingRegion?.label ?? "理论关联" }}</strong><button type="button" aria-label="关闭编辑" @click="editingId = null">×</button></header>
    <p v-if="notice" class="source-context-notice is-inline" role="status" tabindex="-1">{{ notice }}</p>
    <div class="source-context-body">
      <p>{{ editingLink.code.path }}:L{{ editingLink.code.start }}-L{{ editingLink.code.end }}</p>
      <label>角色<select v-model="role"><option v-for="item in LINK_ROLES" :key="item.value" :value="item.value">{{ item.label }}</option></select></label>
      <label>说明<textarea v-model="note" rows="4" maxlength="500" /></label>
      <p v-if="deleteArmed" role="alert">再次点击“确认解除关联”才会删除；此操作可撤销。</p>
      <footer><button type="button" class="source-link-cancel" @click="editingId = null">取消</button><button type="button" class="danger-button" @click="deleteLink">{{ deleteArmed ? "确认解除关联" : "解除关联" }}</button><button type="button" class="primary-button" :disabled="pending" @click="saveEdit">保存关联</button></footer>
    </div>
  </div>
  <p v-if="notice && !candidatesOpen && !editingLink" class="source-context-notice" role="status">{{ notice }}</p>
</template>

<style scoped>
.source-theory-candidates, .source-link-editor {
  position: absolute;
  z-index: 70;
  right: 16px;
  bottom: 16px;
  width: min(380px, calc(100% - 32px));
  max-height: min(70%, 480px);
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  border: 1px solid var(--line-strong);
  border-radius: 8px;
  background: var(--canvas);
  box-shadow: 0 8px 24px rgb(20 32 38 / 16%);
}
header, footer { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
header { flex: none; }
header button { border: 0; background: transparent; color: var(--muted); font-size: var(--type-heading); }
.source-context-body { overflow: auto; }
.candidate-scope, .candidate-empty, .source-link-editor .source-context-body > p { color: var(--muted); font-size: var(--type-meta); line-height: 1.6; }
.theory-candidate { display: grid; gap: 6px; padding: 10px 0; border-top: 1px solid var(--line); font-size: var(--type-meta); }
.theory-candidate-open { padding: 0; text-align: left; color: var(--accent); font-weight: 600; }
.theory-candidate blockquote { margin: 0; color: var(--muted); line-height: 1.6; overflow-wrap: anywhere; }
.theory-candidate-link { justify-self: start; }
.manual-region-link { display: grid; gap: 8px; padding-top: 12px; border-top: 1px solid var(--line); }
.manual-region-link label { display: grid; gap: 5px; color: var(--muted); font-size: var(--type-meta); }
.manual-region-link select { min-width: 0; padding: 6px; border: 1px solid var(--line-strong); border-radius: 5px; background: var(--canvas); color: var(--body); }
.manual-region-link button { justify-self: start; }
.source-link-editor .source-context-body { display: grid; gap: 12px; }
.source-link-editor label { display: grid; gap: 6px; color: var(--muted); font-size: var(--type-meta); }
.source-link-editor select, .source-link-editor textarea { padding: 6px 8px; border: 1px solid var(--line-strong); border-radius: 5px; background: var(--canvas); color: var(--body); }
.source-context-notice { position: absolute; right: 16px; bottom: 12px; z-index: 60; margin: 0; padding: 8px 10px; border: 1px solid var(--line); border-radius: 5px; background: var(--canvas); color: var(--body); font-size: var(--type-meta); }
.source-context-notice.is-inline { position: static; flex: none; max-height: 90px; overflow: auto; border-color: var(--line-strong); }
</style>
