<script setup lang="ts">
import type { ExplorerCategory } from "./tree";

defineProps<{
  category: ExplorerCategory;
  expanded?: boolean;
}>();
</script>

<template>
  <span class="explorer-icon" :class="`is-${category}`" aria-hidden="true">
    <svg
      v-if="category === 'folder'"
      viewBox="0 0 24 24"
      width="15"
      height="15"
      fill="none"
      stroke="currentColor"
      stroke-width="1.6"
      stroke-linecap="round"
      stroke-linejoin="round"
    >
      <path
        v-if="expanded"
        d="M4 8.5V6.8c0-.7.6-1.3 1.3-1.3h4l1.8 1.8h7.6c.7 0 1.3.6 1.3 1.3v1.4M4 8.5h16l-1.8 9.4c-.1.6-.6 1.1-1.3 1.1H6.2c-.6 0-1.2-.5-1.3-1.1z"
      />
      <path
        v-else
        d="M4 7.3c0-.7.6-1.3 1.3-1.3h4l1.8 1.8h7.6c.7 0 1.3.6 1.3 1.3v8.6c0 .7-.6 1.3-1.3 1.3H5.3c-.7 0-1.3-.6-1.3-1.3z"
      />
    </svg>
    <svg
      v-else-if="category === 'code'"
      viewBox="0 0 24 24"
      width="15"
      height="15"
      fill="none"
      stroke="currentColor"
      stroke-width="1.7"
      stroke-linecap="round"
      stroke-linejoin="round"
    >
      <path d="m9 8.5-4 3.5 4 3.5M15 8.5l4 3.5-4 3.5" />
    </svg>
    <svg
      v-else-if="category === 'doc'"
      viewBox="0 0 24 24"
      width="15"
      height="15"
      fill="none"
      stroke="currentColor"
      stroke-width="1.6"
      stroke-linecap="round"
      stroke-linejoin="round"
    >
      <path d="M6 4.5h8l4 4v11H6z" />
      <path d="M14 4.5v4h4M9 12h6M9 15h6" />
    </svg>
    <svg
      v-else-if="category === 'test'"
      viewBox="0 0 24 24"
      width="15"
      height="15"
      fill="none"
      stroke="currentColor"
      stroke-width="1.6"
      stroke-linecap="round"
      stroke-linejoin="round"
    >
      <path d="M9 4.5h6M10 4.5v5l-4.2 8.2c-.5 1 .2 2.3 1.4 2.3h9.6c1.2 0 1.9-1.3 1.4-2.3L14 9.5v-5" />
      <path d="M8 15h8" />
    </svg>
    <svg
      v-else-if="category === 'experiment'"
      viewBox="0 0 24 24"
      width="15"
      height="15"
      fill="none"
      stroke="currentColor"
      stroke-width="1.6"
      stroke-linecap="round"
      stroke-linejoin="round"
    >
      <circle cx="12" cy="12" r="7.5" />
      <path d="M10.5 9.5l4 2.5-4 2.5z" />
    </svg>
    <svg
      v-else-if="category === 'data'"
      viewBox="0 0 24 24"
      width="15"
      height="15"
      fill="none"
      stroke="currentColor"
      stroke-width="1.6"
      stroke-linecap="round"
      stroke-linejoin="round"
    >
      <ellipse cx="12" cy="6.5" rx="6.5" ry="2.5" />
      <path d="M5.5 6.5v11c0 1.4 2.9 2.5 6.5 2.5s6.5-1.1 6.5-2.5v-11M5.5 12c0 1.4 2.9 2.5 6.5 2.5s6.5-1.1 6.5-2.5" />
    </svg>
    <svg
      v-else
      viewBox="0 0 24 24"
      width="15"
      height="15"
      fill="none"
      stroke="currentColor"
      stroke-width="1.6"
      stroke-linecap="round"
      stroke-linejoin="round"
    >
      <path d="M6 4.5h8l4 4v11H6z" />
      <path d="M14 4.5v4h4" />
      <path v-if="category === 'binary'" d="m9.5 16 5-5" />
    </svg>
  </span>
</template>

<style scoped>
.explorer-icon {
  width: 16px;
  height: 16px;
  display: inline-grid;
  place-items: center;
  flex: none;
  color: var(--muted);
}

.explorer-icon.is-doc {
  color: #64798a;
}

.explorer-icon.is-test {
  color: #6d7f70;
}

.explorer-icon.is-binary {
  color: var(--faint);
}
</style>
