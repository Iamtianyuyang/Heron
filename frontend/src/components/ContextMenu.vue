<script lang="ts">
export interface ContextMenuAction {
  kind?: "action";
  id: string;
  label: string;
  title?: string;
  shortcut?: string;
  disabledReason?: string;
  danger?: boolean;
  /** Nested actions open a keyboard- and pointer-accessible submenu. */
  children?: ContextMenuAction[];
  select?: () => void | Promise<void>;
}

export type ContextMenuEntry =
  | ContextMenuAction
  | { kind: "separator"; id: string };

export interface ContextMenuState {
  anchor: { x: number; y: number };
  items: ContextMenuEntry[];
  returnFocus: HTMLElement | null;
  ariaLabel: string;
  restoreSelection?: () => void;
}
</script>

<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
} from "vue";

const props = defineProps<{ state: ContextMenuState }>();
const emit = defineEmits<{ close: [] }>();

const SUBMENU_OPEN_DELAY = 120;
const SUBMENU_CLOSE_DELAY = 180;

let menuSequence = 0;
const menuId = `context-menu-${++menuSequence}`;
const menuEl = ref<HTMLElement | null>(null);
const submenuEl = ref<HTMLElement | null>(null);
const activeItemId = ref<string | null>(null);
const activeSubmenuId = ref<string | null>(null);
const closing = ref(false);
const position = ref({
  left: props.state.anchor.x,
  top: props.state.anchor.y,
});
const submenu = ref<{ parentId: string; left: number; top: number } | null>(
  null,
);
let openTimer: number | undefined;
let closeTimer: number | undefined;

const actionItems = computed(() => props.state.items.filter(isAction));
const activeIndex = computed(() =>
  actionItems.value.findIndex((item) => item.id === activeItemId.value),
);
const submenuParent = computed(
  () =>
    actionItems.value.find((item) => item.id === submenu.value?.parentId) ??
    null,
);
const submenuItems = computed(() => submenuParent.value?.children ?? []);

function isAction(entry: ContextMenuEntry): entry is ContextMenuAction {
  return entry.kind !== "separator";
}

function hasChildren(item: ContextMenuAction): boolean {
  return Boolean(item.children?.length);
}

function reasonId(item: ContextMenuAction): string {
  return `${menuId}-${item.id.replace(/[^a-zA-Z0-9_-]/g, "-")}-reason`;
}

function actionElements(): HTMLElement[] {
  return [
    ...(menuEl.value?.querySelectorAll<HTMLElement>("[data-context-action]") ??
      []),
  ];
}

function submenuElements(): HTMLElement[] {
  return [
    ...(submenuEl.value?.querySelectorAll<HTMLElement>(
      "[data-context-subaction]",
    ) ?? []),
  ];
}

function clearTimers(): void {
  if (openTimer !== undefined) {
    window.clearTimeout(openTimer);
    openTimer = undefined;
  }
  if (closeTimer !== undefined) {
    window.clearTimeout(closeTimer);
    closeTimer = undefined;
  }
}

function focusAction(index: number): void {
  const items = actionItems.value;
  if (items.length === 0) {
    menuEl.value?.focus();
    activeItemId.value = null;
    return;
  }
  const bounded = ((index % items.length) + items.length) % items.length;
  activeItemId.value = items[bounded].id;
  actionElements()[bounded]?.focus();
}

function focusFirstAction(): void {
  focusAction(0);
}

function focusSubmenuAction(index: number): void {
  const items = submenuItems.value;
  if (items.length === 0) {
    submenuEl.value?.focus();
    activeSubmenuId.value = null;
    return;
  }
  const bounded = ((index % items.length) + items.length) % items.length;
  activeSubmenuId.value = items[bounded].id;
  submenuElements()[bounded]?.focus();
}

function submenuActiveIndex(): number {
  return submenuItems.value.findIndex(
    (item) => item.id === activeSubmenuId.value,
  );
}

function parentElement(parentId: string): HTMLElement | null {
  return (
    actionElements().find(
      (element) => element.dataset.actionId === parentId,
    ) ?? null
  );
}

function placeMenu(): void {
  const element = menuEl.value;
  if (!element) {
    return;
  }
  const bounds = element.getBoundingClientRect();
  const { x, y } = props.state.anchor;
  const margin = 8;
  const viewportWidth = window.innerWidth;
  const viewportHeight = window.innerHeight;
  let left = x;
  let top = y;

  if (left + bounds.width > viewportWidth - margin) {
    left = x - bounds.width;
  }
  if (top + bounds.height > viewportHeight - margin) {
    top = y - bounds.height;
  }

  left = Math.min(
    Math.max(left, margin),
    Math.max(margin, viewportWidth - bounds.width - margin),
  );
  top = Math.min(
    Math.max(top, margin),
    Math.max(margin, viewportHeight - bounds.height - margin),
  );
  position.value = { left, top };
}

