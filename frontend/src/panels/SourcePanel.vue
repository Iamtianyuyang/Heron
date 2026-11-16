<script setup lang="ts">
import { computed, defineAsyncComponent, inject, ref } from "vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import { basename } from "../lib/files";
import TheoryPanel from "./TheoryPanel.vue";

const SourceEditor = defineAsyncComponent(
  () => import("../components/SourceEditor.vue"),
);

const workspace = inject(WorkspaceKey)!;
const split = ref(false);
const ratio = ref(0.56);
const dragging = ref(false);
const splitBody = ref<HTMLDivElement | null>(null);

const splitStyle = computed(() => ({
  gridTemplateColumns: `minmax(0, ${(ratio.value * 100).toFixed(2)}%) 5px minmax(0, 1fr)`,
}));

function retry() {
  if (workspace.state.selectedPath) {
    workspace.selectCode(workspace.state.selectedPath);
  }
}

function toggleSplit() {
  if (workspace.state.theoryPaths.length === 0) {
    return;
  }
  split.value = !split.value;
}

function startDrag(event: PointerEvent) {
  dragging.value = true;
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
}

function onDrag(event: PointerEvent) {
  if (!dragging.value || !splitBody.value) {
    return;
  }
  const rect = splitBody.value.getBoundingClientRect();
  ratio.value = Math.min(0.76, Math.max(0.32, (event.clientX - rect.left) / rect.width));
}

function endDrag() {
  dragging.value = false;
}

function nudge(delta: number) {
  ratio.value = Math.min(0.76, Math.max(0.32, ratio.value + delta));
}
</script>

<template>
  <div class="panel source-panel">
    <div v-if="workspace.state.openPaths.length" class="file-tabs" role="tablist" aria-label="打开的源码文件">
      <div
        v-for="path in workspace.state.openPaths"
        :key="path"
        class="file-tab"
        :class="{ 'is-active': path === workspace.state.selectedPath }"
      >
        <button
          class="file-tab-main"
          type="button"
          role="tab"
          :aria-selected="path === workspace.state.selectedPath"
          :title="path"
          @click="workspace.selectCode(path)"
        >
          {{ basename(path) }}
        </button>
        <button
          class="file-tab-close"
          type="button"
          :aria-label="`关闭 ${basename(path)}`"
          title="关闭"
          @click="workspace.closeCode(path)"
        >
          <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
            <path d="m6.5 6.5 11 11M17.5 6.5l-11 11" />
          </svg>
        </button>
      </div>
    </div>
    <div v-if="workspace.state.selectedPath" class="source-path-row">
      <span class="source-path-text" :title="workspace.state.selectedPath">
        {{ workspace.state.selectedPath }}
      </span>
      <button
        v-if="workspace.state.theoryPaths.length"
        class="split-toggle"
        :class="{ 'is-active': split }"
        type="button"
        :aria-pressed="split"
        title="与数学原理分栏阅读"
        @click="toggleSplit"
      >
        <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <rect x="4.5" y="5" width="15" height="14" rx="1.5" />
          <path d="M12 5v14" />
        </svg>
        分栏
      </button>
    </div>
    <div
      ref="splitBody"
      class="source-body"
      :class="{ 'is-split': split }"
      :style="split ? splitStyle : undefined"
    >
      <div class="source-code">
        <p v-if="!workspace.state.selectedPath" class="panel-empty-small">
          从左侧项目导航选择一个文件开始阅读。
        </p>
        <p v-else-if="workspace.state.fileLoading" class="panel-loading">
          正在读取 {{ basename(workspace.state.selectedPath) }}…
        </p>
        <div v-else-if="workspace.state.fileError" class="panel-error" role="alert">
          <p>{{ workspace.state.fileError }}</p>
          <button class="secondary-button" type="button" @click="retry">重新读取</button>
        </div>
        <Suspense v-else-if="workspace.state.file">
          <SourceEditor
            :key="workspace.state.file.path"
            :path="workspace.state.file.path"
            :content="workspace.state.file.content"
            @line="workspace.setActiveLine"
            @selection="workspace.setCodeSelection"
          />
          <template #fallback>
            <p class="panel-loading">正在加载代码视图…</p>
          </template>
        </Suspense>
      </div>
      <template v-if="split">
        <div
          class="split-handle"
          role="separator"
          aria-orientation="vertical"
          aria-label="调整源码与数学原理宽度"
          tabindex="0"
          @pointerdown="startDrag"
          @pointermove="onDrag"
          @pointerup="endDrag"
          @pointercancel="endDrag"
          @keydown.left.prevent="nudge(-0.04)"
          @keydown.right.prevent="nudge(0.04)"
        />
        <div class="split-theory">
          <TheoryPanel />
        </div>
      </template>
    </div>
  </div>
</template>
