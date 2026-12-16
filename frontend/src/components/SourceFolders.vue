<script setup lang="ts">
import { computed, inject, nextTick, onBeforeUnmount, ref } from "vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import { NavigationKey } from "../composables/useNavigation";
import { BridgeKey } from "../lib/bridge";
import { errorMessage } from "../lib/errors";
import { folderFrom, sourceKey } from "../lib/sourceFolders";
import { useResizableSections } from "../composables/useResizableSections";
import type { SourceFolder, SourceListing } from "../lib/types";

const bridge = inject(BridgeKey)!;
const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const state = workspace.state;
const root = state.project!.root;
const folders = computed(() => state.sourceFolders ?? []);
const addButton = ref<HTMLButtonElement>();
const rootEl = ref<HTMLElement>();
const sectionSize = useResizableSections("heron.nav.sourceFolders");
const sectionActive = sectionSize.active;
function sourceResizeKey(event: KeyboardEvent) {
  if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
  event.preventDefault();
  const step = event.shiftKey ? 40 : 12;
  sectionSize.nudge("external", event.key === "ArrowUp" ? step : -step, rootEl.value, { min: 120 });
}
const list = ref<HTMLElement>();
const parentButton = ref<HTMLButtonElement>();
const cancelButton = ref<HTMLButtonElement>();
let pendingFocus: (() => void) | undefined;

function focusEntry(entry?: string) {
  const buttons = Array.from(list.value?.querySelectorAll<HTMLButtonElement>(".source-item:enabled") ?? []);
  const chosen = buttons.find(button => button.dataset.entry === entry);
  (chosen ?? buttons[0] ?? parentButton.value ?? addButton.value)?.focus();
}
function confirmRemoval(folder?: SourceFolder) {
  if (busy.value) return;
  const id = removing.value?.id;
  removing.value = folder;
  void nextTick(() => {
    if (folder) cancelButton.value?.focus();
    else focusEntry(id);
  });
}
const at = ref<{folder: SourceFolder; path: string; listing: SourceListing}>();
const removing = ref<SourceFolder>();
const busy = ref(false);
const error = ref("");
const expanded = ref(true);
const location = computed(() => at.value && [at.value.folder.name, at.value.path].filter(Boolean).join("/"));
let live = true;
const current = () => live && state.project?.root === root;
onBeforeUnmount(() => { live = false; });

async function perform(work: () => Promise<void>) {
  if (busy.value || !current()) return;
  busy.value = true;
  error.value = "";
  try { await work(); }
  catch (cause) { if (current()) error.value = errorMessage(cause); }
  finally {
    busy.value = false;
    const restore = pendingFocus;
    pendingFocus = undefined;
    await nextTick();
    if (current()) restore?.();
  }
}

async function browse(folder: SourceFolder, path = "", from?: string) {
  const listing = await bridge.browseSourceFolder!(root,folder.id,path);
  if (!current()) return;
  at.value = {folder,path,listing};
  expanded.value = true;
  await nextTick();
  if (list.value) list.value.scrollTop = 0;
  pendingFocus = () => focusEntry(from);
}

function attach() {
  removing.value = undefined;
  void perform(async () => {
    const folder = await bridge.chooseSourceFolder!(root);
    if (!folder || !current()) return;
    state.sourceFolders = [...folders.value.filter(item => item.id !== folder.id), folder];
    state.sourceFolderError = "";
    await browse(folder);
  });
}

function refresh() {
  void perform(async () => {
    const latest = await bridge.listSourceFolders!(root);
    if (!current()) return;
    state.sourceFolders = latest;
    state.sourceFolderError = "";
    const previous = at.value;
    const folder = latest.find(item => item.id === previous?.folder.id);
    if (folder && previous && folder.available) await browse(folder,previous.path);
    else at.value = undefined;
  });
}

function forget(folder: SourceFolder) {
  void perform(async () => {
    await bridge.forgetSourceFolder!(root,folder.id);
    if (!current()) return;
    state.sourceFolders = folders.value.filter(item => item.id !== folder.id);
    const tabs = state.openPaths.filter(path => folderFrom(path)?.id === folder.id);
    // Close inactive tabs first. Do not start another read in a revoked folder.
    for (const tab of tabs) if (tab !== state.selectedPath) workspace.closeCode(tab);
    if (state.selectedPath && tabs.includes(state.selectedPath)) workspace.closeCode(state.selectedPath);
    at.value = undefined;
    removing.value = undefined;
    pendingFocus = () => addButton.value?.focus();
  });
}

function up() {
  if (!at.value || busy.value) return;
  const {folder,path} = at.value;
  error.value = "";
  if (path) void perform(() => browse(folder,path.split("/").slice(0,-1).join("/"),path.split("/").at(-1)));
  else {
    at.value = undefined;
    void nextTick(() => focusEntry(folder.id));
  }
}