/** Keep the submenu inside the viewport; flip to the parent's left when needed. */
function placeSubmenu(parent: HTMLElement): void {
  const element = submenuEl.value;
  if (!element || !submenu.value) {
    return;
  }
  const parentBounds = parent.getBoundingClientRect();
  const bounds = element.getBoundingClientRect();
  const margin = 8;
  let left = parentBounds.right + 2;
  if (left + bounds.width > window.innerWidth - margin) {
    left = parentBounds.left - bounds.width - 2;
  }
  left = Math.min(
    Math.max(left, margin),
    Math.max(margin, window.innerWidth - bounds.width - margin),
  );
  const top = Math.min(
    Math.max(parentBounds.top - 4, margin),
    Math.max(margin, window.innerHeight - bounds.height - margin),
  );
  submenu.value = { ...submenu.value, left, top };
}

function openSubmenu(item: ContextMenuAction, focusFirst: boolean): void {
  if (!hasChildren(item) || item.disabledReason) {
    return;
  }
  clearTimers();
  if (submenu.value?.parentId === item.id) {
    if (focusFirst) {
      focusSubmenuAction(0);
    }
    return;
  }
  submenu.value = { parentId: item.id, left: 0, top: 0 };
  activeSubmenuId.value = null;
  void nextTick(() => {
    const parent = parentElement(item.id);
    if (!parent || !submenuEl.value || submenu.value?.parentId !== item.id) {
      return;
    }
    placeSubmenu(parent);
    if (focusFirst) {
      focusSubmenuAction(0);
    }
  });
}

function closeSubmenu(restoreParentFocus: boolean): void {
  const parentId = submenu.value?.parentId ?? null;
  clearTimers();
  submenu.value = null;
  activeSubmenuId.value = null;
  if (restoreParentFocus && parentId) {
    activeItemId.value = parentId;
    parentElement(parentId)?.focus();
  }
}

function scheduleSubmenuClose(): void {
  clearTimers();
  closeTimer = window.setTimeout(() => {
    if (submenuEl.value?.matches(":hover")) {
      return;
    }
    closeSubmenu(false);
  }, SUBMENU_CLOSE_DELAY);
}

function onItemHover(item: ContextMenuAction): void {
  clearTimers();
  if (hasChildren(item) && !item.disabledReason) {
    openTimer = window.setTimeout(
      () => openSubmenu(item, false),
      SUBMENU_OPEN_DELAY,
    );
    return;
  }
  if (submenu.value) {
    scheduleSubmenuClose();
  }
}

function onItemLeave(item: ContextMenuAction): void {
  if (!hasChildren(item)) {
    return;
  }
  clearTimers();
  if (submenu.value?.parentId === item.id) {
    scheduleSubmenuClose();
  }
}

function openNow(): void {
  void nextTick(() => {
    focusFirstAction();
    placeMenu();
    props.state.restoreSelection?.();
  });
}

function close(restoreFocus: boolean): void {
  if (closing.value) {
    return;
  }
  closing.value = true;
  clearTimers();
  submenu.value = null;
  activeSubmenuId.value = null;
  if (restoreFocus) {
    const target = props.state.returnFocus;
    if (target?.isConnected) {
      target.focus();
    }
    props.state.restoreSelection?.();
  }
  emit("close");
}

function activate(item: ContextMenuAction): void {
  if (item.disabledReason || !item.select) {
    return;
  }
  let result: void | Promise<void>;
  try {
    result = item.select();
  } catch {
    close(true);
    return;
  }
  void Promise.resolve(result).catch(() => undefined);
  close(true);
}

function onItemClick(item: ContextMenuAction): void {
  if (hasChildren(item) && !item.disabledReason) {
    openSubmenu(item, false);
    return;
  }
  activate(item);
}

