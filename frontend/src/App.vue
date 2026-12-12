<script setup lang="ts">
import {
  computed,
  defineAsyncComponent,
  onBeforeUnmount,
  onMounted,
  provide,
  ref,
  watch,
} from "vue";
import logo from "../../assets/brand/icons/logo-128.png";
import AppBar from "./components/AppBar.vue";
import CloseDialog from "./components/CloseDialog.vue";
import GlobalSearch from "./components/GlobalSearch.vue";
import StartScreen from "./components/StartScreen.vue";
import StatusBar from "./components/StatusBar.vue";
import { NavigationKey, createNavigation } from "./composables/useNavigation";
import { WorkModeKey, useWorkMode } from "./composables/useWorkMode";
import { WorkspaceKey, useWorkspace } from "./composables/useWorkspace";
import { BridgeKey, createBridge } from "./lib/bridge";
import { useCloseDialog } from "./composables/useCloseDialog";
import { recordRecentOpen } from "./lib/recentTimes";

const WorkspaceView = defineAsyncComponent(
  () => import("./components/WorkspaceView.vue"),
);

const bridge = createBridge();
const {
  info: closeInfo,
  phase: closePhase,
  error: closeError,
  retrying: closeRetrying,
  start: startCloseDialog,
  stop: stopCloseDialog,
  confirm: confirmClose,
  retry: retryClose,
  cancel: cancelClose,
} = useCloseDialog(bridge);
const workspace = useWorkspace(bridge);
const navigation = createNavigation(workspace);
const workMode = useWorkMode();
provide(WorkspaceKey, workspace);
provide(NavigationKey, navigation);
provide(WorkModeKey, workMode);
provide(BridgeKey, bridge);

const workspaceView = ref<{
  resetLayout: () => void;
  toggleNav: () => void;
  toggleAgent: () => void;
  openSettings: () => void;
} | null>(null);
const appRoot = ref<HTMLElement | null>(null);
const searchOpen = ref(false);
const available = computed(() => workspace.mode === "tauri");

watch(
  () => workspace.state.project?.root,
  (root) => {
    if (root) {
      recordRecentOpen(root);
    }
  },
  { immediate: true },
);

onMounted(() => {
  window.addEventListener("keydown", onKeyDown);
  void workspace.boot();
  void startCloseDialog().catch(() => {});
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKeyDown);
  stopCloseDialog();
});

function resetLayout() {
  workspaceView.value?.resetLayout();
}

function toggleNav() {
  workspaceView.value?.toggleNav();
}

function toggleAgent() {
  workspaceView.value?.toggleAgent();
}

function openSettings() {
  workspaceView.value?.openSettings();
}

function onKeyDown(event: KeyboardEvent) {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
    if (!workspace.state.project) {
      return;
    }
    event.preventDefault();
    searchOpen.value = true;
  }
}

</script>

<template>
  <div ref="appRoot" class="app" :class="{ 'is-start': !workspace.state.project }">
    <AppBar
      @toggle-nav="toggleNav"
      @toggle-agent="toggleAgent"
      @open-search="searchOpen = true"
      @open-settings="openSettings"
      @reset-layout="resetLayout"
    />
    <div
      v-if="workspace.state.error && workspace.state.project"
      class="app-banner"
      role="alert"
    >
      <span>{{ workspace.state.error }}</span>
      <button class="text-button" type="button" @click="workspace.clearError">关闭</button>
    </div>
    <main v-if="workspace.state.booting" class="splash">
      <img :src="logo" alt="" />
      <span class="splash-name">Heron</span>
      <p>正在读取项目…</p>
    </main>
    <StartScreen
      v-else-if="!workspace.state.project"
      :available="available"
      :busy="workspace.state.busy"
      :error="workspace.state.error"
      :recent="workspace.state.recent"
      :recent-loading="workspace.state.recentLoading"
      @open="workspace.openDialog"
      @import="workspace.importProject"
      @create="workspace.createProject"
      @open-recent="workspace.openRecent"
    />
    <template v-else>
      <WorkspaceView
        ref="workspaceView"
        :key="workspace.state.project.root"
      />
      <StatusBar
        :project="workspace.state.project"
        :active-path="workspace.state.file?.path ?? null"
        :active-line="workspace.state.activeLine"
      />
    </template>
    <GlobalSearch :open="searchOpen" @close="searchOpen = false" />
    <CloseDialog
      v-if="closeInfo"
      :state="closePhase"
      :message="closeInfo.message"
      :error="closeError"
      :app-root="appRoot"
      :retrying="closeRetrying"
      @cancel="cancelClose"
      @confirm="confirmClose"
      @retry="retryClose"
      @dismiss="cancelClose"
    />
  </div>
</template>
