<script setup lang="ts">
import { defineAsyncComponent, inject, onBeforeUnmount, onMounted, provide, ref, watch } from "vue";
import {
  DockviewVue,
  themeLight,
  type DockviewApi,
  type DockviewReadyEvent,
} from "dockview-vue";
import "dockview-vue/dist/styles/dockview.css";
import { readWorkspaceLayout, workspaceLayoutKeys, clearWorkspaceLayout } from "../lib/workspaceLayoutStorage";
import { READING_SPLIT_MIN_WIDTH, normalizedAgentWidth } from "../lib/readingLayout";
import { BridgeKey } from "../lib/bridge";
import { WorkspaceKey } from "../composables/useWorkspace";
import { NavigationKey } from "../composables/useNavigation";
import {
  AgentSessionKey,
  useAgentSession,
} from "../composables/useAgentSession";
import {
  AlgorithmIndexKey,
  useAlgorithmIndex,
} from "../features/algorithms/useAlgorithmIndex";
import ResourcesPanel from "../panels/ResourcesPanel.vue";
import ModulesPanel from "../panels/ModulesPanel.vue";
import CenterWorkspace from "./CenterWorkspace.vue";
import AgentPanel from "./AgentPanel.vue";

const AgentSettingsDialog = defineAsyncComponent(
  () => import("./AgentSettingsDialog.vue"),
);

const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey, null);
const bridge = inject(BridgeKey)!;
const agent = useAgentSession(bridge, workspace);
provide(AgentSessionKey, agent);
const algorithmIndex = useAlgorithmIndex(workspace, bridge);
provide(AlgorithmIndexKey, algorithmIndex);

const requiredPanels = ["center"] as const;
const autoClosed = { left: false, agent: false };
const sideWidths = { left: 220, agent: 320 };
// An explicit navigation open wins over automatic reading-budget hiding.
let navigationPinned = false;

let dockApi: DockviewApi | null = null;
let layoutSubscription: { dispose: () => void } | null = null;
let saveTimer: number | undefined;
let readingFrame = 0;
let sashPointer: number | undefined;
// True from sash pointerdown until the release is handled.
let sashInFlight = false;
let sashLastX: number | undefined;
// Preference value the hidden-navigation correction was last applied for.
let agentCorrectionFor = Number.NaN;
let centerObserver: ResizeObserver | undefined;
const widthTimers = new Map<string, number>();
const viewportWidth = ref(window.innerWidth);

// A project switch changes workspace state before this view unmounts.
const layoutKeys = workspaceLayoutKeys(workspace.state.project?.root ?? "project");

function storageKey(): string {
  return layoutKeys.layout;
}

function rememberVisibleWidths() {
  if (!dockApi || widthTimers.size || sashInFlight) return;
  const left = navigationGroup()?.api;
  const leftWidth = left?.isVisible ? left.width : 0;
  if (window.innerWidth >= 1280 && leftWidth) sideWidths.left = leftWidth;
  // The Agent width is deliberately not learned here: Dockview redistributes
  // group sizes on window resize and restores its own grid widths on reload,
  // and copying either into the preference overwrites the user's sash choice
  // (380 became 420 after a reload). The preference changes only when a sash
  // drag settles (onDockPointerEnd) or the layout is reset.
}

function saveLayout() {
  if (!dockApi) {
    return;
  }
  try {
    rememberVisibleWidths();
    window.localStorage.setItem(layoutKeys.responsive, JSON.stringify({ autoClosed, sideWidths, navigationPinned, viewportWidth: window.innerWidth }));
    window.localStorage.setItem(storageKey(), JSON.stringify(dockApi.toJSON()));
  } catch {
    // A layout that cannot be persisted still works for this session.
  }
}

function scheduleSave() {
  rememberVisibleWidths();
  window.clearTimeout(saveTimer);
  saveTimer = window.setTimeout(saveLayout, 250);
}

function setInitialWidth(panel: string, width: number) {
  window.clearTimeout(widthTimers.get(panel));
  widthTimers.set(panel, window.setTimeout(() => {
    dockApi?.getPanel(panel)?.api.setSize({ width });
    widthTimers.delete(panel);
    scheduleReadingNavigation();
  }, 80));
}

function applyConstraints() {
  dockApi
    ?.getPanel("center")
    ?.api.setConstraints({ minimumWidth: 420 });
  dockApi
    ?.getPanel("resources")
    ?.api.setConstraints({ minimumWidth: 220, maximumWidth: 240 });
  dockApi
    ?.getPanel("agent")
    ?.api.setConstraints({ minimumWidth: 320, maximumWidth: 420 });
}

