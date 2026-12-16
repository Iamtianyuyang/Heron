<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, ref, watch } from "vue";

type CloseDialogState = "confirm" | "canceling" | "failed";

const props = defineProps<{
  state: CloseDialogState;
  message: string | null;
  error: string | null;
  appRoot: HTMLElement | null;
  retrying?: boolean;
}>();

const emit = defineEmits<{
  cancel: [];
  confirm: [];
  dismiss: [];
  retry: [];
}>();

const dialog = ref<HTMLElement | null>(null);
const safeButton = ref<HTMLButtonElement | null>(null);
const dismissButton = ref<HTMLButtonElement | null>(null);
// The initial focus is programmatic after a mouse click on the title-bar X,
// where :focus-visible may not match. Show the ring once, then drop it on the
// first real interaction so a mouse click leaves no lingering ring.
const initialRing = ref(false);
let previousFocus: HTMLElement | null = null;
let bodyOverflow = "";
let rootOverflow = "";
let previousAriaHidden: string | null = null;
let hadInert = false;

const bodyText = () => {
  if (props.state === "failed") return props.error ?? "退出没有完成，请稍后重试。";
  if (props.state === "canceling") {
    return "正在停止当前工作并确认进程清理，完成后会自动退出。";
  }
  return props.message ?? "取消正在运行的工作并确认清理完成后，Heron 会退出。";
};

const title = () => {
  if (props.state === "failed") return "无法退出 Heron";
  if (props.state === "canceling") return "正在退出 Heron…";
  return "退出 Heron？";
};

function focusForState() {
  if (props.state === "confirm") {
    safeButton.value?.focus();
  } else if (props.state === "failed") {
    dismissButton.value?.focus();
  } else {
    dialog.value?.focus();
  }
}

function trapTab(event: KeyboardEvent) {
  if (!dialog.value) return;
  const buttons = [...dialog.value.querySelectorAll<HTMLButtonElement>("button:not([disabled])")];
  if (buttons.length === 0) {
    event.preventDefault();
    dialog.value.focus();
    return;
  }
  const first = buttons[0];
  const last = buttons[buttons.length - 1];
  if (event.shiftKey && (document.activeElement === first || !dialog.value.contains(document.activeElement))) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && (document.activeElement === last || !dialog.value.contains(document.activeElement))) {
    event.preventDefault();
    first.focus();
  }
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    event.preventDefault();
    if (props.state === "confirm") emit("cancel");
    else if (props.state === "failed") emit("dismiss");
    return;
  }
  if (event.key === "Tab") trapTab(event);
}

function onBackdropClick(event: MouseEvent) {
  if (event.target === event.currentTarget && props.state === "confirm") {
    emit("cancel");
  }
}

onMounted(() => {
  previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  bodyOverflow = document.body.style.overflow;
  rootOverflow = document.documentElement.style.overflow;
  document.body.style.overflow = "hidden";
  document.documentElement.style.overflow = "hidden";
  const root = props.appRoot;
  if (root) {
    previousAriaHidden = root.getAttribute("aria-hidden");
    hadInert = root.hasAttribute("inert");
    root.setAttribute("inert", "");
    root.setAttribute("aria-hidden", "true");
  }
  window.addEventListener("keydown", onKeydown);
  window.addEventListener("pointerdown", dropInitialRing, { once: true });
  void nextTick(() => {
    focusForState();
    initialRing.value = true;
  });
});

function dropInitialRing() {
  initialRing.value = false;
}

onUnmounted(() => {
  window.removeEventListener("keydown", onKeydown);
  window.removeEventListener("pointerdown", dropInitialRing);
  document.body.style.overflow = bodyOverflow;
  document.documentElement.style.overflow = rootOverflow;
  const root = props.appRoot;
  if (root) {
    if (!hadInert) root.removeAttribute("inert");
    if (previousAriaHidden === null) root.removeAttribute("aria-hidden");
    else root.setAttribute("aria-hidden", previousAriaHidden);
  }
  void nextTick(() => {
    if (previousFocus?.isConnected) previousFocus.focus();
  });
});

watch(
  () => props.state,
  () => {
    void nextTick(focusForState);
  },
);
</script>