function open(name: string, directory: boolean) {
  if (!at.value || busy.value) return;
  const {folder,path} = at.value;
  const file = [path,name].filter(Boolean).join("/");
  if (directory) void perform(() => browse(folder,file));
  else navigation.openCode(sourceKey(folder.id,file));
}
function moveFocus(event: KeyboardEvent) {
  if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
  const rows = [...(list.value?.querySelectorAll<HTMLButtonElement>(".source-item:enabled") ?? [])];
  const i = rows.indexOf(event.target as HTMLButtonElement);
  if (i === -1) return;
  if (event.key === "ArrowDown") rows[i+1]?.focus();
  else if (event.key === "ArrowUp") rows[i-1]?.focus();
  else if (event.key === "Home") rows[0]?.focus();
  else if (event.key === "End") rows.at(-1)?.focus();
  else if (event.key === "ArrowLeft" && at.value) up();
  else if (event.key === "ArrowRight" && rows[i].hasAttribute("data-directory")) rows[i].click();
  else return;
  event.preventDefault();
  event.stopPropagation();
}
</script>

<template>
  <section ref="rootEl" class="source-folders" aria-label="外部源码" :aria-busy="busy"
    :style="expanded && folders.length ? sectionSize.style('external') : undefined">
    <div
      v-if="expanded && folders.length"
      class="section-resize-handle source-resize"
      :class="{ 'is-active': sectionActive === 'external' }"
      role="separator"
      aria-orientation="horizontal"
      aria-label="调整外部目录区域高度"
      title="拖动调整高度 · 双击恢复默认"
      tabindex="0"
      @pointerdown="sectionSize.start('external', $event, rootEl, { min: 120, invert: true })"
      @keydown="sourceResizeKey"
      @dblclick="sectionSize.reset('external')"
    />
    <div class="source-folder-head">
      <button v-if="folders.length" type="button" :aria-expanded="expanded" @click="expanded=!expanded">
        <svg aria-hidden="true" viewBox="0 0 16 16" :class="{folded:!expanded}"><path d="m4 6 4 4 4-4"/></svg>
        外部源码 <small>{{ folders.length }}</small>
      </button>
      <button v-if="folders.length || state.sourceFolderError" type="button" aria-label="刷新外部目录" title="刷新外部目录"
        :disabled="busy" @click="refresh">
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M13 6A5.4 5.4 0 1 0 13 10M13 2v4H9"/></svg>
      </button>
      <button ref="addButton" type="button" class="attach-source" :disabled="busy || state.treeLoading"
        aria-label="引用外部目录" title="引用外部目录 · 只读，原文件留在原处" @click="attach">
        <svg aria-hidden="true" viewBox="0 0 16 16"><path d="M8 3v10M3 8h10"/></svg>
        <span v-if="!folders.length">引用外部目录</span>
      </button>
    </div>
    <p v-if="error || state.sourceFolderError" role="alert">{{ error || state.sourceFolderError }}</p>
    <template v-if="expanded && folders.length">
      <div v-if="removing" class="source-remove" @keydown.esc.stop="confirmRemoval()">
        <p>移除「{{ removing.name }}」的引用并关闭相关标签？原文件与已保存的摘录都会保留。</p>
        <button ref="cancelButton" type="button" :disabled="busy" @click="confirmRemoval()">取消</button>
        <button type="button" :disabled="busy" @click="forget(removing)">移除引用</button>
      </div>
      <template v-else>
        <button ref="parentButton" v-if="at" type="button" class="source-location" :title="location" aria-label="返回上级目录" :disabled="busy" @click="up">
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 14V2m-5 5 5-5 5 5"/></svg>
          <bdi dir="ltr">{{ location }}</bdi>
          <small>只读</small>
        </button>
        <div ref="list" class="source-folder-list" @keydown="moveFocus">
          <template v-if="at">
            <button v-for="entry in at.listing.entries" :key="entry.name" type="button"
              class="source-item" :title="entry.name" :aria-disabled="busy" :data-entry="entry.name" :data-directory="entry.directory || undefined"
              :aria-current="!entry.directory && state.selectedPath===sourceKey(at.folder.id,[at.path,entry.name].filter(Boolean).join('/')) || undefined"
              @click="open(entry.name,entry.directory)">
              <svg aria-hidden="true" viewBox="0 0 16 16">
                <path v-if="entry.directory" d="M2 4h5l1.6 2H14v7H2ZM2 7h12"/>
                <path v-else d="m5 5-3 3 3 3m6-6 3 3-3 3M9 3 7 13"/>
              </svg>
              <bdi>{{ entry.name }}</bdi>
            </button>
            <p v-if="!at.listing.entries.length && !busy">这里没有可引用的源码或 Markdown。</p>
            <p v-if="at.listing.truncated">已到浏览上限，可直接引用更深一层的目录。</p>
          </template>
          <div v-for="folder in (at ? [] : folders)" :key="folder.id" class="source-root-row">
            <button type="button" class="source-item" :disabled="busy || !folder.available" :title="folder.path" :data-entry="folder.id" data-directory
              @click="perform(()=>browse(folder))">
              <svg aria-hidden="true" viewBox="0 0 16 16"><path d="M2 4h5l1.6 2H14v7H2ZM2 7h12"/></svg>
              <bdi>{{ folder.name }}<small>{{ folder.available ? folder.path : '目录不可用，请重新选择' }}</small></bdi>
            </button>
            <button type="button" :aria-label="'移除引用 '+folder.name" title="移除引用" :disabled="busy" @click="confirmRemoval(folder)">
              <svg viewBox="0 0 16 16" aria-hidden="true"><path d="m4 4 8 8m0-8-8 8"/></svg>
            </button>
          </div>
        </div>
      </template>
    </template>
  </section>
