<script setup lang="ts">
import { computed, inject, nextTick, ref, watch } from "vue";
import { NavigationKey } from "../../composables/useNavigation";
import { WorkspaceKey } from "../../composables/useWorkspace";
import {
  codeSymbolKindLabel,
  filterSymbols,
  codeLanguageLabel,
} from "../../lib/codeSymbols";
import type { CodeSymbol } from "../../lib/codeSymbols";
import { useCodeOutline } from "../../composables/useCodeOutline";
import { basename } from "../../lib/files";

const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const state = workspace.state;
const filter = ref("");
const listEl = ref<HTMLElement | null>(null);

const { source, report, provider, error } = useCodeOutline();
const symbols = computed(() =>
  filterSymbols(report.value?.symbols ?? [], filter.value),
);
const languageLabel = computed(() =>
  source.value
    ? codeLanguageLabel(source.value.path, report.value?.language ?? "plain")
    : "通用",
);
const providerText = computed(() => {
  switch (provider.value) {
    case "memory": return "结构来自 codebase-memory-mcp";
    case "loading": return "正在用 codebase-memory-mcp 建立结构索引…";
    case "unavailable": return "本地解析 · 未找到 codebase-memory-mcp";
    case "error": return "本地解析 · codebase-memory-mcp 暂不可用";
    default: return "本地解析";
  }
});
const providerTitle = computed(() =>
  provider.value === "error" || provider.value === "unavailable"
    ? (error.value ?? providerText.value)
    : providerText.value,
);
const active = computed(() => {
  if (!report.value) return "";
  let best = "";
  let depth = -1;
  for (const symbol of report.value.symbols) {
    if (
      symbol.line <= state.activeLine &&
      state.activeLine <= symbol.endLine &&
      symbol.depth >= depth
    ) {
      best = symbol.id;
      depth = symbol.depth;
    }
  }
  return best;
});

function jump(line: number): void {
  if (!source.value) return;
  navigation.openCode(source.value.path, line);
}

async function revealActive(): Promise<void> {
  await nextTick();
  const list = listEl.value;
  const row = list?.querySelector<HTMLElement>('.outline-row[aria-current="location"]');
  if (!list || !row) return;
  const viewport = list.getBoundingClientRect();
  const bounds = row.getBoundingClientRect();
  if (bounds.top < viewport.top) list.scrollTop -= viewport.top - bounds.top;
  else if (bounds.bottom > viewport.bottom) list.scrollTop += bounds.bottom - viewport.bottom;
}

// Reopening a file briefly removes the list while the editor loads. Once it
// returns, keep the declaration at the editor's active line visible.
watch([active, source], () => void revealActive(), { flush: "post" });

function qualifiedName(symbol: CodeSymbol): string {
  return `${symbol.parent ? `${symbol.parent}.` : ""}${symbol.name}`;
}

function symbolTitle(symbol: CodeSymbol): string {
  return `${qualifiedName(symbol)} · ${codeSymbolKindLabel(symbol.kind)}\n${symbol.detail}\n第 ${symbol.line}–${symbol.endLine} 行`;
}

function symbolLabel(symbol: CodeSymbol): string {
  return `${codeSymbolKindLabel(symbol.kind)} ${qualifiedName(symbol)}，第 ${symbol.line} 行`;
}
</script>

<template>
  <section class="code-outline" aria-label="当前文件的代码结构">
    <header v-if="source">
      <div class="outline-file">
        <strong :title="source.path">{{ basename(source.path) }}</strong>
        <span>{{ languageLabel }} · {{ report?.symbols.length ?? 0 }} 个声明</span>
      </div>
      <p class="outline-source" :data-provider="provider" :title="providerTitle">{{ providerText }}</p>
      <input v-model="filter" type="search" placeholder="筛选类、函数、方法…"
        aria-label="筛选当前文件的代码结构" spellcheck="false" />
    </header>
    <div v-if="!source" class="outline-empty">
      <strong>打开一个源码文件</strong>
      <p>这里会列出它的类、函数、方法，以及各自所在的行号。</p>
    </div>
    <div v-else-if="report && report.symbols.length === 0" class="outline-empty">
      <strong>{{ provider !== "memory" && report.language === "plain" ? "这个文件类型暂不生成结构树" : "没有找到函数或类声明" }}</strong>
      <p v-if="provider !== 'memory' && report.language === 'plain'">
        <template v-if="provider === 'loading'">正在用 codebase-memory-mcp 建立结构索引；本地解析支持 Python、TypeScript / JavaScript、Rust 和 Go。</template>
        <template v-else-if="provider === 'unavailable' || provider === 'error'">codebase-memory-mcp 可解析 C / C++ / CUDA 等更多语言；安装或恢复后会自动使用。当前本地解析支持 Python、TypeScript / JavaScript、Rust 和 Go。</template>
        <template v-else>支持 Python、TypeScript / JavaScript、Rust 和 Go。文件仍可正常查看。</template>
      </p>
      <p v-else-if="provider === 'memory'">codebase-memory-mcp 已索引该文件，可能只有数据、类型别名或很短的脚本。</p>
      <p v-else>文件可能只有数据、类型别名或很短的脚本。</p>
    </div>
    <div v-else-if="symbols.length === 0" class="outline-empty">
      <strong>没有匹配“{{ filter.trim() }}”的声明</strong>
    </div>
    <div v-else ref="listEl" class="outline-list" role="list">
      <button v-for="symbol in symbols" :key="symbol.id" type="button" class="outline-row"
        :class="[`kind-${symbol.kind}`, { 'is-active': symbol.id === active }]"
        :style="{ paddingLeft: `${9 + symbol.depth * 14}px` }"
        :aria-current="symbol.id === active ? 'location' : undefined"
        :aria-label="symbolLabel(symbol)" :title="symbolTitle(symbol)"
        @click="jump(symbol.line)">
        <span class="outline-glyph" aria-hidden="true">{{
          symbol.kind === "class" || symbol.kind === "struct" || symbol.kind === "interface" || symbol.kind === "trait" ? "C"
          : symbol.kind === "enum" ? "E"
          : symbol.kind === "type" ? "T"
          : symbol.kind === "constant" || symbol.kind === "macro" ? "K"
          : symbol.kind === "variable" ? "V"
          : symbol.kind === "method" ? "M" : "ƒ"
        }}</span>
        <span class="outline-name">{{ symbol.name }}</span>
        <span class="outline-line">L{{ symbol.line }}</span>
      </button>
      <p v-if="report?.truncated" class="outline-note">文件声明超过 3000 个，仅列出前面的声明。</p>
    </div>
  </section>
