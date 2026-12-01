<script setup lang="ts">
import {
  computed,
  inject,
  nextTick,
  onBeforeUnmount,
  onMounted,
  reactive,
  ref,
  watch,
} from "vue";
import { WorkModeKey, type WorkMode } from "../composables/useWorkMode";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { resolveCodeFile } from "../lib/codeAnchors";
import type { TheoryLink, TheoryLinksView } from "../lib/types";
import SourcePanel from "../panels/SourcePanel.vue";
import TheoryPanel from "../panels/TheoryPanel.vue";

const workspace = inject(WorkspaceKey)!;
const bridge = inject(BridgeKey)!;
const workMode = inject(WorkModeKey)!;
const root = workspace.state.project?.root ?? "project";

const storage = {
  mode: `heron.workmode:${root}`,
  ratio: (mode: WorkMode) => `heron.split:${root}:${mode}`,
  collapse: (mode: WorkMode) => `heron.collapse:${root}:${mode}`,
};

function storedRatio(mode: WorkMode, fallback: number): number {
  const value = Number(window.localStorage.getItem(storage.ratio(mode)));
  return Number.isFinite(value) && value >= 0.1 && value <= 0.9
    ? value
    : fallback;
}

function storedCollapse(mode: WorkMode): "left" | "right" | null {
  const value = window.localStorage.getItem(storage.collapse(mode));
  return value === "left" || value === "right" ? value : null;
}

const ratios = reactive<Record<WorkMode, number>>({
  theory: storedRatio("theory", 0.55),
  code: storedRatio("code", 0.45),
});
const panes = ref<HTMLDivElement | null>(null);
const divider = ref<HTMLElement | null>(null);
const restoreButton = ref<HTMLButtonElement | null>(null);
const dragRatio = ref<number | null>(null);
let pointerId: number | null = null;
const minRatio = 0.1;
const maxRatio = 0.9;
const clamp = (value: number) => Math.min(maxRatio, Math.max(minRatio, value));
const collapsed = ref<Record<WorkMode, "left" | "right" | null>>({
  theory: storedCollapse("theory"),
  code: storedCollapse("code"),
});
const ratio = computed(() => ratios[workMode.mode.value]);
const collapsedSide = computed(() => collapsed.value[workMode.mode.value]);
const style = computed(() => {
  if (collapsedSide.value === "right") {
    return { gridTemplateColumns: "minmax(0, 1fr) 32px" };
  }
  if (collapsedSide.value === "left") {
    return { gridTemplateColumns: "32px minmax(0, 1fr)" };
  }
  const preview = clamp(dragRatio.value ?? ratio.value);
  return {
    gridTemplateColumns: `minmax(0, ${preview}fr) 7px minmax(0, ${1 - preview}fr)`,
  };
});

function persistLayout() {
  const mode = workMode.mode.value;
  window.localStorage.setItem(storage.ratio(mode), String(ratios[mode]));
  const side = collapsed.value[mode];
  if (side) {
    window.localStorage.setItem(storage.collapse(mode), side);
  } else {
    window.localStorage.removeItem(storage.collapse(mode));
  }
}

function restorePane() {
  collapsed.value[workMode.mode.value] = null;
  persistLayout();
  void nextTick(() => divider.value?.focus());
}

function resetRatio() {
  ratios[workMode.mode.value] = workMode.mode.value === "theory" ? 0.55 : 0.45;
  persistLayout();
}

function collapsePane(side: "left" | "right") {
  collapsed.value[workMode.mode.value] = side;
  persistLayout();
  void nextTick(() => restoreButton.value?.focus());
}

function nudge(delta: number) {
  ratios[workMode.mode.value] = clamp(ratio.value + delta * 0.03);
  persistLayout();
}

watch(
  () => workMode.mode.value,
  (mode) => {
    cancelDrag();
    window.localStorage.setItem(storage.mode, mode);
  },
);

function onDrag(event: PointerEvent) {
  if (event.pointerId !== pointerId || !panes.value) {
    return;
  }
  const rect = panes.value.getBoundingClientRect();
  if (rect.width > 0) {
    dragRatio.value = (event.clientX - rect.left) / rect.width;
  }
}

function startDrag(event: PointerEvent) {
  if (event.button !== 0 || pointerId !== null) {
    return;
  }
  pointerId = event.pointerId;
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
}