function navigationGroup() {
  return (dockApi?.getPanel("resources") ?? dockApi?.getPanel("modules"))?.api.group;
}

function openLeft() {
  if (!dockApi) return;
  const group = navigationGroup();
  if (group) {
    if (!group.api.isVisible) group.api.setVisible(true);
    return;
  }
  dockApi.addPanel({
    id: "resources",
    component: "resources",
    title: "项目资源",
    position: { referencePanel: "center", direction: "left" },
    initialWidth: sideWidths.left,
    minimumWidth: 220,
    maximumWidth: 240,
  });
  dockApi.addPanel({
    id: "modules",
    component: "modules",
    title: "算法模块",
    position: { referencePanel: "resources", direction: "within" },
  });
  dockApi.getPanel("resources")?.api.setActive();
  applyConstraints();
  setInitialWidth("resources", sideWidths.left);
}

function closeLeft() {
  dockApi?.getPanel("modules")?.api.close();
  dockApi?.getPanel("resources")?.api.close();
}

function hasAgent() {
  return Boolean(dockApi?.getPanel("agent"));
}

/// The Agent width actually applied: the user's sash preference capped by the
/// current window share, never below the dock's own minimum. The preference
/// itself is kept so widening the window restores it.
function effectiveAgentWidth(): number {
  const cap = normalizedAgentWidth(sideWidths.agent, viewportWidth.value);
  return Math.max(320, Math.min(sideWidths.agent, cap || sideWidths.agent));
}

function openAgent() {
  if (!dockApi || hasAgent()) {
    return;
  }
  dockApi.addPanel({
    id: "agent",
    component: "agent",
    title: "Coding Agent",
    position: { referencePanel: "center", direction: "right" },
    initialWidth: effectiveAgentWidth(),
    minimumWidth: 320,
    maximumWidth: 420,
  });
  applyConstraints();
  setInitialWidth("agent", effectiveAgentWidth());
}

function closeAgent() {
  dockApi?.getPanel("agent")?.api.close();
}

function toggleNav() {
  autoClosed.left = false;
  if (navigationGroup()?.api.isVisible) {
    navigationPinned = false;
    closeLeft();
  } else {
    navigationPinned = true;
    openLeft();
  }
  syncNavigationVisible();
  scheduleReadingNavigation();
  scheduleSave();
}

function toggleAgent() {
  autoClosed.agent = false;
  if (hasAgent()) {
    navigationPinned = false;
    closeAgent();
  } else {
    openAgent();
  }
  scheduleReadingNavigation();
}

function openSettings() {
  agent.openSettings();
}

function hideAgent() {
  autoClosed.agent = false;
  navigationPinned = false;
  closeAgent();
}

function observeCenter() {
  centerObserver?.disconnect();
  const center = dockApi?.getPanel("center")?.api.group;
  if (center && typeof ResizeObserver !== "undefined") {
    centerObserver = new ResizeObserver(scheduleReadingNavigation);
    centerObserver.observe(center.element);
  }
}

function onDockPointerDown(event: PointerEvent) {
  if (event.button === 0 && event.target instanceof Element && event.target.closest(".dv-sash")) {
    sashPointer = event.pointerId;
    sashInFlight = true;
    sashLastX = event.clientX;
  }
}

function onDockPointerMove(event: PointerEvent) {
  if (sashInFlight && event.pointerId === sashPointer) {
    sashLastX = event.clientX;
  }
}

function onDockPointerEnd(event: PointerEvent | FocusEvent) {
  if (sashPointer === undefined) return;
  if (event.type !== "blur" && (event as PointerEvent).pointerId !== sashPointer) return;
  sashPointer = undefined;
  // Dockview keeps redistributing group sizes after the pointerup that ends
  // a drag, so a single synchronous or next-frame read snapshots a transient
  // width. Poll until the width is stable across two frames, then take that
  // settled width as the preference. sashInFlight stays true throughout, so
  // the reading reconcile and the width learner cannot snap the panel back
  // to the stale preference mid-settle.
  let lastWidth = -1;
  let stableFrames = 0;
  const settle = () => {
    const width = dockApi?.getPanel("agent")?.api.width;
    if (width !== undefined && Math.abs(width - lastWidth) <= 1) {
      stableFrames += 1;
    } else {
      stableFrames = 0;
      lastWidth = width ?? -1;
    }
    if (stableFrames >= 2 && width !== undefined && width >= 320 && width <= 420) {
      sideWidths.agent = width;
      sashInFlight = false;
      sashLastX = undefined;
      scheduleReadingNavigation();
      scheduleSave();
      return;
    }
    window.requestAnimationFrame(settle);
  };
  window.requestAnimationFrame(settle);
}

