<script lang="ts">
export type ContextMenuEntry =
  | {
      kind?: "action";
      id: string;
      label: string;
      title?: string;
      shortcut?: string;
      disabledReason?: string;
      danger?: boolean;
      select: () => void | Promise<void>;
    }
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

type ContextMenuAction = Extract<ContextMenuEntry, { kind?: "action" }>;

const props = defineProps<{ state: ContextMenuState }>();
const emit = defineEmits<{ close: [] }>();

let menuSequence = 0;
const menuId = `context-menu-${++menuSequence}`;
const menuEl = ref<HTMLElement | null>(null);
const activeItemId = ref<string | null>(null);
const closing = ref(false);
const position = ref({
  left: props.state.anchor.x,
  top: props.state.anchor.y,
});

const actionItems = computed(() => props.state.items.filter(isAction));
const activeIndex = computed(() =>
  actionItems.value.findIndex((item) => item.id === activeItemId.value),
);

function isAction(entry: ContextMenuEntry): entry is ContextMenuAction {
  return entry.kind !== "separator";
}

function reasonId(item: ContextMenuAction): string {
  const index = actionItems.value.findIndex(
    (candidate) => candidate.id === item.id,
  );
  return `${menuId}-${index}-reason`;
}

function actionElements(): HTMLElement[] {
  return [
    ...(menuEl.value?.querySelectorAll<HTMLElement>("[data-context-action]") ??
      []),
  ];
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
  if (item.disabledReason) {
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

function onKeydown(event: KeyboardEvent): void {
  const items = actionItems.value;
  const index = activeIndex.value;

  switch (event.key) {
    case "Escape":
      event.preventDefault();
      event.stopPropagation();
      close(true);
      return;
    case "Tab":
      event.stopPropagation();
      close(false);
      return;
    case "ArrowDown":
      event.preventDefault();
      focusAction(index + 1);
      return;
    case "ArrowUp":
      event.preventDefault();
      focusAction(index - 1);
      return;
    case "Home":
      event.preventDefault();
      focusAction(0);
      return;
    case "End":
      event.preventDefault();
      focusAction(items.length - 1);
      return;
    case "Enter":
    case " ":
      event.preventDefault();
      if (index >= 0) {
        activate(items[index]);
      }
      return;
  }
}

function onPointerDown(event: PointerEvent): void {
  const target = event.target as Node | null;
  if (menuEl.value?.contains(target)) {
    return;
  }
  close(false);
}

function onFocusIn(event: FocusEvent): void {
  const target = event.target as Node | null;
  if (menuEl.value?.contains(target)) {
    return;
  }
  close(false);
}

function onScroll(event: Event): void {
  const target = event.target;
  if (target instanceof Node && menuEl.value?.contains(target)) {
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
          @click="activate(item)"
          @focus="activeItemId = item.id"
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
      </template>
    </div>
  </Teleport>
</template>

<style scoped>
.context-menu {
  position: fixed;
  z-index: 80;
  min-width: 188px;
  max-width: min(288px, calc(100vw - 16px));
  max-height: calc(100vh - 16px);
  overflow-y: auto;
  padding: 4px 0;
  border: 1px solid var(--line-strong);
  border-radius: 8px;
  background: var(--canvas);
  box-shadow: 0 8px 24px rgb(0 0 0 / 12%);
  color: var(--ink);
  outline: none;
}

.context-menu-item {
  width: calc(100% - 8px);
  min-height: 28px;
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  column-gap: 18px;
  row-gap: 1px;
  margin: 0 4px;
  padding: 4px 8px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--ink);
  font: inherit;
  font-size: 12.5px;
  text-align: left;
  cursor: default;
}

.context-menu-item:hover,
.context-menu-item:focus-visible {
  background: var(--accent-soft);
  color: var(--accent);
  outline: none;
}

.context-menu-item.is-disabled {
  color: var(--muted);
}

.context-menu-item.is-disabled:hover,
.context-menu-item.is-disabled:focus-visible {
  background: var(--shell);
  color: var(--muted);
}

.context-menu-item.is-danger {
  color: var(--danger);
}

.context-menu-item.is-danger:hover,
.context-menu-item.is-danger:focus-visible {
  background: var(--danger-soft);
  color: var(--danger);
}

.context-menu-label {
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.context-menu-shortcut {
  color: var(--faint);
  font: 10px var(--mono);
  white-space: nowrap;
}

.context-menu-reason {
  grid-column: 1 / -1;
  color: var(--danger);
  font-size: 10.5px;
  line-height: 1.35;
}

.context-menu-item.is-disabled .context-menu-reason {
  color: var(--muted);
}

.context-menu-separator {
  height: 1px;
  margin: 4px 8px;
  background: var(--line);
}
</style>