function cancelDrag() {
  pointerId = null;
  dragRatio.value = null;
}

function endDrag(event: PointerEvent) {
  if (event.pointerId !== pointerId) {
    return;
  }
  const next = dragRatio.value;
  cancelDrag();
  // Keep the handle mounted until pointer-up so the drag can reverse at an edge.
  if (next === null) {
    return;
  }
  if (next < minRatio || next > maxRatio) {
    collapsePane(next < minRatio ? "left" : "right");
  } else {
    ratios[workMode.mode.value] = next;
    persistLayout();
  }
}

const theoryPane = ref<HTMLElement | null>(null);
const linksView = ref<TheoryLinksView | null>(null);
const followLinks = computed(() => {
  const firstLinkByRegion = new Map<string, TheoryLink>();
  const file = linksView.value?.file;
  if (file) {
    const regionIds = new Set(
      file.regions
        .filter((region) => region.theory.path === workspace.state.theoryPath)
        .map((region) => region.id),
    );
    for (const link of file.links) {
      const id = link.regionId;
      if (id && !link.muted && regionIds.has(id) && !firstLinkByRegion.has(id)) {
        firstLinkByRegion.set(id, link);
      }
    }
  }
  return firstLinkByRegion;
});
const followPaused = ref(false);
const followTarget = ref<{ regionId: string; path: string; start: number } | null>(null);
let followFrame = 0;
let followGeneration = 0;
let linksGeneration = 0;

watch(() => workspace.state.project?.root, () => {
  linksGeneration++;
  linksView.value = null;
  void loadLinks();
}, { flush: "sync" });

watch([() => workspace.state.theoryPath, () => workspace.state.project?.root], () => {
  followGeneration++;
  followTarget.value = null;
});

watch(
  () => workspace.state.selectedPath,
  () => { followGeneration += 1; },
  { flush: "sync" },
);

watch([() => workspace.state.selectedPath, workMode.mode], ([path, mode]) => {
  if (mode !== "theory" || followTarget.value?.path !== path) {
    followTarget.value = null;
  }
});

async function loadLinks() {
  const load = bridge.loadTheoryLinks;
  if (!load) {
    return;
  }
  const request = ++linksGeneration;
  const root = workspace.state.project?.root;
  try {
    const view = await load();
    if (request === linksGeneration && root === workspace.state.project?.root) linksView.value = view;
  } catch {
    if (request === linksGeneration && root === workspace.state.project?.root) linksView.value = null;
  }
}

function onTheoryScroll() {
  if (workMode.mode.value !== "theory" || followPaused.value || followFrame) {
    return;
  }
  const generation = ++followGeneration;
  followFrame = window.requestAnimationFrame(async () => {
    followFrame = 0;
    if (followPaused.value || workMode.mode.value !== "theory") {
      return;
    }
    const pane = theoryPane.value;
    const links = followLinks.value;
    if (!pane || links.size === 0) {
      return;
    }
    const paneRect = pane.getBoundingClientRect();
    const bandTop = paneRect.top + paneRect.height * 0.2;
    const bandBottom = paneRect.top + paneRect.height * 0.6;
    for (const mark of pane.querySelectorAll<HTMLElement>(
      ".theory-region-mark[data-region-id]",
    )) {
      const id = mark.dataset.regionId;
      if (!id) {
        continue;
      }
      const link = links.get(id);
      if (!link) {
        continue;
      }
      const rect = mark.getBoundingClientRect();
      if (rect.bottom < bandTop || rect.top > bandBottom) {
        continue;
      }
      if (id !== followTarget.value?.regionId) {
        const result = await resolveCodeFile(link.code, bridge.readProjectFile, workspace.state.tree);
        if (generation !== followGeneration || followPaused.value || workMode.mode.value !== "theory") return;
        if (result.status !== "exact" && result.status !== "moved") continue;
        workspace.selectCode(link.code.path);
        followTarget.value = { regionId: id, path: link.code.path, start: result.start };
      }
      return;
    }
  });
}

function pauseFollowing() {
  followGeneration++;
  followPaused.value = true;
  followTarget.value = null;
}

function resumeFollowing() {
  followPaused.value = false;
}

onMounted(() => {
  const saved = window.localStorage.getItem(storage.mode);
  if (saved === "theory" || saved === "code") {
    workMode.set(saved);
  }
  void loadLinks();
  window.addEventListener("heron-links-changed", loadLinks);
  theoryPane.value?.addEventListener("scroll", onTheoryScroll, {
    capture: true,
    passive: true,
  });
});

