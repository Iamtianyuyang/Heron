<script setup lang="ts">
import { nextTick, ref, watch } from "vue";

const props = defineProps<{
  modelValue: string;
  disabled: boolean;
  running: boolean;
  placeholder: string;
  runtimeLabel: string;
  modelLabel: string;
  reasoningLabel?: string;
  permission: string;
  permissionBusy: boolean;
  configured: boolean;
}>();

const emit = defineEmits<{
  "update:modelValue": [value: string];
  send: [];
  stop: [];
  "open-settings": [
    section?: "connection" | "model" | "reasoning" | "advanced",
  ];
  "update-permission": [permission: string];
}>();

const host = ref<HTMLTextAreaElement | null>(null);
const maxHeight = 140;

function resize() {
  const element = host.value;
  if (!element) {
    return;
  }
  element.style.height = "auto";
  element.style.height = `${Math.min(element.scrollHeight, maxHeight)}px`;
}

function onInput(event: Event) {
  emit("update:modelValue", (event.target as HTMLTextAreaElement).value);
  resize();
}

function onKeydown(event: KeyboardEvent) {
  // WebView2 reports the Enter that commits a Chinese IME composition with
  // isComposing false and keyCode 229, so both checks are needed.
  if (event.key !== "Enter" || event.shiftKey || event.isComposing || event.keyCode === 229) {
    return;
  }
  event.preventDefault();
  if (!props.disabled && !props.running) {
    emit("send");
  }
}

function onPermissionChange(event: Event) {
  emit(
    "update-permission",
    (event.target as HTMLSelectElement).value,
  );
}

watch(
  () => props.modelValue,
  () => {
    void nextTick(resize);
  },
);
</script>

<template>
  <form class="agent-prompt" @submit.prevent="emit('send')">
    <textarea
      ref="host"
      class="agent-prompt-textarea"
      rows="2"
      :value="modelValue"
      :disabled="disabled"
      :placeholder="placeholder"
      aria-label="给 Coding Agent 的消息"
      @input="onInput"
      @keydown="onKeydown"
    />
    <div class="agent-prompt-foot">
      <label
        class="agent-permission"
        :class="`is-${permission}`"
        :title="
          permission === 'auto'
            ? '自动允许 ACP 工具请求；Claude 自动接受编辑；Codex/Pi 使用自身默认'
            : permission === 'readonly'
              ? '拒绝 ACP 工具请求；Codex 只读沙箱；Claude 计划模式；Pi 禁用工具'
              : '逐一确认 ACP 权限请求；本机运行时使用自身默认权限'
        "
      >
        <span class="agent-permission-label">权限</span>
        <select
          :value="permission"
          :disabled="permissionBusy"
          aria-label="Agent 权限设置"
          @change="onPermissionChange"
        >
          <option value="ask">询问</option>
          <option value="auto">自动</option>
          <option value="readonly">只读</option>
        </select>
        <svg viewBox="0 0 24 24" width="9" height="9" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="m6 9 6 6 6-6" />
        </svg>
      </label>
      <div v-if="configured" class="agent-prompt-meta">
        <button
          class="agent-model"
          type="button"
          :title="`${runtimeLabel} · ${modelLabel || '默认模型'} · 修改模型与运行时`"
          @click="emit('open-settings', 'model')"
        >
          <span class="agent-model-dot" aria-hidden="true" />
          <span class="agent-model-name">{{ modelLabel || "默认模型" }}</span>
          <span class="agent-model-runtime">{{ runtimeLabel }}</span>
          <svg viewBox="0 0 24 24" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="m6 9 6 6 6-6" />
          </svg>
        </button>
        <button
          v-if="reasoningLabel"
          class="agent-reasoning"
          type="button"
          :title="`思考强度：${reasoningLabel} · 修改思考强度`"
          @click="emit('open-settings', 'reasoning')"
        >
          <span class="agent-reasoning-label">思考</span>
          <span class="agent-reasoning-value">{{ reasoningLabel }}</span>
        </button>
      </div>
      <button
        v-else
        class="agent-model is-empty"
        type="button"
        @click="emit('open-settings', 'connection')"
      >
        配置本地 Agent
      </button>
      <span class="agent-prompt-spacer" />
      <button
        v-if="running"
        class="secondary-button is-small agent-stop"
        type="button"
        @click="emit('stop')"
      >
        停止
      </button>
      <button
        v-else
        class="send-button"
        type="submit"
        :disabled="disabled || !modelValue.trim()"
        title="发送消息"
        aria-label="发送消息"
      >
        <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M12 19V5M6.5 10.5 12 5l5.5 5.5" />
        </svg>
      </button>
    </div>
  </form>