function onKeydown(event: KeyboardEvent): void {
  const items = actionItems.value;
  const index = activeIndex.value;

  switch (event.key) {
    case "Escape":
      event.preventDefault();
      event.stopPropagation();
      if (submenu.value) {
        closeSubmenu(true);
      } else {
        close(true);
      }
      return;
    case "Tab":
      event.stopPropagation();
      close(false);
      return;
    case "ArrowDown":
      event.preventDefault();
      closeSubmenu(false);
      focusAction(index + 1);
      return;
    case "ArrowUp":
      event.preventDefault();
      closeSubmenu(false);
      focusAction(index - 1);
      return;
    case "Home":
      event.preventDefault();
      closeSubmenu(false);
      focusAction(0);
      return;
    case "End":
      event.preventDefault();
      closeSubmenu(false);
      focusAction(items.length - 1);
      return;
    case "ArrowRight":
      if (index >= 0 && hasChildren(items[index]) && !items[index].disabledReason) {
        event.preventDefault();
        openSubmenu(items[index], true);
      }
      return;
    case "ArrowLeft":
      if (submenu.value) {
        event.preventDefault();
        closeSubmenu(true);
      }
      return;
    case "Enter":
    case " ":
      event.preventDefault();
      if (index >= 0) {
        if (hasChildren(items[index]) && !items[index].disabledReason) {
          openSubmenu(items[index], true);
        } else {
          activate(items[index]);
        }
      }
      return;
  }
}

function onSubmenuKeydown(event: KeyboardEvent): void {
  const index = submenuActiveIndex();
  switch (event.key) {
    case "Escape":
    case "ArrowLeft":
      event.preventDefault();
      event.stopPropagation();
      closeSubmenu(true);
      return;
    case "Tab":
      event.stopPropagation();
      close(false);
      return;
    case "ArrowDown":
      event.preventDefault();
      focusSubmenuAction(index + 1);
      return;
    case "ArrowUp":
      event.preventDefault();
      focusSubmenuAction(index - 1);
      return;
    case "Home":
      event.preventDefault();
      focusSubmenuAction(0);
      return;
    case "End":
      event.preventDefault();
      focusSubmenuAction(submenuItems.value.length - 1);
      return;
    case "Enter":
    case " ":
      event.preventDefault();
      if (index >= 0) {
        activate(submenuItems.value[index]);
      }
      return;
  }
}

function insideMenus(target: Node | null): boolean {
  return Boolean(
    target &&
      (menuEl.value?.contains(target) || submenuEl.value?.contains(target)),
  );
}

function onPointerDown(event: PointerEvent): void {
  if (insideMenus(event.target as Node | null)) {
    return;
  }
  close(false);
}

function onFocusIn(event: FocusEvent): void {
  if (insideMenus(event.target as Node | null)) {
    return;
  }
  close(false);
}

function onScroll(event: Event): void {
  const target = event.target;
  if (target instanceof Node && insideMenus(target)) {
    return;
  }
  close(false);
}

function onResize(): void {
  close(false);
}

function onWindowBlur(): void {
  close(false);
}

watch(
  () => props.state,
  () => {
    closing.value = false;
    activeItemId.value = null;
    activeSubmenuId.value = null;
    submenu.value = null;
    clearTimers();
    position.value = {
      left: props.state.anchor.x,
      top: props.state.anchor.y,
    };
    openNow();
  },
);

onMounted(() => {
  document.addEventListener("pointerdown", onPointerDown, true);
  document.addEventListener("focusin", onFocusIn, true);
  window.addEventListener("scroll", onScroll, true);
  window.addEventListener("resize", onResize);
  window.addEventListener("blur", onWindowBlur);
  openNow();
});

onBeforeUnmount(() => {
  clearTimers();
  document.removeEventListener("pointerdown", onPointerDown, true);
  document.removeEventListener("focusin", onFocusIn, true);
  window.removeEventListener("scroll", onScroll, true);
  window.removeEventListener("resize", onResize);
  window.removeEventListener("blur", onWindowBlur);
});
</script>

