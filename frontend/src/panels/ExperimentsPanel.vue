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
  <div class="panel experiment-panel">
    <div class="experiment-bar">
      <div v-if="workspace.state.experimentPaths.length" class="experiment-tabs" role="tablist" aria-label="实验文件">
        <button
          v-for="path in workspace.state.experimentPaths"
          :key="path"
          class="file-tab-main is-standalone"
          :class="{ 'is-active': path === workspace.state.experimentPath }"
          type="button"
          role="tab"
          :aria-selected="path === workspace.state.experimentPath"
          :title="path"
          @click="workspace.selectExperiment(path)"
        >
          {{ basename(path) }}
        </button>
      </div>
      <span class="experiment-spacer" />
      <span class="experiment-gap">运行入口尚未接入 · 输出在底部抽屉</span>
    </div>
    <div class="experiment-body">
      <p v-if="workspace.state.experimentPaths.length === 0" class="panel-empty-small">
        experiments/ 中没有可读取的实验文件。
      </p>
      <p v-else-if="workspace.state.experimentLoading" class="panel-loading">正在读取实验文件…</p>
      <div v-else-if="workspace.state.experimentError" class="panel-error" role="alert">
        <p>{{ workspace.state.experimentError }}</p>
        <button
          class="secondary-button"
          type="button"
          @click="
            workspace.state.experimentPath &&
              workspace.selectExperiment(workspace.state.experimentPath)
          "
        >
          重新读取
        </button>
      </div>
      <Suspense v-else-if="workspace.state.experimentFile && workspace.state.experimentPath?.toLowerCase().endsWith('.md')">
        <MarkdownView :source="workspace.state.experimentFile.content" />
        <template #fallback>
          <p class="panel-loading">正在读取实验说明…</p>
        </template>
      </Suspense>
      <pre v-else-if="workspace.state.experimentFile" class="experiment-code">{{
        workspace.state.experimentFile.content
      }}</pre>
    </div>
  </div>
</template>