</template>

<style scoped>
.source-folders {
  display:flex; flex-direction:column; padding:var(--space-2); gap:var(--space-1);
  border-top:1px solid var(--line); flex:none; max-height:46%;
  color:var(--body); font:var(--type-ui)/var(--line-ui) var(--sans);
}
.section-resize-handle {
  position: relative; flex: none; height: 10px; margin: -4px 0 0; border-radius: 4px;
  cursor: row-resize; touch-action: none; outline: none;
}
.section-resize-handle::after {
  content: ""; position: absolute; left: 50%; top: 50%; width: 44px; height: 2px; border-radius: 2px;
  background: var(--line-strong); opacity: .55;
  transform: translate(-50%, -50%) scaleX(.64);
  transition: opacity var(--duration-select) ease, transform var(--duration-select) var(--ease-settle),
    background-color var(--duration-select) ease, box-shadow var(--duration-select) ease;
}
.section-resize-handle:hover::after, .section-resize-handle:focus-visible::after,
.section-resize-handle.is-active::after {
  opacity: 1; transform: translate(-50%, -50%) scaleX(1); background: var(--accent);
  box-shadow: 0 0 0 1px color-mix(in srgb, var(--accent) 16%, transparent);
}
.section-resize-handle:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
.source-folder-head,.source-root-row {display:flex; align-items:center;}
.source-folders button {
  min-width:var(--target-min); min-height:var(--control-dense); flex:none;
  display:flex; align-items:center; justify-content:center; gap:var(--space-1);
  padding:var(--space-1); border:0; border-radius:var(--radius-control);
  color:inherit; background:transparent; text-align:left; font:inherit; cursor:pointer;
  transition: transform var(--duration-tap) var(--ease-settle),
    background-color var(--duration-select) ease, color var(--duration-select) ease;
}
@media (prefers-reduced-motion: no-preference) { .source-folders button:active:enabled { transform: scale(.97); } }
.source-folders button:active:enabled {background:var(--shell-strong);}
@media (hover:hover) and (pointer:fine) { .source-folders button:hover:enabled {background:var(--shell);} }
.source-folders button:focus-visible {outline:2px solid var(--accent); outline-offset:-2px;}
.source-folders button:disabled {opacity:.6;cursor:default;}
.source-folders svg {width:15px;height:15px;flex:none;fill:none;stroke:currentColor;stroke-width:1.5;stroke-linejoin:round;stroke-linecap:round;}
.source-folders .folded {transform:rotate(-90deg);}
.source-folders button[aria-expanded] svg { transition: transform var(--duration-select) var(--ease-settle); }
.source-folder-head button[aria-expanded] {margin-right:auto;font-weight:600;}
.source-folders .attach-source {color:var(--accent-strong);}
.source-folders .source-location {color:var(--muted);background:var(--canvas);}
.source-location small {margin-left:auto;flex:none;}
.source-folder-list,.source-remove {overflow:auto;overscroll-behavior:contain;min-height:0;}
.source-folders .source-item {justify-content:flex-start;width:100%;gap:var(--space-2);font-family:var(--mono);font-size:var(--type-meta);}
.source-item svg {color:var(--muted);}
.source-item[aria-current] {color:var(--accent-strong);background:var(--rail-active);}
.source-root-row .source-item {flex:1;min-width:0;}
.source-folders bdi, .source-folders small {
  display:block; overflow:hidden; white-space:nowrap; text-overflow:ellipsis;
}
.source-folders small {color:var(--muted);font-size:var(--type-meta);}
.source-folders p {margin:0;padding:var(--space-1);line-height:var(--line-ui);font-size:var(--type-meta);overflow-wrap:anywhere;}
.source-folders [role=alert] {color:var(--danger);max-height:84px;overflow:auto;}
.source-remove button {display:inline-flex;color:var(--accent);}
</style>
