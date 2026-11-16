<script setup lang="ts">
import { computed, inject, onBeforeUnmount, onMounted, ref, watch } from "vue";
import logo from "../../../assets/brand/icons/logo-128.png";
import { NavigationKey } from "../composables/useNavigation";
import { WorkspaceKey } from "../composables/useWorkspace";
import PrimaryNav from "./PrimaryNav.vue";

defineEmits<{
  "toggle-nav": [];
  "toggle-agent": [];
  "open-search": [];
  "open-settings": [];
  "reset-layout": [];
}>();

const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const { state } = workspace;

const menuOpen = ref(false);
const switcher = ref<HTMLElement | null>(null);
const menu = ref<HTMLElement | null>(null);

const otherRecent = computed(() =>
  state.recent.filter((item) => item.root !== state.project?.root),
);

watch(
  () => state.project?.root,
  () => {
    menuOpen.value = false;
    navigation.navigate("workspace");
  },
);

function onDocumentPointerDown(event: PointerEvent) {
  if (!menuOpen.value) {
    return;
  }
  const target = event.target as Node | null;
  if (
    target &&
    !menu.value?.contains(target) &&
    !switcher.value?.contains(target)
  ) {
    menuOpen.value = false;
  }
}

onMounted(() => {
  document.addEventListener("pointerdown", onDocumentPointerDown);
});

onBeforeUnmount(() => {
  document.removeEventListener("pointerdown", onDocumentPointerDown);
});

function openProject() {
  menuOpen.value = false;
  void workspace.openDialog();
}

function openRecent(root: string) {
  menuOpen.value = false;
  void workspace.openRecent(root);
}

function refreshProject() {
  menuOpen.value = false;
  void workspace.refresh();
}

function closeProject() {
  menuOpen.value = false;
  void workspace.closeProject();
}
</script>

<template>
  <header class="app-bar">
    <div class="brand-lockup">
      <img class="brand-logo" :src="logo" alt="" />
      <span class="brand-name">Heron</span>
    </div>

    <template v-if="state.project">
      <div ref="switcher" class="project-switcher-wrap">
        <button
          class="project-switcher"
          type="button"
          :aria-expanded="menuOpen"
          aria-haspopup="menu"
          :title="state.project.root"
          @click="menuOpen = !menuOpen"
        >
          <span class="project-name">{{ state.project.name }}</span>
          <svg class="switcher-chevron" :class="{ 'is-open': menuOpen }" viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="m7 9.5 5 5 5-5" />
          </svg>
        </button>
        <div v-if="menuOpen" ref="menu" class="project-menu" role="menu">
          <button class="project-menu-open" type="button" role="menuitem" @click="openProject">
            打开其它项目…
          </button>
          <p class="project-menu-label">最近项目</p>
          <p v-if="otherRecent.length === 0" class="project-menu-empty">
            还没有其它最近项目。
          </p>
          <button
            v-for="item in otherRecent"
            :key="item.root"
            class="project-menu-row"
            type="button"
            role="menuitem"
            :disabled="!item.available || state.busy"
            :title="item.root"
            @click="openRecent(item.root)"
          >
            <span class="project-menu-name">{{ item.name }}</span>
            <span class="project-menu-path">{{ item.root }}</span>
            <span v-if="!item.available" class="project-menu-missing">不可用</span>
          </button>
          <div class="project-menu-actions">
            <button type="button" @click="refreshProject">刷新项目</button>
            <button type="button" @click="menuOpen = false; $emit('reset-layout')">重置布局</button>
            <button type="button" @click="closeProject">关闭项目</button>
          </div>
        </div>
      </div>
      <PrimaryNav />
      <span class="git-state" :class="{ 'is-empty': !state.project.branch && !state.project.revision }" :title="state.project.branch ? '工作树状态' : 'project.yaml 所在文件夹不是独立的 Git 仓库'">
        <template v-if="state.project.branch || state.project.revision">
          {{ state.project.branch ?? "detached" }}
          <span v-if="state.project.revision" class="git-rev">{{ state.project.revision }}</span>
          <span v-if="state.project.dirty" class="dirty-dot" aria-label="有未提交修改" />
        </template>
        <template v-else>未初始化项目仓库</template>
      </span>
      <span class="app-bar-spacer" />
      <button class="icon-button" type="button" title="显示或隐藏项目导航" aria-label="显示或隐藏项目导航" @click="$emit('toggle-nav')">
        <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <rect x="4.5" y="4.5" width="15" height="15" rx="1.5" />
          <path d="M9.5 4.5v15" />
        </svg>
      </button>
      <button class="icon-button" type="button" title="搜索项目文件 (Ctrl+K)" aria-label="搜索项目文件" @click="$emit('open-search')">
        <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true">
          <circle cx="10.5" cy="10.5" r="5.5" />
          <path d="m15 15 4 4" />
        </svg>
      </button>
      <button class="icon-button" type="button" title="显示或隐藏 Coding Agent" aria-label="显示或隐藏 Coding Agent" @click="$emit('toggle-agent')">
        <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M4.75 5.75h14.5v9.5h-8.1L6.4 18.4v-3.15H4.75z" />
          <path d="M8.5 9.5h.01M12 9.5h.01M15.5 9.5h.01" stroke-width="2.2" />
        </svg>
      </button>
      <button class="icon-button" type="button" title="设置" aria-label="设置" @click="$emit('open-settings')">
        <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <circle cx="12" cy="12" r="2.4" />
          <path d="M12 4.5v2M12 17.5v2M4.5 12h2M17.5 12h2M6.7 6.7l1.4 1.4M15.9 15.9l1.4 1.4M17.3 6.7l-1.4 1.4M8.1 15.9l-1.4 1.4" />
        </svg>
      </button>
    </template>

    <template v-else>
      <span class="project-name is-empty">未打开项目</span>
      <span class="app-bar-spacer" />
      <button class="primary-button" type="button" :disabled="state.busy" @click="openProject">
        打开项目
      </button>
    </template>
  </header>
</template>
