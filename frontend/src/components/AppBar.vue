<script setup lang="ts">
import {
  computed,
  inject,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
} from "vue";
import logo from "../../../assets/brand/icons/logo-128.png";
import { NavigationKey } from "../composables/useNavigation";
import { WorkModeKey } from "../composables/useWorkMode";
import { WorkspaceKey } from "../composables/useWorkspace";
import PrimaryNav from "./PrimaryNav.vue";

const emit = defineEmits<{
  "toggle-nav": [];
  "toggle-agent": [];
  "open-search": [];
  "open-settings": [];
  "reset-layout": [];
}>();

const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const workMode = inject(WorkModeKey)!;
const { state } = workspace;
const { view } = navigation;
const mode = workMode.mode;

const menuOpen = ref(false);
const switcher = ref<HTMLElement | null>(null);
const menu = ref<HTMLElement | null>(null);
const trigger = ref<HTMLButtonElement | null>(null);

const otherRecent = computed(() => {
  const current = normalizeRoot(state.project?.root ?? "");
  const seen = new Set<string>();
  return state.recent.filter((item) => {
    const key = normalizeRoot(item.root);
    if (key === current || seen.has(key)) {
      return false;
    }
    seen.add(key);
    return true;
  });
});

function normalizeRoot(value: string): string {
  return value.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
}

watch(
  () => state.project?.root,
  () => {
    closeMenu(false);
    navigation.navigate("workspace");
  },
);

function menuItems(): HTMLButtonElement[] {
  const items = menu.value?.querySelectorAll<HTMLButtonElement>(
    "[data-menu-item]:not(:disabled)",
  );
  return items ? Array.from(items) : [];
}

function focusMenuItem(index: number) {
  const items = menuItems();
  if (items.length === 0) {
    return;
  }
  const bounded = ((index % items.length) + items.length) % items.length;
  items[bounded].focus();
}

function openMenu(focusLast = false) {
  if (menuOpen.value) {
    return;
  }
  menuOpen.value = true;
  void nextTick(() => {
    const items = menuItems();
    const target = focusLast ? items[items.length - 1] : items[0];
    target?.focus();
  });
}

function closeMenu(restoreFocus: boolean) {
  if (!menuOpen.value) {
    return;
  }
  menuOpen.value = false;
  if (restoreFocus) {
    trigger.value?.focus();
  }
}

function toggleMenu() {
  if (menuOpen.value) {
    closeMenu(false);
  } else {
    openMenu();
  }
}

function onTriggerArrowDown() {
  if (menuOpen.value) {
    focusMenuItem(0);
  } else {
    openMenu();
  }
}

function onTriggerArrowUp() {
  if (menuOpen.value) {
    focusMenuItem(-1);
  } else {
    openMenu(true);
  }
}

function onMenuKeydown(event: KeyboardEvent) {
  const items = menuItems();
  const active = items.indexOf(document.activeElement as HTMLButtonElement);
  switch (event.key) {
    case "Escape":
      event.preventDefault();
      event.stopPropagation();
      closeMenu(true);
      break;
    case "ArrowDown":
      event.preventDefault();
      focusMenuItem(active + 1);
      break;
    case "ArrowUp":
      event.preventDefault();
      focusMenuItem(active - 1);
      break;
    case "Home":
      event.preventDefault();
      focusMenuItem(0);
      break;
    case "End":
      event.preventDefault();
      focusMenuItem(-1);
      break;
    case "Tab":
      closeMenu(false);
      break;
  }
}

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
    closeMenu(false);
  }
}

function onDocumentFocusIn(event: FocusEvent) {
  if (!menuOpen.value) {
    return;
  }
  const target = event.target as Node | null;
  if (
    target &&
    !menu.value?.contains(target) &&
    !switcher.value?.contains(target)
  ) {
    closeMenu(false);
  }
}

onMounted(() => {
  document.addEventListener("pointerdown", onDocumentPointerDown);
  document.addEventListener("focusin", onDocumentFocusIn);
});

onBeforeUnmount(() => {
  document.removeEventListener("pointerdown", onDocumentPointerDown);
  document.removeEventListener("focusin", onDocumentFocusIn);
});

function openProject() {
  closeMenu(true);
  void workspace.openDialog();
}

function openRecent(root: string) {
  if (root === state.project?.root) {
    closeMenu(true);
    return;
  }
  closeMenu(true);
  void workspace.openRecent(root);
}

function refreshProject() {
  closeMenu(true);
  void workspace.refresh();
}

function resetLayout() {
  closeMenu(true);
  emit("reset-layout");
}

function closeProject() {
  closeMenu(false);
  void workspace.closeProject();
}
</script>