<template>
  <Teleport to="body">
    <div class="close-overlay" @click="onBackdropClick">
      <section
        ref="dialog"
        class="close-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="close-dialog-title"
        aria-describedby="close-dialog-body"
        :aria-busy="state === 'canceling' ? 'true' : undefined"
        tabindex="-1"
      >
        <header>
          <h1 id="close-dialog-title">{{ title() }}</h1>
        </header>

        <div v-if="state === 'failed'" id="close-dialog-body" class="close-body" role="alert">
          <p class="close-error-title">清理未完成，项目仍被锁定</p>
          <p class="close-error-text">{{ bodyText() }}</p>
        </div>
        <div v-else id="close-dialog-body" class="close-body">
          <p>{{ bodyText() }}</p>
          <div v-if="state === 'canceling'" class="close-progress" role="status" aria-live="polite">
            <span class="close-spinner" aria-hidden="true"></span>
            <span>正在取消并退出…</span>
          </div>
        </div>

        <footer v-if="state !== 'failed'" class="close-actions">
          <button type="button" class="close-danger" :disabled="state === 'canceling'" @click="emit('confirm')">
            取消并退出
          </button>
          <button
            ref="safeButton"
            type="button"
            class="close-safe"
            :class="{ 'has-initial-ring': initialRing }"
            :disabled="state === 'canceling'"
            @click="emit('cancel')"
          >
            继续运行
          </button>
        </footer>
        <footer v-else class="close-actions">
          <button type="button" class="close-danger" :disabled="retrying" @click="emit('retry')">
            {{ retrying ? "正在重试…" : "重试清理" }}
          </button>
          <button ref="dismissButton" type="button" class="close-safe" @click="emit('dismiss')">
            返回应用
          </button>
        </footer>
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.close-overlay {
  position: fixed;
  inset: 0;
  z-index: 1000;
  display: grid;
  place-items: center;
  padding: 16px;
  background: rgb(20 32 38 / 36%);
}

.close-dialog {
  width: min(420px, 100%);
  display: grid;
  gap: 16px;
  padding: 24px;
  border: 1px solid var(--line-strong);
  border-radius: 10px;
  background: var(--canvas);
  color: var(--body);
  box-shadow: 0 16px 48px rgb(20 32 38 / 22%);
  outline: none;
}

.close-dialog:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

header {
  display: grid;
  gap: 8px;
}

.close-eyebrow {
  margin: 0;
  color: var(--muted);
  font-size: var(--type-meta);
  font-weight: 600;
  letter-spacing: 0.08em;
  text-transform: uppercase;
}

h1 {
  margin: 0;
  color: var(--ink-strong);
  font-size: var(--type-heading);
  line-height: 1.3;
}

.close-body {
  display: grid;
  gap: 8px;
  margin: 0;
  color: var(--body);
  font-size: var(--type-label);
  line-height: 1.6;
}

.close-body p {
  margin: 0;
}

.close-error-title {
  color: var(--danger);
  font-weight: 600;
}

.close-error-text {
  color: var(--body);
}

.close-progress {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--accent);
  font-size: var(--type-ui);
}

.close-spinner {
  width: 12px;
  height: 12px;
  flex: none;
  border: 2px solid var(--accent-line);
  border-top-color: var(--accent);
  border-radius: 50%;
  animation: close-spin 0.8s linear infinite;
}

@keyframes close-spin {
  to {
    transform: rotate(360deg);
  }
}

.close-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}

.close-actions button {
  min-width: 96px;
  min-height: 34px;
  padding: 7px 14px;
  border-radius: 6px;
  font: inherit;
  font-size: var(--type-ui);
  cursor: pointer;
}

.close-actions button:disabled {
  cursor: default;
  opacity: 0.55;
}

.close-actions button:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.close-actions button.has-initial-ring {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.close-danger {
  border: 1px solid color-mix(in srgb, var(--danger) 45%, var(--line-strong));
  background: var(--danger-soft);
  color: var(--danger);
}

.close-danger:hover:not(:disabled) {
  border-color: var(--danger);
}

.close-safe {
  border: 1px solid var(--accent);
  background: var(--accent);
  color: #fff;
}

.close-safe:hover:not(:disabled) {
  border-color: var(--accent-strong);
  background: var(--accent-strong);
}

@media (prefers-reduced-motion: reduce) {
  .close-spinner {
    animation: none;
  }
}
</style>