</template>

<style scoped>
.agent-prompt {
  flex: none;
  container-type: inline-size;
  margin: 10px;
  padding: 9px 10px 8px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--canvas);
  box-shadow: 0 8px 24px rgba(19, 42, 49, 0.06);
  transition:
    border-color 120ms ease-out,
    box-shadow 120ms ease-out;
}

.agent-prompt:focus-within {
  border-color: var(--accent-line);
  box-shadow:
    0 0 0 3px rgba(8, 70, 109, 0.06),
    0 8px 24px rgba(19, 42, 49, 0.06);
}

.agent-prompt-textarea {
  width: 100%;
  min-height: 48px;
  max-height: 140px;
  padding: 1px;
  border: 0;
  outline: none;
  resize: none;
  background: transparent;
  color: var(--ink);
  font-size: var(--type-ui);
  line-height: 1.6;
}

.agent-prompt-textarea::placeholder {
  color: var(--muted);
}

.agent-prompt-textarea:disabled {
  cursor: default;
}

.agent-prompt-foot {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  padding-top: 6px;
}

.agent-prompt-meta {
  display: flex;
  flex: 1 1 0;
  align-items: center;
  gap: 4px;
  min-width: 0;
  overflow: hidden;
}

.agent-model {
  min-width: 0;
  max-width: 68%;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 3px 7px 3px 6px;
  border: 0;
  border-radius: 999px;
  background: var(--shell);
  color: var(--body);
  font: var(--type-meta) var(--mono);
}

.agent-reasoning {
  min-width: 0;
  max-width: 32%;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 3px 6px;
  border: 0;
  border-radius: 999px;
  background: var(--shell);
  color: var(--body);
  font: var(--type-meta) var(--mono);
}

.agent-reasoning:hover {
  background: var(--accent-soft);
  color: var(--accent);
}

.agent-reasoning-label {
  flex: none;
  color: var(--faint);
  font-size: var(--type-meta);
}

.agent-reasoning-value {
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.agent-model:hover {
  background: var(--accent-soft);
  color: var(--accent);
}

.agent-model.is-empty {
  color: var(--accent);
  font-family: var(--sans);
  font-size: var(--type-meta);
}

.agent-model-dot {
  flex: none;
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: var(--accent);
}

.agent-model-name {
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.agent-model-runtime {
  flex: none;
  color: var(--faint);
  font-size: var(--type-meta);
}

.agent-model > svg {
  flex: none;
  color: var(--faint);
}

.agent-prompt-spacer {
  flex: 0 0 0;
}

@container (max-width: 320px) {
  .agent-model-runtime,
  .agent-reasoning-label {
    display: none;
  }
}

.agent-permission {
  flex: none;
  height: 22px;
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 0 6px;
  border-radius: 999px;
  background: var(--shell);
  color: var(--muted);
  font: var(--type-meta) var(--mono);
  cursor: pointer;
}

.agent-permission:hover {
  background: var(--accent-soft);
  color: var(--accent);
}

.agent-permission-label {
  color: var(--faint);
  font-family: var(--sans);
  font-size: var(--type-meta);
}

.agent-permission select {
  appearance: none;
  padding: 0 1px;
  border: 0;
  outline: none;
  background: transparent;
  color: inherit;
  font: inherit;
  cursor: pointer;
}

.agent-permission > svg {
  margin-left: -1px;
  color: var(--faint);
}

.agent-permission.is-auto {
  background: var(--accent-soft);
  color: var(--accent);
}

.agent-permission.is-auto .agent-permission-label {
  color: var(--accent);
  opacity: 0.7;
}

.agent-permission.is-readonly {
  color: var(--body);
}

.agent-permission select:disabled {
  opacity: 0.6;
}

.agent-prompt-foot .secondary-button {
  flex: none;
}

.agent-stop {
  border-radius: 999px;
}

.send-button {
  flex: none;
  width: 28px;
  height: 28px;
  display: grid;
  place-items: center;
  border: 1px solid var(--accent);
  border-radius: 50%;
  background: var(--accent);
  color: #fff;
}

.send-button:hover:not(:disabled) {
  background: var(--accent-strong);
}

.send-button:disabled {
  border-color: var(--line);
  background: var(--shell);
  color: var(--faint);
}
</style>
