<script setup lang="ts">
import { computed, inject, ref } from "vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import { SourceActionsKey, PaperRepositoryKey, ProjectSearchKey } from "../composables/sourceActions";
import { NavigationKey } from "../composables/useNavigation";
import { isCodePath } from "../lib/codeRoots";
import { basename, fileBadge, isTheoryReadable } from "../lib/files";
import { editableText } from "../lib/projectText";
import ProjectCopies from "./ProjectCopies.vue";

const actions = inject(SourceActionsKey);
const repositories = inject(PaperRepositoryKey);
const find = inject(ProjectSearchKey);
const { state } = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const busy = ref(false);
const linkedPaper = computed(() => {
  const path = state.theoryPath;
  return path && /^papers\/paper-[0-9a-f]{16}\.pdf$/.test(path) ? path : undefined;
});
// A newly configured implementation root can be empty while reference
// sources already exist elsewhere in this project. List paths from the
// project tree only. Do not read any contents or change code roots.
const suggestions = computed(() => {
  const primary: string[] = [];
  const other: string[] = [];
  for (const { kind, path } of state.tree?.entries ?? []) {
    if (kind !== "file" || !editableText(path) || isTheoryReadable(path)) continue;
    if (path.split("/").some((part) => part.startsWith("."))) continue;
    if (isCodePath(path, state.project?.codeRoots)) primary.push(path);
    else if (!/^(papers|theory)\//i.test(path) && !/\.(json|ya?ml|txt|toml|cfg|ini|tex|bib|csv)$/i.test(path)) {
      other.push(path);
    }
  }
  const files = primary.length ? primary : other;
  const rows = files.slice(0, 8).map(path => ({
    path, name: basename(path), folder: path.slice(0, Math.max(0, path.lastIndexOf("/"))),
  }));
  return { rows, count: files.length, primary: !!primary.length };
});
async function copy(action:()=>Promise<void>) {
  if (busy.value) return;
  busy.value=true;
  try { await action(); } finally { busy.value=false; }
}
</script>

<template>
  <section class="start-source" aria-label="选择对照源码">
    <div v-if="actions">
      <h2>{{ suggestions.count ? "选择对照源码" : "添加第一份实现" }}</h2>
      <p v-if="!suggestions.count">从已有仓库开始，也可以自己写下第一段代码。</p>
      <template v-else>
        <button v-if="find" type="button" class="find-source" @click="find">
          <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="10" cy="10" r="6.5"/><path d="m15 15 5 5"/></svg>
          <span>搜索文件、函数或变量</span><kbd>Ctrl Shift F</kbd>
        </button>
        <div class="source-options">
          <h3>{{ suggestions.primary ? "源码目录" : "其他目录中的源码" }} <span>{{ suggestions.count }}</span></h3>
          <button class="file" v-for="file in suggestions.rows" :key="file.path" type="button"
            @click="navigation.openCode(file.path)" :title="file.path">
            <span class="language" aria-hidden="true">{{ fileBadge(file.path) }}</span>
            <bdi>{{ file.name }}</bdi>
            <small dir="rtl"><bdi>{{ file.folder || "项目根目录" }}</bdi></small>
          </button>
        </div>
      </template>
      <button v-if="linkedPaper && repositories" class="source-action" type="button" @click="repositories(linkedPaper)">
        <svg viewBox="0 0 24 24"><circle cx="10" cy="10" r="6.5"/><path d="m15 15 5 5"/></svg>
        查找论文的源码仓库
      </button>
      <button class="source-action" type="button" @click="actions.create">
        <svg viewBox="0 0 24 24"><path d="M5 3h10l4 4v14H5zM14 3v5h5m-7 3v6m-3-3h6"/></svg>
        新建源码文件
      </button>
      <button class="source-action" type="button" @click="actions.browse">
        <svg viewBox="0 0 24 24"><path d="M3 19V5h7l2 2h9v12zM3 10h18"/></svg>
        浏览项目文件
      </button>
      <ProjectCopies source-only @run="copy"/>
    </div>
    <p v-else>从左侧项目导航选择一个文件开始阅读。</p>
  </section>
</template>

<style scoped>
.start-source {
  flex:1; min-width:0; min-height:0; height:100%; overflow:auto; container-type:inline-size;
  padding:clamp(24px,8vh,88px) var(--space-5) var(--space-4);
  color:var(--body); background:var(--surface);
}
.start-source>div { max-width:520px; margin-inline:auto; }
h2 { color:var(--ink); font-size:var(--type-section); line-height:var(--line-section); margin:0; }
h3 { margin:0; padding:var(--space-2); font-size:var(--type-meta); font-weight:550; color:var(--muted); }
h3 span { margin-left:var(--space-1); font-weight:400; font-variant-numeric:tabular-nums; }
p { margin:var(--space-2) 0 var(--space-5); line-height:var(--line-ui); color:var(--muted); }
button {
  display:flex; align-items:center; gap:var(--space-2); width:100%; padding:var(--space-2);
  min-height:var(--control-default); text-align:start; border:0; font:inherit;
  border-radius:var(--radius-control); background:transparent; color:inherit; cursor:pointer;
}
button:hover { color:var(--pair-action); background:var(--accent-soft); }
button:focus-visible { outline:2px solid var(--accent); outline-offset:-2px; }
.find-source {
  margin-block:var(--space-4); color:var(--muted); background:var(--canvas);
  border:1px solid var(--line); padding-inline:var(--space-3);
}
kbd {
  margin-left:auto; font:inherit; font-size:var(--type-meta); padding-inline:var(--space-1); white-space:nowrap;
  border:1px solid var(--line); border-radius:var(--space-1); background:var(--surface);
}
.source-options { border-bottom:1px solid var(--line); padding-bottom:var(--space-3); margin-bottom:var(--space-2); }
.file { display:grid; grid-template-columns:24px minmax(0,1fr) minmax(0,38%); color:var(--ink); }
.file>bdi, .file small { white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
.file>bdi { font:var(--type-ui)/var(--line-ui) var(--mono); }
.file small { color:var(--muted); font-size:var(--type-meta); text-align:right; }
.language { color:var(--accent); font:600 var(--type-meta)/var(--line-ui) var(--mono); }
.source-action { color:var(--pair-action); }
svg { flex:none; width:16px; height:16px; stroke:currentColor; fill:none; stroke-width:1.6; stroke-linecap:round; stroke-linejoin:round; }
.start-source :deep(.copy-project) { border-top:1px solid var(--line); padding:var(--space-2); }
@container (max-width:400px) {
  .file { grid-template-columns:24px minmax(0,1fr); row-gap:0; }
  .file small { grid-column:2; text-align:left; }
  kbd { display:none; }
}
</style>
