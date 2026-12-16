<script setup lang="ts">
import type { PermissionRequest } from "../../lib/types";

defineProps<{
  request: PermissionRequest;
  busy: boolean;
}>();

const emit = defineEmits<{
  respond: [optionId: string];
}>();

function tone(kind: string): "allow" | "reject" | "other" {
  if (kind.startsWith("allow")) {
    return "allow";
  }
  if (kind.startsWith("reject")) {
    return "reject";
  }
  return "other";
}
</script>

<template>
  <div class="agent-confirmation" role="alertdialog" :aria-label="`需要授权：${request.title}`">
    <div class="agent-confirmation-head">
      <span class="agent-confirmation-icon" aria-hidden="true">
        <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
          <path d="M12 4.5 20 19H4z" />
          <path d="M12 9.5v4M12 16.3h.01" />
        </svg>
      </span>
      <span>需要授权</span>
    </div>
    <p class="agent-confirmation-title" :title="request.title">{{ request.title }}</p>
    <p class="agent-confirmation-copy">
      Agent 请求在项目目录内执行操作。未响应会在 120 秒后被拒绝。
    </p>
    <div v-if="request.options.length" class="agent-confirmation-options">
      <button
        v-for="option in request.options"
        :key="option.optionId"
        class="agent-confirmation-option"
        :class="`is-${tone(option.kind)}`"
        type="button"
        :disabled="busy"
        :title="`${option.name} (${option.kind || '未标注类型'})`"
        @click="emit('respond', option.optionId)"
      >
        <span>{{ option.name }}</span>
        <small>{{ option.kind || "未标注" }}</small>
      </button>
    </div>
    <p v-else class="agent-confirmation-copy">
      适配器没有提供可选项；不响应会在超时后被拒绝。
    </p>
  </div>
</template>

<style scoped>
.agent-confirmation {
  margin: 10px 0;
  padding: 10px;
  border: 1px solid #e3c9c3;
  border-radius: 8px;
  background: #fbf6f5;
}

.agent-confirmation-head {
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--danger);
  font-size: var(--type-meta);
  font-weight: 650;
}

.agent-confirmation-icon {
  width: 22px;
  height: 22px;
  display: grid;
  place-items: center;
  border-radius: 6px;
  background: #f5e8e5;
}

.agent-confirmation-title {
  margin: 7px 0 3px;
  color: var(--ink);
  font-size: var(--type-meta);
  font-weight: 600;
  overflow-wrap: anywhere;
}

.agent-confirmation-copy {
  margin: 0 0 8px;
  color: #6a4a44;
  font-size: var(--type-meta);
  line-height: 1.5;
}

.agent-confirmation-options {
  display: grid;
  gap: 6px;
}

.agent-confirmation-option {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 7px 9px;
  border: 1px solid var(--line-strong);
  border-radius: 6px;
  background: var(--canvas);
  color: var(--body);
  font-size: var(--type-meta);
  text-align: left;
}

.agent-confirmation-option small {
  color: var(--faint);
  font: var(--type-meta) var(--mono);
}

.agent-confirmation-option:hover:not(:disabled) {
  border-color: var(--accent-line);
  background: var(--accent-soft);
}

.agent-confirmation-option.is-allow {
  border-color: var(--accent);
  background: var(--accent);
  color: #fff;
}

.agent-confirmation-option.is-allow small {
  color: rgba(255, 255, 255, 0.72);
}

.agent-confirmation-option.is-allow:hover:not(:disabled) {
  border-color: var(--accent-strong);
  background: var(--accent-strong);
}

.agent-confirmation-option.is-reject {
  border-color: #e3c9c3;
  color: var(--danger);
}

.agent-confirmation-option.is-reject:hover:not(:disabled) {
  border-color: var(--danger);
  background: var(--danger-soft);
}
</style>
