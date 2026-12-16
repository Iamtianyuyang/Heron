<script setup lang="ts">
import type { BlockTool } from "../lib/blockMap";

defineProps<{ tool: BlockTool; canUndo: boolean; canRedo: boolean; busy: boolean }>();
defineEmits<{ mode: [tool: BlockTool]; history: [direction: "undo" | "redo"] }>();
const tools = [
  { mode: "read", title: "阅读", details: "移入块内查看关联和操作，拖「移动」挪动整块 · Esc",
    path: "M4 2.5 17.5 11l-6.4 1.1L8 18Z" },
  { mode: "draw", title: "框选", details: "拖动框选，点已有块后拖边角调整 · Shift 选整行代码",
    path: "M3 7V3h4m6 0h4v4m0 6v4h-4m-6 0H3v-4M3 10h.1M17 10h.1M10 3h.1M10 17h.1" },
  { mode: "wire", title: "连线", details: "拖圆点连到另一块，拖已有线改接，点击选择",
    path: "M6 14c6 0 2-8 8-8M2 14a2 2 0 1 1 4 0 2 2 0 1 1-4 0M14 6a2 2 0 1 1 4 0 2 2 0 1 1-4 0" },
] as const;
</script>

<template>
  <div class="block-tools" role="group" aria-label="块与连线">
    <div class="block-modes">
      <button v-for="item in tools" :key="item.mode" type="button"
        :data-tool="item.mode" :aria-pressed="tool === item.mode" :aria-label="item.title"
        :title="item.details" @click="$emit('mode', tool === item.mode ? 'read' : item.mode)">
        <svg width="16" height="16" viewBox="0 0 20 20" aria-hidden="true">
          <path :d="item.path"/>
        </svg>
        <span>{{ item.title }}</span>
      </button>
    </div>
    <i aria-hidden="true"></i>
    <button type="button" title="撤销上一次标注修改" aria-label="撤销标注" :disabled="!canUndo || busy" @click="$emit('history', 'undo')">
      <svg width="16" height="16" viewBox="0 0 20 20" aria-hidden="true"><path d="M7.5 4 3 8l4.5 4M3.5 8h9a4 4 0 0 1 0 8h-2"/></svg>
    </button>
    <button type="button" title="重做上一次标注修改" aria-label="重做标注" :disabled="!canRedo || busy" @click="$emit('history', 'redo')">
      <svg width="16" height="16" viewBox="0 0 20 20" aria-hidden="true"><path d="m12.5 4 4.5 4-4.5 4M16.5 8h-9a4 4 0 0 0 0 8h2"/></svg>
    </button>
    <i aria-hidden="true"></i>
  </div>
</template>

<style scoped>
.block-tools, button { display: inline-flex; align-items: center; flex: none; }
.block-tools {gap:2px; padding-left:var(--space-3);}
.block-modes {
  display:flex; align-items:center; gap:2px; padding:2px;
  background:var(--shell); border-radius:var(--radius-group);
}
.block-modes button {height:var(--control-dense); min-width:var(--control-dense);}
.block-modes [aria-pressed="true"], .block-modes [aria-pressed="true"]:hover:enabled {
  background:var(--accent); color:var(--surface); box-shadow:var(--elevation-low);
}
.block-modes [aria-pressed="true"][data-tool="read"], .block-modes [aria-pressed="true"][data-tool="read"]:hover:enabled {
  background:var(--surface); color:var(--pair-ink);
}
.block-modes [aria-pressed=true]:focus-visible {outline-offset:1px;}
@media (max-width:1300px) {
  .block-modes button[data-tool=read] {padding:0;}
  [data-tool=read] span {display:none;}
}
@media (prefers-reduced-motion:no-preference) {
  button:enabled:active svg {transform:scale(.93);}
  button svg {transition:transform var(--duration-tap) var(--ease-settle);}
}
button {
  gap: var(--space-1);
  justify-content: center;
  height: var(--control-default);
  min-width: var(--control-default);
  padding: 0 var(--space-2);
  border: 0;
  border-radius: var(--radius-control);
  font-size: var(--type-ui);
  font-weight: 500;
  color: var(--pair-muted);
  background: transparent;
  cursor: pointer;
}
button:has(svg:only-child) { padding: 0; }
button:not(:disabled):hover { background: var(--shell-strong); color: var(--pair-ink); }
button[data-tool="read"] svg {stroke-width:1.7;}
button:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
button:disabled { opacity: .36; cursor: default; }
svg { fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; stroke-linejoin: round; }
i { height: 16px; border-left: 1px solid var(--pair-rule); margin-inline: var(--space-1); }
@media (max-width: 1000px) {
  .block-tools { gap: 0; padding-left: var(--space-1); }
  button { padding: 0 var(--space-1); }
}
@media (max-width: 720px) {
  button span { display: none; }
}
</style>