function syncNavigationVisible() {
  navigation?.setNavigationVisible?.(Boolean(navigationGroup()?.api.isVisible));
}

function scheduleReadingNavigation() {
  if (!readingFrame) {
    readingFrame = window.requestAnimationFrame(() => {
      readingFrame = 0;
      reconcileReadingNavigation();
      syncNavigationVisible();
    });
  }
}

function createDefaultLayout() {
  if (!dockApi) {
    return;
  }
  dockApi.clear();
  dockApi.addPanel({
    id: "center",
    component: "center",
    title: "工作区",
    minimumWidth: 420,
  });
  openLeft();
  dockApi.getPanel("center")?.api.setActive();
}

function reconcileReadingNavigation() {
  if (!dockApi || widthTimers.size || sashPointer !== undefined || sashInFlight) return;
  const center = dockApi.getPanel("center")?.api.group;
  if (!center?.api.width) return;
  const navigation = navigationGroup();
  const agent = dockApi.getPanel("agent");
  // Only a resize, never a user sash drag, may be corrected back to the
  // stored preference. A drag has already changed sideWidths.agent in
  // onDockPointerEnd, but Dockview's own layout event can arrive first;
  // forcing the size here would snap the panel back mid-drag. Correct at
  // most once per mismatch: Dockview redistributes the freed navigation
  // space onto the Agent while it is hidden, and a landed width that
  // differs from the preference is an applied width, not a new preference
  // - never chase it by resizing again on the next frame.
  if (!sashInFlight && autoClosed.left && navigation && !navigation.api.isVisible && agent &&
    Math.abs(agent.api.width - sideWidths.agent) > 1 &&
    agentCorrectionFor !== sideWidths.agent) {
    agentCorrectionFor = sideWidths.agent;
    agent.api.setSize({ width: sideWidths.agent });
  }
  if (navigationPinned) {
    if (!navigation?.api.isVisible) {
      navigationPinned = false;
      scheduleSave();
    } else if (center.api.width >= READING_SPLIT_MIN_WIDTH) {
      navigationPinned = false;
      scheduleSave();
    } else {
      return;
    }
  }
  const width = center.api.width;

  if (navigationPinned) {
    return;
  }

  // One deterministic decision in both directions: keep the navigation when
  // the split still fits beside it, hide it otherwise. No hysteresis from
  // resize history. A small guard band absorbs the proxy-width difference
  // between this center width and the reader's own container.
  const navWidth = navigation?.api.width || sideWidths.left;
  const splitFitsBesideNav = width - navWidth >= READING_SPLIT_MIN_WIDTH + 24;
  if (autoClosed.left || !navigation?.api.isVisible) {
    if (splitFitsBesideNav) {
      autoClosed.left = false;
      openLeft();
      setInitialWidth("resources", sideWidths.left);
      setInitialWidth("agent", effectiveAgentWidth());
    }
    return;
  }

  // Only hide a standalone navigation column so custom groups stay intact.
  if (navigation === center || navigation.api.location.type !== "grid" ||
    navigation.api.height !== center.api.height ||
    navigation.panels.some(({ id }) => id !== "resources" && id !== "modules")) return;
  if (!splitFitsBesideNav) {
    autoClosed.left = true;
    navigation.api.setVisible(false);
    setInitialWidth("agent", effectiveAgentWidth());
  }
}

function applyResponsive(previousWidth?: number) {
  if (!dockApi) {
    return;
  }
  const width = viewportWidth.value;
  const agentYields = width < 1000 &&
    (previousWidth === undefined || previousWidth >= 1000) && hasAgent();
  // A pin used to share space with an open Agent expires when that dock yields.
  const pinnedBesideAgent = agentYields && navigationPinned;
  if (pinnedBesideAgent) {
    navigationPinned = false;
  }
  if (width < 1280 && !navigationPinned &&
    (previousWidth === undefined || previousWidth >= 1280 || pinnedBesideAgent)) {
    if (navigationGroup()?.api.isVisible) {
      closeLeft();
      autoClosed.left = true;
    }
  }
  if (agentYields) {
    closeAgent();
    autoClosed.agent = true;
  } else if (width >= 1000 && autoClosed.agent) {
    openAgent();
    autoClosed.agent = false;
  }
  scheduleReadingNavigation();
}