onBeforeUnmount(() => {
  followGeneration++;
  linksGeneration++;
  window.removeEventListener("heron-links-changed", loadLinks);
  theoryPane.value?.removeEventListener("scroll", onTheoryScroll, true);
  window.cancelAnimationFrame(followFrame);
});

</script>

<template>
  <div class="unified-workspace">
    <div
      ref="panes"
      class="unified-panes"
      :class="{ 'is-dragging': dragRatio !== null }"
      :style="style"
    >
      <section
        id="unified-theory-pane"
        v-show="collapsedSide !== 'left'"
        ref="theoryPane"
        class="unified-pane"
        aria-label="理论文档"
      >
        <div v-if="followPaused && workMode.mode.value === 'theory'" class="follow-chip">
          <button
            type="button"
            title="继续让理论滚动带动代码定位"
            @click="resumeFollowing"
          >
            已暂停 · 恢复跟随
          </button>
        </div>
        <TheoryPanel />
      </section>
      <div v-if="collapsedSide" class="unified-collapsed">
        <button
          ref="restoreButton"
          type="button"
          :aria-label="`展开${collapsedSide === 'left' ? '理论' : '代码'}窗格`"
          :title="`展开${collapsedSide === 'left' ? '理论' : '代码'}窗格`"
          @click="restorePane"
        >
          <svg aria-hidden="true" width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.5">
            <path :d="collapsedSide === 'left' ? 'M4 2L8 6L4 10' : 'M8 2L4 6L8 10'" />
          </svg>
          <span class="unified-collapsed-label">{{
            collapsedSide === "left" ? "理论" : "代码"
          }}</span>
        </button>
      </div>
      <div
        v-else
        ref="divider"
        class="unified-divider"
        role="separator"
        aria-orientation="vertical"
        aria-label="理论文档窗格宽度"
        aria-controls="unified-theory-pane"
        :aria-valuenow="Math.round(clamp(dragRatio ?? ratio) * 100)"
        tabindex="0"
        @pointerdown="startDrag"
        @pointermove="onDrag"
        @pointerup="endDrag"
        @lostpointercapture="cancelDrag"
        @keydown.left.prevent="nudge(-1)"
        @keydown.right.prevent="nudge(1)"
        @keydown.home.prevent="collapsePane('left')"
        @keydown.end.prevent="collapsePane('right')"
        @keydown.enter.prevent="collapsePane('left')"
        @dblclick.prevent="resetRatio"
      />
      <section
        v-show="collapsedSide !== 'right'"
        class="unified-pane"
        aria-label="源代码"
        @wheel.passive="pauseFollowing"
        @pointerdown="pauseFollowing"
      >
        <SourcePanel embedded :reveal-target="followTarget" />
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
  position: relative;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.follow-chip {
  position: absolute;
  top: 6px;
  right: 10px;
  z-index: 20;
}

.follow-chip button {
  height: 24px;
  padding: 0 10px;
  border: 1px solid var(--line-strong);
  border-radius: 999px;
  background: var(--canvas);
  color: var(--muted);
  font-size: 11.5px;
  cursor: pointer;
  box-shadow: 0 2px 6px rgb(20 32 38 / 10%);
}

.follow-chip button:hover,
.follow-chip button:focus-visible {
  color: var(--accent);
  border-color: var(--accent-line);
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
  touch-action: none;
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

.unified-divider:focus-visible,
.unified-collapsed button:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: -2px;
}

.unified-divider:hover::after,
.unified-divider:focus-visible::after,
.unified-panes.is-dragging .unified-divider::after {
  background: var(--accent);
}

.unified-collapsed {
  display: flex;
  min-width: 32px;
  background: var(--canvas);
  border-left: 1px solid var(--line);
  border-right: 1px solid var(--line);
}

.unified-collapsed button {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 8px;
  align-items: center;
  justify-content: center;
  width: 100%;
  border: 0;
  background: transparent;
  color: var(--muted);
  cursor: pointer;
}

.unified-collapsed button:hover,
.unified-collapsed button:focus-visible {
  color: var(--accent);
}

.unified-collapsed-label {
  font-size: 11px;
  letter-spacing: 3px;
  writing-mode: vertical-rl;
}
</style>
