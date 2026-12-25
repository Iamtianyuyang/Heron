<script setup lang="ts">
import logo from "../../../assets/brand/icons/logo-128.png";
import {
  computed,
  inject,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
} from "vue";
import { NavigationKey } from "../composables/useNavigation";
import { WorkspaceKey } from "../composables/useWorkspace";
import PrimaryNav from "./PrimaryNav.vue";
import WindowControls from "./WindowControls.vue";

const props = defineProps<{
  legacyExperiments?: boolean;
}>();

const emit = defineEmits<{
  "toggle-nav": [];
  "toggle-agent": [];
  "open-search": [];
  "open-papers": [];
  "open-study": [];
  "open-settings": [];
  "reset-layout": [];
}>();

const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const history = navigation?.history;
const { state } = workspace;
const navigationVisible = navigation.navigationVisible;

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

function openCards() {
  window.dispatchEvent(new Event("heron-open-cards"));
}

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
  <header class="app-bar" :class="{ 'has-navigation': state.project && navigationVisible }"
    data-tauri-drag-region>
    <div class="desk-brand" data-tauri-drag-region>
      <div class="brand-lockup" data-tauri-drag-region>
        <img class="brand-mark" :src="logo" width="32" height="32" alt="" data-tauri-drag-region />
        <span class="brand-name" data-tauri-drag-region>Heron</span>
      </div>
      <div v-if="!props.legacyExperiments && state.project && history" class="reading-history" role="group" aria-label="阅读位置历史">
        <button type="button" class="icon-button" title="后退到上一个阅读位置 · Alt+←"
          aria-label="阅读后退" aria-keyshortcuts="Alt+ArrowLeft"
          :disabled="!history.back || history.restoring" @click="history.go(-1)">
          <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M4 10h12M9 5l-5 5 5 5"/></svg>
        </button>
        <button type="button" class="icon-button" title="前进到下一个阅读位置 · Alt+→"
          aria-label="阅读前进" aria-keyshortcuts="Alt+ArrowRight"
          :disabled="!history.forward || history.restoring" @click="history.go(1)">
          <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M4 10h12M11 5l5 5-5 5"/></svg>
        </button>
      </div>
      <button v-if="state.project"
        class="icon-button desk-toggle has-label"
        type="button"
        title="显示或隐藏项目导航 (Ctrl+B)"
        aria-label="显示或隐藏项目导航"
        aria-controls="desk-library"
        aria-keyshortcuts="Control+b Meta+b"
        :aria-pressed="navigationVisible"
        :aria-expanded="navigationVisible"
        @click="$emit('toggle-nav')"
      >
        <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.4" aria-hidden="true">
          <rect x="2" y="3" width="16" height="14" rx="2" />
          <path d="M7.5 3v14" />
          <path v-if="navigationVisible" d="M3 4h4v12H3z" fill="currentColor" opacity=".2" stroke="none" />
        </svg>
        <span class="icon-button-label">目录</span>
      </button>
    </div>
    <div class="app-bar-left" data-tauri-drag-region>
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
            <svg width="16" height="16" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" aria-hidden="true">
              <path d="M2 5q0-1.5 1.5-1.5H8l2 2h6.5Q18 5.5 18 7v8q0 1.5-1.5 1.5h-13Q2 16.5 2 15zM2 8h16"/>
            </svg>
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

    <div class="app-bar-center" data-tauri-drag-region>
      <PrimaryNav v-if="props.legacyExperiments && state.project" />
      <button v-else-if="!props.legacyExperiments && state.project" type="button" class="desk-search" aria-label="搜索项目文件"
        aria-keyshortcuts="Control+Shift+F Meta+Shift+F" title="搜索论文、代码和卡片 · Ctrl+Shift+F" @click="$emit('open-search')">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><circle cx="10" cy="10" r="6"/><path d="m15 15 5 5"/></svg>
        搜索项目 <kbd>Ctrl Shift F</kbd>
      </button>
    </div>

    <div class="app-bar-right" data-tauri-drag-region>
      <template v-if="state.project">
        <template v-if="props.legacyExperiments">
          <button class="icon-button" type="button" title="搜索项目文件 (Ctrl+K)" aria-label="搜索项目文件"
            @click="$emit('open-search')">
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true">
              <circle cx="10.5" cy="10.5" r="5.5" />
              <path d="m15 15 4 4" />
            </svg>
          </button>
          <button class="icon-button has-label" type="button" title="显示或隐藏 Coding Agent"
            aria-label="显示或隐藏 Coding Agent" @click="$emit('toggle-agent')">
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M4.75 5.75h14.5v9.5h-8.1L6.4 18.4v-3.15H4.75z" />
              <path d="M8.5 9.5h.01M12 9.5h.01M15.5 9.5h.01" stroke-width="2.2" />
            </svg>
            <span class="icon-button-label">Agent</span>
          </button>
          <button class="icon-button" type="button" title="设置" aria-label="设置"
            @click="$emit('open-settings')">
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="12" cy="12" r="2.4" />
              <path d="M12 4.5v2M12 17.5v2M4.5 12h2M17.5 12h2M6.7 6.7l1.4 1.4M15.9 15.9l1.4 1.4M17.3 6.7l-1.4 1.4M8.1 15.9l-1.4 1.4" />
            </svg>
          </button>
        </template>
        <template v-else>
          <button class="desk-papers" type="button" @click="$emit('open-papers')">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 4v16M8 4v16m4-16v16m3-15 5 14"/></svg>
            论文库
          </button>
          <button class="desk-papers desk-study" type="button" @click="$emit('open-study')">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 3h12a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5zm4 0v18m3-13h4m-4 4h3"/></svg>
            研究
          </button>
          <button class="desk-cards" type="button" @click="openCards">
            <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true"><rect x="6" y="4" width="15" height="14" rx="2"/><path d="M3 8v11a2 2 0 0 0 2 2h12M10 9h7m-7 4h4"/></svg>
            我的卡片
          </button>
        </template>
      </template>
      <button v-if="!state.project" class="primary-button" type="button" :disabled="state.busy" @click="openProject">
        打开项目
      </button>
      <WindowControls />
    </div>
  </header>
</template>
