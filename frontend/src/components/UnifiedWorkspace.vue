<script setup lang="ts">
import { computed, inject, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { WorkModeKey, type WorkMode } from "../composables/useWorkMode";
import { WorkspaceKey } from "../composables/useWorkspace";
import SourcePanel from "../panels/SourcePanel.vue";
import TheoryPanel from "../panels/TheoryPanel.vue";

const workspace = inject(WorkspaceKey)!;
const workMode = inject(WorkModeKey)!;
const root = workspace.state.project?.root ?? "project";

const storage = {
  mode: `heron.workmode:${root}`,
  ratio: (mode: WorkMode) => `heron.split:${root}:${mode}`,
};

function storedRatio(mode: WorkMode, fallback: number): number {
  const value = Number(window.localStorage.getItem(storage.ratio(mode)));
  return Number.isFinite(value) && value >= 0.16 && value <= 0.84
    ? value
    : fallback;
}

const ratios: Record<WorkMode, number> = {
  theory: storedRatio("theory", 0.64),
  code: storedRatio("code", 0.36),
};
const panes = ref<HTMLDivElement | null>(null);
const dragging = ref(false);
const ratio = computed(() => ratios[workMode.mode.value]);
const style = computed(() => ({
  gridTemplateColumns: `minmax(0, ${ratio.value}fr) 7px minmax(0, ${1 - ratio.value}fr)`,
}));

watch(
  () => workMode.mode.value,
  (mode) => {
    window.localStorage.setItem(storage.mode, mode);
  },
);

watch(ratio, (value) => {
  window.localStorage.setItem(storage.ratio(workMode.mode.value), String(value));
});

function onDrag(event: PointerEvent) {
  if (!dragging.value || !panes.value) {
    return;
  }
  const rect = panes.value.getBoundingClientRect();
  if (rect.width <= 0) {
    return;
  }
  const next = (event.clientX - rect.left) / rect.width;
  ratios[workMode.mode.value] = Math.min(0.84, Math.max(0.16, next));
}

function startDrag(event: PointerEvent) {
  dragging.value = true;
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
}

function endDrag() {
  dragging.value = false;
  window.localStorage.setItem(
    storage.ratio(workMode.mode.value),
    String(ratios[workMode.mode.value]),
  );
}

onMounted(() => {
  const saved = window.localStorage.getItem(storage.mode);
  if (saved === "theory" || saved === "code") {
    workMode.set(saved);
  }
});

onBeforeUnmount(() => {
  dragging.value = false;
});
</script>

<template>
  <div class="unified-workspace">
    <div
      ref="panes"
      class="unified-panes"
      :class="{ 'is-dragging': dragging }"
      :style="style"
    >
      <section class="unified-pane" aria-label="理论文档">
        <TheoryPanel />
      </section>
      <div
        class="unified-divider"
        role="separator"
        aria-orientation="vertical"
        aria-label="调整理论与代码宽度"
        tabindex="0"
        @pointerdown="startDrag"
        @pointermove="onDrag"
        @pointerup="endDrag"
        @pointercancel="endDrag"
      />
      <section class="unified-pane" aria-label="源代码">
        <SourcePanel embedded />
      </section>
    </div>
  </div>
</template>

<style scoped>
.unified-workspace {
  height: 100%;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.unified-panes {
  flex: 1;
  min-height: 0;
  display: grid;
  overflow: hidden;
}

.unified-pane {
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.unified-pane > :deep(.panel) {
  flex: 1;
  min-height: 0;
  border: 0;
  border-radius: 0;
}

.unified-divider {
  min-width: 7px;
  cursor: col-resize;
  background: var(--canvas);
  border-left: 1px solid var(--line);
  border-right: 1px solid var(--line);
  position: relative;
}

.unified-divider::after {
  content: "";
  position: absolute;
  left: 3px;
  top: 42%;
  width: 1px;
  height: 16%;
  background: var(--line-strong);
}

.unified-divider:hover::after,
.unified-panes.is-dragging .unified-divider::after {
  background: var(--accent);
}
</style>
