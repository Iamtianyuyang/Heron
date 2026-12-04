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
import { BridgeKey } from "../lib/bridge";
import { WorkspaceKey } from "../composables/useWorkspace";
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
const bridge = inject(BridgeKey)!;
const agent = useAgentSession(bridge, workspace);
provide(AgentSessionKey, agent);
const algorithmIndex = useAlgorithmIndex(workspace, bridge);
provide(AlgorithmIndexKey, algorithmIndex);

const requiredPanels = ["center"] as const;
const autoClosed = { left: false, agent: false };
const sideWidths = { left: 232, agent: 320 };

let dockApi: DockviewApi | null = null;
let layoutSubscription: { dispose: () => void } | null = null;
let saveTimer: number | undefined;
const widthTimers = new Map<string, number>();
const viewportWidth = ref(window.innerWidth);

// A project switch changes workspace state before this view unmounts.
const layoutKeys = workspaceLayoutKeys(workspace.state.project?.root ?? "project");

function storageKey(): string {
  return layoutKeys.layout;
}

function rememberVisibleWidths() {
  if (!dockApi || widthTimers.size) return;
  const left = dockApi.getPanel("resources")?.api.width;
  const agentWidth = dockApi.getPanel("agent")?.api.width;
  if (window.innerWidth >= 1200 && left) sideWidths.left = left;
  if (window.innerWidth >= 1000 && agentWidth) sideWidths.agent = agentWidth;
}

function saveLayout() {
  if (!dockApi) {
    return;
  }
  try {
    rememberVisibleWidths();
    window.localStorage.setItem(layoutKeys.responsive, JSON.stringify({ autoClosed, sideWidths, viewportWidth: window.innerWidth }));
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

function hasLeft() {
  return Boolean(
    dockApi?.getPanel("resources") || dockApi?.getPanel("modules"),
  );
}

function openLeft() {
  if (!dockApi || hasLeft()) {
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

function openAgent() {
  if (!dockApi || hasAgent()) {
    return;
  }
  dockApi.addPanel({
    id: "agent",
    component: "agent",
    title: "Coding Agent",
    position: { referencePanel: "center", direction: "right" },
    initialWidth: sideWidths.agent,
    minimumWidth: 320,
    maximumWidth: 420,
  });
  applyConstraints();
  setInitialWidth("agent", sideWidths.agent);
}

function closeAgent() {
  dockApi?.getPanel("agent")?.api.close();
}

function toggleNav() {
  autoClosed.left = false;
  if (hasLeft()) {
    closeLeft();
  } else {
    openLeft();
  }
}

function toggleAgent() {
  autoClosed.agent = false;
  if (hasAgent()) {
    closeAgent();
  } else {
    openAgent();
  }
}

function openSettings() {
  agent.openSettings();
}

function hideAgent() {
  autoClosed.agent = false;
  closeAgent();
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
  openAgent();
  dockApi.getPanel("center")?.api.setActive();
}

function applyResponsive(previousWidth?: number) {
  if (!dockApi) {
    return;
  }
  const width = viewportWidth.value;
  if (width < 1200 && (previousWidth === undefined || previousWidth >= 1200)) {
    if (hasLeft()) {
      closeLeft();
      autoClosed.left = true;
    }
  } else if (width >= 1200 && autoClosed.left) {
    openLeft();
    autoClosed.left = false;
  }
  if (width < 1000 && (previousWidth === undefined || previousWidth >= 1000)) {
    if (hasAgent()) {
      closeAgent();
      autoClosed.agent = true;
    }
  } else if (width >= 1000 && autoClosed.agent) {
    openAgent();
    autoClosed.agent = false;
  }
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
    createDefaultLayout();
  } else {
    dockApi.getPanel("center")?.api.setActive();
  }
  applyResponsive(restored ? previousWidth : undefined);
  applyConstraints();
  layoutSubscription = dockApi.onDidLayoutChange(scheduleSave);
  scheduleSave();
}

function resetLayout() {
  clearWorkspaceLayout(window.localStorage, workspace.state.project?.root ?? "project");
  autoClosed.left = false;
  autoClosed.agent = false;
  sideWidths.left = 232;
  sideWidths.agent = 320;
  createDefaultLayout();
  applyResponsive();
  applyConstraints();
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
});

onBeforeUnmount(() => {
  window.removeEventListener("resize", onResize);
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
  <div class="workspace-dock">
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