</template>

<style scoped>
.code-outline { flex: 1; min-height: 0; min-width: 0; display: flex; flex-direction: column; background: var(--canvas); }
.code-outline header { flex: none; display: grid; gap: 7px; padding: 9px 10px 8px; border-bottom: 1px solid var(--line); }
.outline-file { display: flex; align-items: baseline; gap: 7px; min-width: 0; }
.outline-file strong { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--type-ui);
  font-weight: 600; color: var(--ink); }
.outline-file span { flex: none; margin-left: auto; color: var(--muted); font: var(--type-meta)/1.4 var(--mono); }
.outline-source { margin: 0; color: var(--muted); font: var(--type-meta)/1.4 var(--mono); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.outline-source[data-provider="memory"] { color: var(--accent-strong); }
.code-outline input { width: 100%; height: 28px; padding: 0 8px; border: 1px solid var(--line-strong); border-radius: 6px;
  outline: none; background: var(--shell); color: var(--body); font-size: var(--type-ui); }
.code-outline input:focus { border-color: var(--accent); background: var(--shell-strong); }
.outline-list { flex: 1; min-height: 0; overflow: auto; padding: 5px 6px 12px; overscroll-behavior: contain; }
.outline-row { width: 100%; min-height: 27px; display: flex; align-items: center; gap: 4px; padding: 3px 4px 3px 9px;
  border: 0; border-radius: 5px; background: transparent; color: var(--body); text-align: left; cursor: pointer; }
.outline-row:hover { background: var(--shell); color: var(--ink); }
.outline-row.is-active { background: var(--accent-soft); color: var(--ink); }
.outline-row:focus-visible { outline: 1.5px solid var(--accent); outline-offset: -1px; }
.outline-glyph { flex: none; width: 17px; height: 17px; display: grid; place-items: center; border-radius: 4px;
  background: color-mix(in srgb, var(--accent) 10%, transparent); color: var(--accent-strong);
  font: var(--type-meta)/1 var(--mono); font-weight: 650; font-style: normal; }
.kind-class .outline-glyph, .kind-struct .outline-glyph, .kind-interface .outline-glyph, .kind-trait .outline-glyph {
  background: color-mix(in srgb, #b57926 13%, transparent); color: #885715; }
.kind-method .outline-glyph { background: color-mix(in srgb, #168276 13%, transparent); color: #11675d; }
.kind-type .outline-glyph, .kind-enum .outline-glyph, .kind-constant .outline-glyph, .kind-variable .outline-glyph, .kind-macro .outline-glyph {
  background: color-mix(in srgb, #7b5bb0 12%, transparent); color: #6747a0; }
.outline-name { min-width: 0; flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  font: var(--type-meta)/1.5 var(--mono); font-weight: 560; }
.outline-line { flex: none; min-width: 24px; text-align: right; color: var(--muted); font: var(--type-meta)/1.5 var(--mono); }
.is-active .outline-line { color: var(--accent-strong); }
.outline-note { margin: 8px 9px 0; color: var(--muted); font: var(--type-meta)/1.6 var(--mono); }
.outline-empty { padding: 19px 13px; color: var(--muted); }
.outline-empty strong { display: block; margin-bottom: 5px; color: var(--body); font-size: var(--type-label); font-weight: 600; }
.outline-empty p { margin: 0; max-width: 260px; font-size: var(--type-meta); line-height: 1.7; }
</style>
