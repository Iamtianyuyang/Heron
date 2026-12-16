<script setup lang="ts">
// Conversation behavior follows shadcn-vue AI Elements Conversation:
// follow the live edge unless the reader has scrolled away.
import { nextTick, onBeforeUnmount, onMounted, ref } from "vue";

const scroller = ref<HTMLDivElement | null>(null);
const content = ref<HTMLDivElement | null>(null);
const following = ref(true);
const showJump = ref(false);
const threshold = 48;

let resizeObserver: ResizeObserver | null = null;
let mutationObserver: MutationObserver | null = null;
let frame = 0;

function nearBottom(): boolean {
  const element = scroller.value;
  if (!element) {
    return true;
  }
  return element.scrollHeight - element.scrollTop - element.clientHeight <= threshold;
}

function onScroll() {
  following.value = nearBottom();
  showJump.value = !following.value;
}

function scrollToBottom(smooth = false) {
  const element = scroller.value;
  if (!element) {
    return;
  }
  element.scrollTo({ top: element.scrollHeight, behavior: smooth ? "smooth" : "auto" });
  following.value = true;
  showJump.value = false;
}

function followLiveEdge() {
  if (!following.value) {
    showJump.value = true;
    return;
  }
  if (frame) {
    return;
  }
  frame = window.requestAnimationFrame(() => {
    frame = 0;
    void nextTick(() => {
      const element = scroller.value;
      if (element) {
        element.scrollTop = element.scrollHeight;
      }
    });
  });
}

onMounted(() => {
  const element = content.value;
  if (!element) {
    return;
  }
  resizeObserver = new ResizeObserver(followLiveEdge);
  resizeObserver.observe(element);
  mutationObserver = new MutationObserver(followLiveEdge);
  mutationObserver.observe(element, {
    childList: true,
    subtree: true,
    characterData: true,
  });
  scrollToBottom();
});

onBeforeUnmount(() => {
  resizeObserver?.disconnect();
  mutationObserver?.disconnect();
  if (frame) {
    window.cancelAnimationFrame(frame);
  }
});

defineExpose({ scrollToBottom });
</script>

<template>
  <div class="agent-conversation">
    <div ref="scroller" class="agent-conversation-scroll" @scroll.passive="onScroll">
      <div ref="content" class="agent-conversation-content" role="log" aria-label="Agent 对话记录">
        <slot />
      </div>
    </div>
    <button
      v-if="showJump"
      class="agent-conversation-jump"
      type="button"
      title="滚动到最新消息"
      @click="scrollToBottom(true)"
    >
      回到底部
    </button>
  </div>
</template>

<style scoped>
.agent-conversation {
  position: relative;
  flex: 1;
  min-height: 0;
  display: flex;
}

.agent-conversation-scroll {
  flex: 1;
  min-height: 0;
  overflow: auto;
  overscroll-behavior: contain;
  padding: 14px 12px 8px;
}

.agent-conversation-content {
  min-height: 0;
}

.agent-conversation-jump {
  position: absolute;
  left: 50%;
  bottom: 6px;
  transform: translateX(-50%);
  padding: 3px 9px;
  border: 1px solid var(--line-strong);
  border-radius: 999px;
  background: var(--canvas);
  color: var(--accent);
  font-size: var(--type-meta);
  box-shadow: 0 2px 8px rgba(20, 35, 42, 0.08);
}

.agent-conversation-jump:hover {
  border-color: var(--accent-line);
  background: var(--accent-soft);
}
</style>
