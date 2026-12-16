<script setup lang="ts">
import { computed, nextTick, ref } from "vue";
import GitWorktree from "./GitWorktree.vue";
import FirstWire from "./FirstWire.vue";
import logo from "../../../assets/brand/icons/logo-128.png";
import type { RecentProject } from "../lib/types";
import WindowControls from "./WindowControls.vue";
import { recentOpenedLabel } from "../lib/recentTimes";
import { readPdfPosition, readTheoryPath } from "../lib/theorySession";
import { basename } from "../lib/files";

const props = defineProps<{
  available: boolean;
  busy: boolean;
  error: string | null;
  recent: RecentProject[];
  recentLoading: boolean;
}>();

const emit = defineEmits<{
  open: [];
  import: [];
  create: [name: string];
  "open-recent": [root: string];
  "open-example": [];
  "open-papers": [];
}>();

const recentRows = computed(() => props.recent.map(item => {
  const path = item.available ? readTheoryPath(item.root) : null;
  const page = path?.toLowerCase().endsWith(".pdf") ? readPdfPosition(item.root + "::" + path)?.page : undefined;
  return { ...item, resume: path ? basename(path) + (page ? " · 第 " + page + " 页" : "") : "" };
}));

const creating = ref(false);
const checkout = ref<InstanceType<typeof GitWorktree>>();
const yamlAnchorError = /YAML anchors and aliases are not supported \(found \`([&*])\` at line (\d+), column (\d+)\)/;

const displayedError = computed(() => {
  if (!props.error) return null;
  const match = yamlAnchorError.exec(props.error);
  if (!match) return props.error;
  const file = props.error.split(":")[0];
  return `项目文件 ${file} 使用了不支持的 YAML 锚点/别名（${match[1]}），位置为第 ${match[2]} 行第 ${match[3]} 列。请展开锚点/别名，改用普通 YAML 后重试。`;
});
const projectName = ref("");

function submitCreate() {
  const name = projectName.value.trim();
  if (name) {
    emit("create", name);
  }
}

const nameField = ref<HTMLInputElement>();
const createButton = ref<HTMLButtonElement>();

function startCreate() {
  checkout.value?.dismiss();
  creating.value = true;
  void nextTick(() => nameField.value?.focus());
}
function cancelCreate() {
  creating.value = false;
  createButton.value?.focus();
}

function startImport() {
  emit("import");
}
</script>

<template>
  <main class="start-screen">
    <div class="window-drag-strip" data-tauri-drag-region />
    <WindowControls class="start-window-controls" />
    <aside class="start-sidebar" aria-label="项目操作">
      <div class="start-anchor">
        <img :src="logo" width="52" height="52" alt="" />
        <span class="start-wordmark">Heron</span>
        <span class="start-tagline">本地科研工作区</span>
      </div>

      <button class="start-open-field" type="button" :disabled="busy || !available" @click="emit('open')">
        <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M2 5a1.5 1.5 0 0 1 1.5-1.5H8l2 2h6.5A1.5 1.5 0 0 1 18 7v8a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 2 15zM2 8h16"/></svg>
        <span>打开项目文件夹</span>
      </button>
      <button ref="createButton" class="start-aux-link" type="button" :disabled="busy || !available"
        :aria-expanded="creating" @click="startCreate">
        <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M10 3v14M3 10h14"/></svg>
        新建项目
      </button>
      <button class="start-aux-link" type="button" :disabled="busy || !available" @click="startImport">
        <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M10 2v11m-4-4 4 4 4-4M3 12v4q0 1 1 1h12q1 0 1-1v-4"/></svg>
        导入现有文件夹
      </button>
      <button v-if="checkout?.enabled" class="start-aux-link" type="button" :disabled="busy || !available || checkout.working"
              :aria-expanded="checkout.expanded" @click="creating = false; checkout.choose()">
        <svg viewBox="0 0 20 20" aria-hidden="true"><circle cx="5" cy="4" r="2"/><circle cx="5" cy="16" r="2"/><circle cx="15" cy="5" r="2"/><path d="M5 6v8m10-7c0 5-10 1-10 7"/></svg>
        从 Git 提交开始
      </button>
      <button class="start-aux-link" type="button" :disabled="busy || !available" @click="emit('open-papers')">
        <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M3 3v14m4-14v14m4-13 5 12M2 17h16"/></svg>
        论文库
      </button>
      <div class="start-note">
        <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M4 3.5h12v13H4zm3 4h6m-6 3h5M7 13h3"/></svg>
        <span>研究记录保存在本机</span>
      </div>
    </aside>

    <section class="start-recent" aria-labelledby="recent-title">
      <GitWorktree ref="checkout" external />
      <form v-if="creating" class="start-create" @keydown.esc="!$event.isComposing && cancelCreate()" @submit.prevent="submitCreate">
        <label class="start-create-field">
          <span>项目名称</span>
          <input
            ref="nameField"
            v-model.trim="projectName"
            maxlength="80"
            placeholder="例如：flash-attention-paper"
            :disabled="busy"
          />
        </label>
        <p class="start-create-hint">
          选择项目位置。源码放在 code/，论文放在 papers/，笔记放在 theory/。
        </p>
        <div class="start-create-actions">
          <button class="primary-button" type="submit" :disabled="busy || !projectName.trim()">
            选择位置并创建
          </button>
          <button class="secondary-button" type="button" @click="cancelCreate">取消</button>
        </div>
      </form>

      <div class="start-recent-head">
        <h1 id="recent-title">最近项目</h1>
        <span v-if="recent.length" class="start-recent-count">{{ recent.length }}</span>
      </div>
      <div v-if="error" class="start-error" role="alert">
        <strong class="start-error-title">无法打开项目</strong>
        <span class="start-error-body">{{ displayedError }}</span>
      </div>
      <p v-if="recentLoading" class="start-recent-empty">正在读取最近项目…</p>
      <div v-else-if="recent.length === 0" class="start-recent-empty">
        <p>还没有最近项目。</p>
        <p class="start-recent-hint">打开包含论文和源码的项目，或从下方的 FlashAttention 示例开始。</p>
      </div>
      <div v-else class="start-recent-list">
        <button
          v-for="item in recentRows"
          :key="item.root"
          class="recent-row"
          type="button"
          :disabled="busy || !item.available"
          @click="$emit('open-recent', item.root)"
        >
          <svg class="recent-icon" viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" aria-hidden="true">
            <path d="M3 6a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM3 10h18"/>
          </svg>
          <span class="recent-copy">
            <span class="recent-name">{{ item.name }}</span>
            <span class="recent-path" dir="rtl" :title="item.root"><bdi>{{ item.root }}</bdi></span>
            <span v-if="item.resume" class="resume-file">继续阅读 · {{ item.resume }}</span>
          </span>
          <span class="recent-time" :class="{ 'is-missing': !item.available }">
            {{ item.available ? recentOpenedLabel(item.root) : "不可用" }}
          </span>
          <svg class="recent-arrow" viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M5 12h13M13 7l5 5-5 5" />
          </svg>
        </button>
      </div>

      <FirstWire>
        <button class="start-example" type="button" :disabled="busy || !available" @click="emit('open-example')">
          打开 FlashAttention 论文与源码示例
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M4 12h16m-6-6 6 6-6 6" />
          </svg>
        </button>
      </FirstWire>
    </section>
  </main>
</template>

<style scoped>
.start-screen {
  display:grid; grid-template-columns:clamp(248px, 19vw, 308px) minmax(0,1fr);
  align-content:stretch; align-items:stretch; padding:0; background:var(--surface);
  grid-template-rows:minmax(0,1fr); overflow:hidden;
}
.window-drag-strip {
  position: absolute; top: 0; left: 0; right: 0; height: 30px; z-index: 70;
}
.start-window-controls {
  position: absolute; top: 0; right: 0; z-index: 75;
  --window-control-height: 32px;
  --window-control-width: 42px;
  color: var(--rail-meta);
}
.start-window-controls :deep(.window-control:hover) { background: var(--rail-hover); color: var(--rail-text); }
.start-window-controls :deep(.window-control.is-close:hover) { background: #e81123; color: #fff; }
.start-sidebar {
  display:flex; flex-direction:column; gap:var(--space-1); overflow:auto;
  padding:clamp(36px, 7vh, 80px) clamp(20px, 2vw, 32px) var(--space-8);
  border-right:1px solid var(--line);
}
.start-anchor {
  display: grid; grid-template-columns: auto 1fr; gap: 0 var(--space-4);
  width: auto; align-items: center; margin-bottom: var(--space-8); margin-left:var(--space-2);
}
.start-anchor img { grid-row: span 2; background: var(--surface); padding: var(--space-1); border-radius: var(--radius-sheet); }
.start-wordmark { font-size: var(--type-brand); letter-spacing: -1.2px; line-height: var(--line-brand); }
.start-tagline { font-size: var(--type-ui); line-height: var(--line-ui); }
.start-open-field, .start-aux-link {
  flex: none; display: flex; align-items: center; width: 100%; height: 44px; padding: 0 var(--space-4);
  gap: var(--space-3); font-size: var(--type-label); font-weight: 500; color: var(--body);
  background: transparent; border: 0; border-radius: var(--radius-group);
}
.start-sidebar svg { width: 18px; height: 18px; stroke: currentColor; stroke-width: 1.5; fill: none; stroke-linecap: round; stroke-linejoin: round; }
.start-open-field { color: var(--ink); background: var(--accent-soft); }
.start-open-field svg { color: var(--accent); }
.start-sidebar button:hover:enabled { color: var(--ink); background: var(--shell-strong); }
.start-screen button:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
.start-sidebar .start-note {
  display:flex; align-items:center; gap:var(--space-2); margin:auto 0 0; padding:var(--space-6) var(--space-2) 0;
  font-size:var(--type-meta); line-height:var(--line-ui); color:var(--muted);
}
.start-sidebar > button {
  transition: transform var(--duration-tap) var(--ease-settle),
    background-color var(--duration-select) ease, color var(--duration-select) ease;
}
.start-sidebar > button:active:not(:disabled) { background: var(--shell-strong); }
@media (prefers-reduced-motion: no-preference) {
  .start-anchor,
  .start-sidebar > button,
  .start-recent-head,
  .start-recent-list .recent-row,
  .start-example {
    animation: start-rise var(--duration-confirm) var(--ease-settle) backwards;
  }
  .start-sidebar > button:nth-of-type(1) { animation-delay: 25ms; }
  .start-sidebar > button:nth-of-type(2) { animation-delay: 45ms; }
  .start-sidebar > button:nth-of-type(3) { animation-delay: 65ms; }
  .start-sidebar > button:nth-of-type(4) { animation-delay: 85ms; }
  .start-recent-head { animation-delay: 35ms; }
  .start-recent-list .recent-row { animation-delay: 60ms; }
  .start-recent-list .recent-row:nth-child(2) { animation-delay: 90ms; }
  .start-recent-list .recent-row:nth-child(3) { animation-delay: 120ms; }
  .start-example { animation-delay: 100ms; }
}
@keyframes start-rise {
  from { opacity: 0; transform: translateY(4px); }
  to { opacity: 1; transform: none; }
}
@media (prefers-reduced-motion: reduce) {
  .start-anchor,
  .start-sidebar > button,
  .start-recent-head,
  .start-recent-list .recent-row,
  .start-example { animation: none; }
}
.start-anchor img {box-shadow:0 0 0 1px var(--line),var(--elevation-low);}
.start-sidebar .start-open-field {background:var(--accent);color:var(--surface);margin-bottom:var(--space-2);}
.start-sidebar .start-open-field svg {color:inherit;}
.start-sidebar .start-open-field:hover:enabled {color:var(--surface);background:var(--accent-strong);}
.start-recent {
  align-self:stretch; min-width:0; width:100%; margin:0;
  padding:clamp(44px,8vh,96px) max(4vw, (100% - 928px) / 2) var(--space-8);
  overflow:auto; scrollbar-gutter:stable;
}
.start-create { max-width: none; margin: 0 0 var(--space-8); padding: var(--space-5); gap: var(--space-3); }
.start-create-field { font-size: var(--type-label); color: var(--ink); }
.start-create-field input { height: var(--bar-pane); background: var(--surface); }
.start-recent-head {gap:var(--space-3); justify-content:flex-start; align-items:baseline; padding-bottom:var(--space-3);}
.start-recent-head h1 {font-family:inherit; font-size:var(--type-title); line-height:var(--line-title); font-weight:600; color:var(--ink); letter-spacing:-.02em;}
.start-recent-count {font-size:var(--type-label); color:var(--muted);font-variant-numeric:tabular-nums;}
.start-recent-list {margin:0; padding-top:var(--space-1);}
.recent-row {height:auto; gap:var(--space-4); padding:var(--space-4) var(--space-3); border-radius:var(--radius-group);}
.recent-icon {color:var(--accent);padding:var(--space-2);height:36px;width:36px;background:var(--accent-soft);border-radius:var(--radius-group);}
.recent-time:not(.is-missing) {color:var(--muted);}
.recent-copy { gap: var(--space-1); }
.recent-name { font-size: var(--type-prose); line-height: var(--line-section); font-weight: 600; }
.recent-path { text-align: left; font-size: var(--type-meta); line-height: var(--line-meta); }
.resume-file { font-size: var(--type-ui); color: var(--accent-strong); text-overflow: ellipsis; overflow: hidden; white-space: nowrap; }
.start-example {
  display:inline-flex; flex:none; width:auto; margin:0; gap:var(--space-2); font-size:var(--type-label);
  align-items:center; padding:0 var(--space-3); height:var(--bar-pane); border-radius:var(--radius-control);
  color:var(--accent-strong); font-weight:500; border:1px solid var(--accent-line); background:var(--accent-soft);
}
.start-example:hover:enabled {background:var(--accent); border-color:var(--accent); color:var(--surface);}
@media(max-height:740px) {
  .start-sidebar,.start-recent {padding-top:var(--space-8);padding-bottom:var(--space-5);}
  .start-anchor {margin-bottom:var(--space-5);}
}
@media(max-width:850px) {
  .start-screen {grid-template-columns:224px minmax(0,1fr);}
  .start-recent {padding-inline:var(--space-5);}
}
.start-error {
  display: grid;
  gap: 3px;
  padding: 8px 10px;
  border: 1px solid var(--danger, #c0392b);
  border-radius: var(--radius-control);
  background: var(--danger-soft, rgba(192, 57, 43, 0.08));
  color: var(--ink);
}
.start-error-title { font-size: var(--type-meta); }
.start-error-body { font-size: var(--type-meta); line-height: 1.5; overflow-wrap: anywhere; }
</style>
