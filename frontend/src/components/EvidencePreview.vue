<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";

defineProps<{ path: string; base64: string; mime: string }>();
const emit = defineEmits<{ close: [] }>();
const closeButton = ref<HTMLButtonElement | null>(null);

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    event.preventDefault();
    emit("close");
  }
}

onMounted(() => {
  window.addEventListener("keydown", onKeydown);
  closeButton.value?.focus();
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKeydown);
});
</script>

<template>
  <Teleport to="body">
    <div class="evidence-preview-backdrop" @mousedown.self="emit('close')">
      <figure
        class="evidence-preview"
        role="dialog"
        aria-modal="true"
        :aria-label="`证据预览：${path}`"
      >
        <header class="evidence-preview-header">
          <span :title="path">{{ path }}</span>
          <button
            ref="closeButton"
            class="region-dialog-close"
            type="button"
            aria-label="关闭证据预览"
            @click="emit('close')"
          >
            ×
          </button>
        </header>
        <img :src="`data:${mime};base64,${base64}`" :alt="path" />
      </figure>
    </div>
  </Teleport>
</template>

<style scoped>
.evidence-preview-backdrop {
  position: fixed;
  inset: 0;
  z-index: 60;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgb(20 32 38 / 45%);
}

.evidence-preview {
  display: flex;
  flex-direction: column;
  max-width: min(92vw, 1100px);
  max-height: 88vh;
  margin: 0;
  overflow: hidden;
  border: 1px solid var(--line-strong);
  border-radius: 10px;
  background: var(--canvas);
}

.evidence-preview-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 8px 12px;
  border-bottom: 1px solid var(--line);
  color: var(--muted);
  font-size: var(--type-meta);
}

.evidence-preview-header span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.evidence-preview img {
  max-width: 100%;
  max-height: calc(88vh - 40px);
  object-fit: contain;
  background: var(--shell);
}
</style>
