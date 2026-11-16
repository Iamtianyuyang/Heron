<script setup lang="ts">
import { inject, onBeforeUnmount, onMounted, provide, ref, watch } from "vue";
import {
  DockviewVue,
  themeLight,
  type DockviewApi,
  type DockviewReadyEvent,
} from "dockview-vue";
import "dockview-vue/dist/styles/dockview.css";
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

const workspace = inject(WorkspaceKey)!;
const bridge = inject(BridgeKey)!;
const agent = useAgentSession(bridge, workspace);
provide(AgentSessionKey, agent);
const algorithmIndex = useAlgorithmIndex(workspace, bridge);
provide(AlgorithmIndexKey, algorithmIndex);

const requiredPanels = ["center"] as const;
const autoClosed = { left: false, agent: false };

let dockApi: DockviewApi | null = null;
let layoutSubscription: { dispose: () => void } | null = null;
let saveTimer: number | undefined;
let sizeTimer: number | undefined;
const viewportWidth = ref(window.innerWidth);

// A project switch changes workspace state before this view unmounts.
const layoutKey = `heron.workspace.layout.v5:${workspace.state.project?.root ?? "project"}`;

function storageKey(): string {
  return layoutKey;
}

function saveLayout() {
  if (!dockApi) {
    return;
  }
  try {
    window.localStorage.setItem(storageKey(), JSON.stringify(dockApi.toJSON()));
  } catch {
    // A layout that cannot be persisted still works for this session.
  }
}

function scheduleSave() {
  window.clearTimeout(saveTimer);
  saveTimer = window.setTimeout(saveLayout, 250);
}

function normalizeSideWidths() {
  dockApi?.getPanel("resources")?.api.setSize({ width: 232 });
  dockApi?.getPanel("agent")?.api.setSize({ width: 360 });
}

function scheduleNormalizeSizes(delay = 80) {
  window.clearTimeout(sizeTimer);
  sizeTimer = window.setTimeout(normalizeSideWidths, delay);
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
    initialWidth: 232,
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
  scheduleNormalizeSizes();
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
    initialWidth: 360,
    minimumWidth: 320,
    maximumWidth: 420,
  });
  applyConstraints();
  scheduleNormalizeSizes();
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
  if (!hasAgent()) {
    openAgent();
  }
  agent.openSettings();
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

function applyResponsive() {
  if (!dockApi) {
    return;
  }
  if (viewportWidth.value < 1200) {
    if (hasLeft()) {
      closeLeft();
      autoClosed.left = true;
    }
  } else if (autoClosed.left) {
    openLeft();
    autoClosed.left = false;
  }
  if (viewportWidth.value < 1000) {
    if (hasAgent()) {
      closeAgent();
      autoClosed.agent = true;
    }
  } else if (autoClosed.agent) {
    openAgent();
    autoClosed.agent = false;
  }
}

function onReady(event: DockviewReadyEvent) {
  dockApi = event.api;
  let restored = false;
  try {
    const saved = window.localStorage.getItem(storageKey());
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
  applyResponsive();
  applyConstraints();
  scheduleNormalizeSizes(120);
  layoutSubscription = dockApi.onDidLayoutChange(scheduleSave);
  scheduleSave();
}

function resetLayout() {
  window.localStorage.removeItem(storageKey());
  autoClosed.left = false;
  autoClosed.agent = false;
  createDefaultLayout();
  applyResponsive();
  applyConstraints();
  scheduleNormalizeSizes();
}

function onResize() {
  viewportWidth.value = window.innerWidth;
}

watch(viewportWidth, () => {
  applyResponsive();
  scheduleNormalizeSizes(160);
});

defineExpose({ resetLayout, toggleNav, toggleAgent, openSettings });

onMounted(() => {
  window.addEventListener("resize", onResize);
});

onBeforeUnmount(() => {
  window.removeEventListener("resize", onResize);
  agent.dispose();
  window.clearTimeout(saveTimer);
  window.clearTimeout(sizeTimer);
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
      <template #panel-agent="{ api }">
        <AgentPanel :panel-api="api" />
      </template>
      <template #watermark>
        <div class="dock-watermark">正在准备工作区…</div>
      </template>
    </DockviewVue>
  </div>
</template>
