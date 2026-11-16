<script setup lang="ts">
import { ref } from "vue";

const expanded = ref(false);
</script>

<template>
  <section class="output-drawer" :class="{ 'is-open': expanded }" aria-label="实验输出">
    <button
      class="output-drawer-bar"
      type="button"
      :aria-expanded="expanded"
      @click="expanded = !expanded"
    >
      <span class="output-drawer-title">实验输出</span>
      <span class="output-drawer-note">项目运行入口尚未接入</span>
      <span class="output-drawer-spacer" />
      <svg
        class="output-drawer-chevron"
        :class="{ 'is-open': expanded }"
        viewBox="0 0 24 24"
        width="13"
        height="13"
        fill="none"
        stroke="currentColor"
        stroke-width="1.8"
        stroke-linecap="round"
        stroke-linejoin="round"
        aria-hidden="true"
      >
        <path d="m7 9.5 5 5 5-5" />
      </svg>
    </button>
    <div v-if="expanded" class="output-drawer-body">
      <p class="terminal-line"><span class="terminal-prompt">heron&gt;</span> 项目运行入口尚未接入</p>
      <p class="terminal-note">
        运行实验后，这里将显示 stdout、stderr 和产物；当前只能阅读 experiments/
        中的脚本与说明。
      </p>
      <button class="secondary-button is-small" type="button" disabled title="项目实验运行入口尚未接入">
        运行实验
      </button>
    </div>
  </section>
</template>