<template>
  <Teleport to="body">
    <div
      ref="menuEl"
      class="context-menu"
      role="menu"
      :aria-label="state.ariaLabel"
      tabindex="-1"
      :style="{ left: `${position.left}px`, top: `${position.top}px` }"
      @keydown="onKeydown"
      @contextmenu.prevent.stop
    >
      <template v-for="item in state.items" :key="item.id">
        <div
          v-if="!isAction(item)"
          class="context-menu-separator"
          role="separator"
        />
        <button
          v-else
          class="context-menu-item"
          :class="{
            'is-danger': item.danger,
            'is-disabled': Boolean(item.disabledReason),
            'has-submenu': hasChildren(item),
            'is-expanded': submenu?.parentId === item.id,
          }"
          type="button"
          role="menuitem"
          data-context-action
          :data-action-id="item.id"
          :aria-label="item.label"
          :title="item.title"
          :tabindex="item.id === activeItemId ? 0 : -1"
          :aria-disabled="item.disabledReason ? 'true' : undefined"
          :aria-describedby="
            item.disabledReason ? reasonId(item) : undefined
          "
          :aria-haspopup="hasChildren(item) ? 'menu' : undefined"
          :aria-expanded="
            hasChildren(item) ? submenu?.parentId === item.id : undefined
          "
          @click="onItemClick(item)"
          @pointerenter="onItemHover(item)"
          @pointerleave="onItemLeave(item)"
          @focus="activeItemId = item.id"
        >
          <span class="context-menu-label">{{ item.label }}</span>
          <span
            v-if="hasChildren(item)"
            class="context-menu-chevron"
            aria-hidden="true"
          >
            ›
          </span>
          <span
            v-else-if="item.shortcut"
            class="context-menu-shortcut"
            aria-hidden="true"
          >
            {{ item.shortcut }}
          </span>
          <span
            v-if="item.disabledReason"
            :id="reasonId(item)"
            class="context-menu-reason"
          >
            {{ item.disabledReason }}
          </span>
        </button>
      </template>
    </div>
    <div
      v-if="submenu && submenuParent"
      ref="submenuEl"
      class="context-menu context-submenu"
      :class="{ 'is-positioned': submenu.left !== 0 || submenu.top !== 0 }"
      role="menu"
      :aria-label="submenuParent.label"
      tabindex="-1"
      :style="{ left: `${submenu.left}px`, top: `${submenu.top}px` }"
      @keydown="onSubmenuKeydown"
      @pointerenter="clearTimers"
      @pointerleave="scheduleSubmenuClose"
      @contextmenu.prevent.stop
    >
      <button
        v-for="item in submenuItems"
        :key="item.id"
        class="context-menu-item"
        :class="{
          'is-danger': item.danger,
          'is-disabled': Boolean(item.disabledReason),
        }"
        type="button"
        role="menuitem"
        data-context-subaction
        :data-action-id="item.id"
        :aria-label="item.label"
        :title="item.title"
        :tabindex="item.id === activeSubmenuId ? 0 : -1"
        :aria-disabled="item.disabledReason ? 'true' : undefined"
        :aria-describedby="
          item.disabledReason ? reasonId(item) : undefined
        "
        @click="activate(item)"
        @focus="activeSubmenuId = item.id"
      >
        <span class="context-menu-label">{{ item.label }}</span>
        <span
          v-if="item.shortcut"
          class="context-menu-shortcut"
          aria-hidden="true"
        >
          {{ item.shortcut }}
        </span>
        <span
          v-if="item.disabledReason"
          :id="reasonId(item)"
          class="context-menu-reason"
        >
          {{ item.disabledReason }}
        </span>
      </button>
    </div>
  </Teleport>
</template>

<style scoped>
.context-menu {
  position: fixed;
  z-index: 80;
  min-width: 196px;
  max-width: min(300px, calc(100vw - 16px));
  max-height: calc(100vh - 16px);
  overflow-y: auto;
  padding: 6px;
  border: 1px solid var(--line);
  border-radius: 8px;
  background: var(--surface, var(--canvas));
  box-shadow: var(--shadow-float, 0 4px 14px rgb(18 22 30 / 8%));
  color: var(--ink);
  outline: none;
}

.context-submenu {
  z-index: 81;
  min-width: 208px;
  max-width: min(320px, calc(100vw - 16px));
}

.context-submenu:not(.is-positioned) {
  visibility: hidden;
}

.context-menu-item {
  width: 100%;
  min-height: 32px;
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  column-gap: 18px;
  row-gap: 1px;
  margin: 0;
  padding: 5px 10px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--ink);
  font: inherit;
  font-size: var(--type-ui);
  text-align: left;
  cursor: default;
}

.context-menu-item:hover,
.context-menu-item:focus-visible,
.context-menu-item.is-expanded {
  background: var(--accent-soft);
  color: var(--accent-strong, var(--accent));
  outline: none;
}

.context-menu-item.is-disabled {
  color: var(--muted);
  opacity: 0.45;
}

.context-menu-item.is-disabled:hover,
.context-menu-item.is-disabled:focus-visible {
  background: transparent;
  color: var(--muted);
}

.context-menu-item.is-danger {
  color: var(--danger);
}

.context-menu-item.is-danger:hover,
.context-menu-item.is-danger:focus-visible {
  background: var(--shell);
  color: var(--danger);
}

.context-menu-label {
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.context-menu-chevron {
  color: var(--faint);
  font-size: var(--type-label);
  line-height: 1;
  white-space: nowrap;
}

.context-menu-shortcut {
  color: var(--faint);
  font: var(--type-meta) var(--mono);
  white-space: nowrap;
}

.context-menu-reason {
  grid-column: 1 / -1;
  color: var(--ink-2, var(--muted));
  font-size: var(--type-meta);
  line-height: 1.35;
}

.context-menu-item.is-disabled .context-menu-reason {
  color: var(--muted);
}

.context-menu-separator {
  height: 1px;
  margin: 5px 8px;
  background: var(--line);
}
</style>
