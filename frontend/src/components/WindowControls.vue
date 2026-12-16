<script setup lang="ts">
import { useWindowChrome } from "../composables/useWindowChrome";

const { maximized, minimize, toggle, close } = useWindowChrome();
</script>

<template>
  <div class="window-controls" role="group" aria-label="窗口控制" @dblclick.stop>
    <button type="button" class="window-control" aria-label="最小化窗口" title="最小化"
      @click="minimize">
      <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M1 5h8" /></svg>
    </button>
    <button type="button" class="window-control" :aria-label="maximized ? '还原窗口' : '最大化窗口'"
      :title="maximized ? '还原' : '最大化'" @click="toggle">
      <svg v-if="maximized" viewBox="0 0 10 10" aria-hidden="true">
        <rect x="2.3" y="3.3" width="5.4" height="5.4" rx=".5" />
        <path d="M3.6 3V1.3h5.1v5.1H7.2" />
      </svg>
      <svg v-else viewBox="0 0 10 10" aria-hidden="true">
        <rect x="1.2" y="1.2" width="7.6" height="7.6" rx=".6" />
      </svg>
    </button>
    <button type="button" class="window-control is-close" aria-label="关闭窗口" title="关闭"
      @click="close">
      <svg viewBox="0 0 10 10" aria-hidden="true"><path d="m1.5 1.5 7 7m0-7-7 7" /></svg>
    </button>
  </div>
</template>

<style scoped>
.window-controls {
  flex: none;
  height: var(--window-control-height, 100%);
  display: flex;
  align-items: stretch;
  align-self: stretch;
  user-select: none;
}

.window-control {
  width: var(--window-control-width, 44px);
  height: 100%;
  min-height: 28px;
  display: grid;
  place-items: center;
  flex: none;
  padding: 0;
  border: 0;
  border-radius: 0;
  background: transparent;
  color: var(--muted);
  cursor: default;
  transition:
    transform var(--duration-tap) var(--ease-settle),
    background-color var(--duration-tap) ease,
    color var(--duration-tap) ease;
}

@media (hover: hover) and (pointer: fine) {
  .window-control:hover {
    background: var(--shell);
    color: var(--ink);
  }

  .window-control.is-close:hover {
    background: #e81123;
    color: #fff;
  }
}

.window-control:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: -2px;
}

.window-control.is-close:active {
  background: #c50f1f;
  color: #fff;
}

.window-control svg {
  width: 10px;
  height: 10px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1;
  stroke-linecap: round;
  stroke-linejoin: round;
}

@media (prefers-reduced-motion: no-preference) {
  .window-control:active {
    transform: scale(0.94);
  }
}

@media (prefers-reduced-motion: reduce) {
  .window-control:active {
    transform: none;
  }
}
</style>
