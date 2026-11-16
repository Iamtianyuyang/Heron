<script setup lang="ts">
// Prompt input follows shadcn-vue AI Elements PromptInput: Enter sends,
// Shift+Enter inserts a newline, and Stop replaces Send while running.
import { nextTick, ref, watch } from "vue";

const props = defineProps<{
  modelValue: string;
  disabled: boolean;
  running: boolean;
  placeholder: string;
  note: string;
}>();

const emit = defineEmits<{
  "update:modelValue": [value: string];
  send: [];
  stop: [];
}>();

const host = ref<HTMLTextAreaElement | null>(null);
const maxHeight = 132;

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
  if (event.key !== "Enter" || event.shiftKey || event.isComposing) {
    return;
  }
  event.preventDefault();
  if (!props.disabled && !props.running) {
    emit("send");
  }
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
      <span class="agent-prompt-note" :title="note">{{ note }}</span>
      <span class="agent-prompt-hint">Enter 发送 · Shift+Enter 换行</span>
      <button
        v-if="running"
        class="secondary-button is-small"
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
        <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M12 19V5M6.5 10.5 12 5l5.5 5.5" />
        </svg>
      </button>
    </div>
  </form>
</template>

<style scoped>
.agent-prompt {
  flex: none;
  margin: 8px;
  padding: 7px;
  border: 1px solid var(--line);
  border-radius: 5px;
  background: var(--canvas);
}

.agent-prompt:focus-within {
  border-color: var(--accent-line);
  box-shadow: 0 0 0 2px rgba(8, 70, 109, 0.06);
}

.agent-prompt-textarea {
  width: 100%;
  min-height: 42px;
  max-height: 132px;
  padding: 1px;
  border: 0;
  outline: none;
  resize: none;
  background: transparent;
  color: var(--ink);
  font-size: 11.5px;
  line-height: 1.55;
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
  padding-top: 5px;
  border-top: 1px solid var(--line);
}

.agent-prompt-note {
  min-width: 0;
  flex: 1;
  overflow: hidden;
  color: var(--muted);
  font-size: 9px;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.agent-prompt-hint {
  flex: none;
  color: var(--faint);
  font-size: 8.5px;
  white-space: nowrap;
}

.agent-prompt-foot .secondary-button,
.agent-prompt-foot .send-button {
  flex: none;
}
</style>