function onReady(event: DockviewReadyEvent) {
  dockApi = event.api;
  let restored = false;
  let previousWidth: number | undefined;
  try {
    const responsive = readWorkspaceLayout(window.localStorage, workspace.state.project?.root ?? "project").responsive;
    if (responsive) {
      const saved = JSON.parse(responsive);
      autoClosed.left = saved?.autoClosed?.left === true;
      autoClosed.agent = saved?.autoClosed?.agent === true;
      navigationPinned = saved?.navigationPinned === true;
      const left = saved?.sideWidths?.left;
      const agent = saved?.sideWidths?.agent;
      if (typeof saved?.viewportWidth === "number" && Number.isFinite(saved.viewportWidth) && saved.viewportWidth > 0) previousWidth = saved.viewportWidth;
      if (typeof left === "number" && Number.isFinite(left) && left >= 220 && left <= 240) sideWidths.left = left;
      if (typeof agent === "number" && Number.isFinite(agent) && agent >= 320 && agent <= 420) sideWidths.agent = agent;
    }
  } catch {
    // Invalid responsive metadata must not discard the saved Dockview layout.
  }
  try {
    const saved = readWorkspaceLayout(window.localStorage, workspace.state.project?.root ?? "project").layout;
    if (saved) {
      dockApi.fromJSON(JSON.parse(saved));
      restored = requiredPanels.every((id) => Boolean(dockApi?.getPanel(id)));
    }
  } catch {
    restored = false;
  }
  if (!restored) {
    navigationPinned = false;
    createDefaultLayout();
  } else {
    if (navigationPinned && !navigationGroup()?.api.isVisible) {
      navigationPinned = false;
    }
    dockApi.getPanel("center")?.api.setActive();
  }
  applyResponsive(restored ? previousWidth : undefined);
  applyConstraints();
  syncNavigationVisible();
  observeCenter();
  layoutSubscription = dockApi.onDidLayoutChange(() => {
    scheduleReadingNavigation();
    scheduleSave();
  });
  scheduleSave();
}

function resetLayout() {
  const root = workspace.state.project?.root ?? "project";
  clearWorkspaceLayout(window.localStorage, root);
  for (const mode of ["theory", "code"]) {
    window.localStorage.removeItem(`heron.split:${root}:${mode}`);
    window.localStorage.removeItem(`heron.collapse:${root}:${mode}`);
  }
  window.localStorage.removeItem(`heron.workmode:${root}`);
  window.dispatchEvent(new CustomEvent("heron-reading-reset", { detail: { root } }));
  autoClosed.left = false;
  autoClosed.agent = false;
  navigationPinned = false;
  sideWidths.left = 220;
  sideWidths.agent = 320;
  createDefaultLayout();
  applyResponsive();
  applyConstraints();
  syncNavigationVisible();
  observeCenter();
}

function onResize() {
  viewportWidth.value = window.innerWidth;
}

watch(viewportWidth, (_width, previousWidth) => {
  applyResponsive(previousWidth);
});

defineExpose({ resetLayout, toggleNav, toggleAgent, openSettings });

onMounted(() => {
  window.addEventListener("resize", onResize);
  window.addEventListener("pointermove", onDockPointerMove);
  window.addEventListener("pointerup", onDockPointerEnd);
  window.addEventListener("pointercancel", onDockPointerEnd);
  window.addEventListener("blur", onDockPointerEnd);
});

onBeforeUnmount(() => {
  window.removeEventListener("resize", onResize);
  window.removeEventListener("pointermove", onDockPointerMove);
  window.removeEventListener("pointerup", onDockPointerEnd);
  window.removeEventListener("pointercancel", onDockPointerEnd);
  window.removeEventListener("blur", onDockPointerEnd);
  centerObserver?.disconnect();
  window.cancelAnimationFrame(readingFrame);
  agent.dispose();
  window.clearTimeout(saveTimer);
  for (const timer of widthTimers.values()) window.clearTimeout(timer);
  saveLayout();
  layoutSubscription?.dispose();
  layoutSubscription = null;
  dockApi = null;
});
</script>

<template>
  <div class="workspace-dock" @pointerdown.capture="onDockPointerDown" @pointermove.capture="onDockPointerMove">
    <DockviewVue class="heron-dock" :theme="themeLight" @ready="onReady">
      <template #panel-resources>
        <ResourcesPanel />
      </template>
      <template #panel-modules>
        <ModulesPanel />
      </template>
      <template #panel-center>
        <CenterWorkspace />
      </template>
      <template #panel-agent>
        <AgentPanel @hide="hideAgent" />
      </template>
      <template #watermark>
        <div class="dock-watermark">正在准备工作区…</div>
      </template>
    </DockviewVue>
    <AgentSettingsDialog v-if="agent.state.settingsOpen" />
  </div>
</template>
