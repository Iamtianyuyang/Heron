<script setup lang="ts">
import {
  computed,
  defineAsyncComponent,
  onBeforeUnmount,
  onMounted,
  provide,
  ref,
  type Component,
  watch,
} from "vue";
import logo from "../../assets/brand/icons/logo-128.png";
import AppBar from "./components/AppBar.vue";
import CloseDialog from "./components/CloseDialog.vue";
import GlobalSearch from "./components/GlobalSearch.vue";
import StartScreen from "./components/StartScreen.vue";
import { PaperRepositoryKey, ProjectSearchKey } from "./composables/sourceActions";
import { NavigationKey, createNavigation } from "./composables/useNavigation";
import { WorkModeKey, useWorkMode } from "./composables/useWorkMode";
import { WorkspaceKey, useWorkspace } from "./composables/useWorkspace";
import { BridgeKey, createBridge } from "./lib/bridge";
import { useCloseDialog } from "./composables/useCloseDialog";
import { recordRecentOpen } from "./lib/recentTimes";

const legacyExperimentsEntry = import.meta.env.VITE_LEGACY_EXPERIMENTS_ENTRY === "1";
const WorkspaceView = defineAsyncComponent<Component>(() =>
  legacyExperimentsEntry
    ? import("./components/WorkspaceView.vue")
    : import("./components/ReadingDesk.vue"),
);

const PaperShelf = defineAsyncComponent(() => import("./components/PaperShelf.vue"));
const papersOpen = ref(false);
const repositoryPaper = ref("");
const compareCards=ref(false);
provide(PaperRepositoryKey,(path,purpose) => {
  compareCards.value=purpose==="cards";
  repositoryPaper.value=path;
  papersOpen.value=true;
});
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
const workspace = useWorkspace(bridge, { readingDesk: !legacyExperimentsEntry });
const navigation = createNavigation(workspace);
const workMode = useWorkMode();
provide(WorkspaceKey, workspace);
provide(NavigationKey, navigation);
provide(WorkModeKey, workMode);
provide(BridgeKey, bridge);

const workspaceView = ref<{
  resetLayout: () => void;
  toggleNav: () => void;
  openStudy?: () => void;
  toggleAgent?: () => void;
  openSettings?: () => void;
} | null>(null);
const appRoot = ref<HTMLElement | null>(null);
const searchOpen = ref(false);
const searchMode = ref<"all" | "files" | "symbols">("all");
function openSearch(mode: "all" | "files" | "symbols" = "all") {
  searchMode.value = mode;
  searchOpen.value = true;
}
provide(ProjectSearchKey, () => { openSearch("all"); });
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
  window.addEventListener("keydown", onKeyDown, true);
  void workspace.boot();
  void startCloseDialog().catch(() => {});
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKeyDown, true);
  stopCloseDialog();
});

function resetLayout() {
  workspaceView.value?.resetLayout();
}

function toggleNav() {
  workspaceView.value?.toggleNav();
}

function toggleAgent() {
  workspaceView.value?.toggleAgent?.();
}

function openSettings() {
  workspaceView.value?.openSettings?.();
}

function onKeyDown(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing || event.keyCode === 229 || event.altKey ||
      (!event.ctrlKey && !event.metaKey)) return;
  const key = event.key.toLowerCase();
  const editable = event.target instanceof Element &&
    event.target.closest(".monaco-editor, textarea, [contenteditable=true]");
  // Ctrl+K starts an editor chord. Keep the existing shortcut for reading
  // and use project search everywhere, including the active code editor.
  const mode: "all" | "files" | "symbols" | null =
    !event.shiftKey && key === "p" ? "files" :
    !event.shiftKey && key === "t" ? "symbols" :
    (event.shiftKey && key === "f") || (!event.shiftKey && key === "k" && !editable) ? "all" : null;
  if (!mode || !workspace.state.project || searchOpen.value ||
      document.querySelector('dialog[open], [aria-modal=true][role=dialog]')) return;
  event.preventDefault();
  event.stopPropagation();
  openSearch(mode);
}

</script>

<template>
  <div
    ref="appRoot"
    class="app"
    :class="{ 'is-start': !workspace.state.project }"
    :data-entry="legacyExperimentsEntry ? 'legacy-experiments-test' : 'reading-desk'"
  >
    <AppBar
      :legacy-experiments="legacyExperimentsEntry"
      @toggle-nav="toggleNav"
      @toggle-agent="toggleAgent"
      @open-study="workspaceView?.openStudy?.()"
      @open-settings="openSettings"
      @open-papers="papersOpen = true"
      @open-search="openSearch('all')"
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
      @open-papers="papersOpen = true"
      @import="workspace.importProject"
      @create="workspace.createProject"
      @open-recent="workspace.openRecent"
      @open-example="workspace.openExample"
    />
    <template v-else>
      <WorkspaceView
        ref="workspaceView"
        :key="workspace.state.project.root"
      />
    </template>
    <PaperShelf v-if="papersOpen" :repository-paper="repositoryPaper" :compare-cards="compareCards"
      @close="papersOpen = false; repositoryPaper = ''; compareCards=false" />
    <GlobalSearch :open="searchOpen" :mode="searchMode" @close="searchOpen = false" />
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
