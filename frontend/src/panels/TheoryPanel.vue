<script setup lang="ts">
import { defineAsyncComponent, inject } from "vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import { basename } from "../lib/files";

const MarkdownView = defineAsyncComponent(
  () => import("../components/MarkdownView.vue"),
);

const workspace = inject(WorkspaceKey)!;
</script>

<template>
  <div class="panel theory-panel">
    <div v-if="workspace.state.theoryPaths.length" class="file-tabs" role="tablist" aria-label="理论文档">
      <button
        v-for="path in workspace.state.theoryPaths"
        :key="path"
        class="file-tab-main is-standalone"
        :class="{ 'is-active': path === workspace.state.theoryPath }"
        type="button"
        role="tab"
        :aria-selected="path === workspace.state.theoryPath"
        :title="path"
        @click="workspace.selectTheory(path)"
      >
        {{ basename(path) }}
      </button>
    </div>
    <div class="theory-scroll">
      <p v-if="workspace.state.theoryPaths.length === 0" class="panel-empty-small">
        theory/ 中没有 Markdown 文档。
      </p>
      <p v-else-if="workspace.state.theoryLoading" class="panel-loading">正在读取理论文档…</p>
      <div v-else-if="workspace.state.theoryError" class="panel-error" role="alert">
        <p>{{ workspace.state.theoryError }}</p>
        <button
          class="secondary-button"
          type="button"
          @click="workspace.state.theoryPath && workspace.selectTheory(workspace.state.theoryPath)"
        >
          重新读取
        </button>
      </div>
      <Suspense v-else-if="workspace.state.theoryFile">
        <MarkdownView :source="workspace.state.theoryFile.content" />
        <template #fallback>
          <p class="panel-loading">正在排版数学原理…</p>
        </template>
      </Suspense>
    </div>
    <p class="panel-footnote">数学原理 · 理论到代码的关联尚未接入</p>
  </div>
</template>
