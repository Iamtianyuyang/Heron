<script setup lang="ts">
import { computed, ref } from "vue";
import type { RecentProject } from "../lib/types";
import { recentOpenedLabel } from "../lib/recentTimes";

const props = defineProps<{
  available: boolean;
  busy: boolean;
  error: string | null;
  recent: RecentProject[];
  recentLoading: boolean;
}>();

const emit = defineEmits<{
  open: [];
  import: [];
  create: [name: string];
  "open-recent": [root: string];
}>();

const creating = ref(false);
const yamlAnchorError = /YAML anchors and aliases are not supported \(found \`([&*])\` at line (\d+), column (\d+)\)/;

const displayedError = computed(() => {
  if (!props.error) return null;
  const match = yamlAnchorError.exec(props.error);
  if (!match) return props.error;
  const file = props.error.split(":")[0];
  return `项目文件 ${file} 使用了不支持的 YAML 锚点/别名（${match[1]}），位置为第 ${match[2]} 行第 ${match[3]} 列。请展开锚点/别名，改用普通 YAML 后重试。`;
});
const projectName = ref("");

function submitCreate() {
  const name = projectName.value.trim();
  if (name) {
    emit("create", name);
  }
}

function startCreate() {
  creating.value = true;
}

function startImport() {
  emit("import");
}
</script>

<template>
  <main class="start-screen">
    <div class="start-anchor">
      <span class="start-wordmark">Heron</span>
      <span class="start-tagline">本地科研工作区</span>
    </div>

    <button
      class="start-open-field"
      type="button"
      :disabled="busy || !available"
      @click="emit('open')"
    >
      <svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M4.5 6.5A1.5 1.5 0 0 1 6 5h4l1.6 2H18a1.5 1.5 0 0 1 1.5 1.5v8A1.5 1.5 0 0 1 18 18H6a1.5 1.5 0 0 1-1.5-1.5z" />
      </svg>
      <span>打开项目文件夹</span>
    </button>

    <section class="start-recent" aria-labelledby="recent-title">
      <div class="start-recent-head">
        <h1 id="recent-title">最近项目</h1>
        <span v-if="recent.length" class="start-recent-count">{{ recent.length }}</span>
      </div>
<div v-if="error" class="start-error" role="alert">
        <strong class="start-error-title">无法打开项目</strong>
        <span class="start-error-body">{{ displayedError }}</span>
      </div>
      <p v-if="recentLoading" class="start-recent-empty">正在读取最近项目…</p>
      <div v-else-if="recent.length === 0" class="start-recent-empty">
        <p>还没有最近项目。</p>
        <p class="start-recent-hint">打开一个本地项目文件夹，Heron 会把理论、代码和实验并排放在同一个工作区。</p>
      </div>
      <div v-else class="start-recent-list">
        <button
          v-for="item in recent"
          :key="item.root"
          class="recent-row"
          type="button"
          :disabled="busy || !item.available"
          @click="$emit('open-recent', item.root)"
        >
          <span class="recent-copy">
            <span class="recent-name">{{ item.name }}</span>
            <span class="recent-path" :title="item.root">{{ item.root }}</span>
          </span>
          <span class="recent-time" :class="{ 'is-missing': !item.available }">
            {{ item.available ? recentOpenedLabel(item.root) : "不可用" }}
          </span>
          <svg class="recent-arrow" viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M5 12h13M13 7l5 5-5 5" />
          </svg>
        </button>
      </div>

      <form v-if="creating" class="start-create" @submit.prevent="submitCreate">
        <label class="start-create-field">
          <span>项目名称</span>
          <input
            v-model.trim="projectName"
            maxlength="80"
            placeholder="例如：ddpm-paper"
            :disabled="busy"
          />
        </label>
        <p class="start-create-hint">
          选一个位置后，Heron 会创建项目文件夹和 code/、theory/、papers/、experiments/ 等目录。
        </p>
        <div class="start-create-actions">
          <button class="primary-button" type="submit" :disabled="busy || !projectName.trim()">
            选择位置并创建
          </button>
          <button class="secondary-button" type="button" @click="creating = false">取消</button>
        </div>
      </form>

      <div class="start-aux">
        <button class="start-aux-link" type="button" :disabled="busy || !available" @click="startCreate">新建项目</button>
        <span aria-hidden="true">·</span>
        <button class="start-aux-link" type="button" :disabled="busy || !available" @click="startImport">导入现有文件夹</button>
      </div>

      <p class="start-note">源码目前以只读方式打开；实验运行记录保存在应用数据目录；理论关联保存在项目的 theory/links.yaml。</p>
    </section>
  </main>
</template>

<style scoped>
.start-error {
  display: grid;
  gap: 3px;
  padding: 8px 10px;
  border: 1px solid var(--danger, #c0392b);
  border-radius: 6px;
  background: var(--danger-soft, rgba(192, 57, 43, 0.08));
  color: var(--ink);
}
.start-error-title { font-size: 11px; }
.start-error-body { font-size: 10.5px; line-height: 1.5; overflow-wrap: anywhere; }
</style>