<template>
  <header class="app-bar">
    <div class="app-bar-left">
      <div class="brand-lockup">
        <img class="brand-logo" :src="logo" alt="" />
        <span class="brand-name">Heron</span>
      </div>
      <span class="app-bar-divider" aria-hidden="true" />
      <template v-if="state.project">
        <div ref="switcher" class="project-switcher-wrap">
          <button
            id="project-switcher-button"
            ref="trigger"
            class="project-switcher"
            type="button"
            :aria-expanded="menuOpen"
            aria-haspopup="menu"
            aria-controls="project-menu"
            :title="`${state.project.name}\n${state.project.root}`"
            @click="toggleMenu"
            @keydown.down.prevent="onTriggerArrowDown"
            @keydown.up.prevent="onTriggerArrowUp"
            @keydown.esc.prevent="closeMenu(true)"
          >
            <span class="project-switcher-copy">
              <span class="project-switcher-name">{{ state.project.name }}</span>
              <span class="project-switcher-path">{{ state.project.root }}</span>
            </span>
            <svg class="switcher-chevron" :class="{ 'is-open': menuOpen }" viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="m7 9.5 5 5 5-5" />
            </svg>
          </button>
          <div
            v-if="menuOpen"
            id="project-menu"
            ref="menu"
            class="project-menu"
            role="menu"
            aria-labelledby="project-switcher-button"
            @keydown="onMenuKeydown"
          >
            <button
              class="project-menu-open"
              type="button"
              role="menuitem"
              data-menu-item
              tabindex="-1"
              :disabled="state.busy"
              @click="openProject"
            >
              <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M4.5 6.5A1.5 1.5 0 0 1 6 5h4l1.6 2H18a1.5 1.5 0 0 1 1.5 1.5v8A1.5 1.5 0 0 1 18 18H6a1.5 1.5 0 0 1-1.5-1.5z" />
                <path d="M12 11v4M10 13h4" />
              </svg>
              <span>打开其它项目…</span>
            </button>
            <div class="project-menu-separator" role="separator" />
            <div class="project-menu-heading" role="presentation">
              <span class="project-menu-label">最近项目</span>
              <span v-if="otherRecent.length" class="project-menu-count">{{ otherRecent.length }}</span>
            </div>
            <p v-if="otherRecent.length === 0" class="project-menu-empty" role="presentation">
              还没有其它最近项目。打开一个项目后会出现在这里。
            </p>
            <div v-else class="project-menu-list">
              <button
                v-for="item in otherRecent"
                :key="item.root"
                class="project-menu-row"
                type="button"
                role="menuitem"
                data-menu-item
                tabindex="-1"
                :disabled="!item.available || state.busy"
                :title="item.available ? item.root : `${item.root}\n项目文件夹不可用`"
                @click="openRecent(item.root)"
              >
                <span class="project-menu-name-row">
                  <span class="project-menu-name">{{ item.name }}</span>
                  <span v-if="!item.available" class="project-menu-missing">不可用</span>
                </span>
                <span class="project-menu-path">{{ item.root }}</span>
              </button>
            </div>
            <div class="project-menu-separator" role="separator" />
            <div class="project-menu-actions" role="group" aria-label="项目操作">
              <button
                type="button"
                role="menuitem"
                data-menu-item
                tabindex="-1"
                :disabled="state.busy"
                @click="refreshProject"
              >
                刷新项目
              </button>
              <button
                type="button"
                role="menuitem"
                data-menu-item
                tabindex="-1"
                @click="resetLayout"
              >
                重置布局
              </button>
              <button
                type="button"
                role="menuitem"
                data-menu-item
                tabindex="-1"
                :disabled="state.busy"
                @click="closeProject"
              >
                关闭项目
              </button>
            </div>
          </div>
        </div>
      </template>
      <span v-else class="project-name is-empty">未打开项目</span>
    </div>

    <div class="app-bar-center">
      <PrimaryNav v-if="state.project" />
    </div>

    <div class="app-bar-right">
      <template v-if="state.project">
        <span class="git-state" :class="{ 'is-empty': !state.project.branch && !state.project.revision }" :title="state.project.branch ? '工作树状态' : 'project.yaml 所在文件夹不是独立的 Git 仓库'">
          <template v-if="state.project.branch || state.project.revision">
            {{ state.project.branch ?? "detached" }}
            <span v-if="state.project.revision" class="git-rev">{{ state.project.revision }}</span>
            <span v-if="state.project.dirty" class="dirty-dot" aria-label="有未提交修改" />
          </template>
          <template v-else>未初始化项目仓库</template>
        </span>
        <button class="icon-button has-label" type="button" title="显示或隐藏项目导航" aria-label="显示或隐藏项目导航" @click="$emit('toggle-nav')">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <rect x="4.5" y="4.5" width="15" height="15" rx="1.5" />
            <path d="M9.5 4.5v15" />
          </svg>
          <span class="icon-button-label">导航</span>
        </button>
        <div v-if="view === 'workspace'" class="work-mode-switch" role="group" aria-label="阅读模式">
          <button type="button" :class="{ 'is-active': mode === 'theory' }" :aria-pressed="mode === 'theory'" @click="workMode.set('theory')">理论</button>
          <button type="button" :class="{ 'is-active': mode === 'code' }" :aria-pressed="mode === 'code'" @click="workMode.set('code')">代码</button>
        </div>
        <button class="icon-button" type="button" title="搜索项目文件 (Ctrl+K)" aria-label="搜索项目文件" @click="$emit('open-search')">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true">
            <circle cx="10.5" cy="10.5" r="5.5" />
            <path d="m15 15 4 4" />
          </svg>
        </button>
        <button class="icon-button has-label" type="button" title="显示或隐藏 Coding Agent" aria-label="显示或隐藏 Coding Agent" @click="$emit('toggle-agent')">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M4.75 5.75h14.5v9.5h-8.1L6.4 18.4v-3.15H4.75z" />
            <path d="M8.5 9.5h.01M12 9.5h.01M15.5 9.5h.01" stroke-width="2.2" />
          </svg>
          <span class="icon-button-label">Agent</span>
        </button>
        <button class="icon-button" type="button" title="设置" aria-label="设置" @click="$emit('open-settings')">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <circle cx="12" cy="12" r="2.4" />
            <path d="M12 4.5v2M12 17.5v2M4.5 12h2M17.5 12h2M6.7 6.7l1.4 1.4M15.9 15.9l1.4 1.4M17.3 6.7l-1.4 1.4M8.1 15.9l-1.4 1.4" />
          </svg>
        </button>
      </template>
      <button v-else class="primary-button" type="button" :disabled="state.busy" @click="openProject">
        打开项目
      </button>
    </div>
  </header>
</template>
