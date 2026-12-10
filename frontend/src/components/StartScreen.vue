<script setup lang="ts">
import { ref } from "vue";
import type { RecentProject } from "../lib/types";
import { recentOpenedLabel } from "../lib/recentTimes";

defineProps<{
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
const projectName = ref("");
const menuOpen = ref(false);

function submitCreate() {
  const name = projectName.value.trim();
  if (name) {
    emit("create", name);
  }
}

function startCreate() {
  menuOpen.value = false;
  creating.value = true;
}

function startImport() {
  menuOpen.value = false;
  emit("import");
}
</script>

<template>
  <main class="start-screen">
    <header class="start-top">
      <div class="start-actions">
        <button class="primary-button" type="button" :disabled="busy || !available" @click="emit('open')">
          打开项目
        </button>
        <div class="start-menu-wrap">
          <button
            class="icon-button start-menu-button"
            type="button"
            title="新建或导入项目"
            aria-label="新建或导入项目"
            :aria-expanded="menuOpen"
            aria-haspopup="menu"
            @click="menuOpen = !menuOpen"
          >
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
              <circle cx="6" cy="12" r="1" fill="currentColor" stroke="none" />
              <circle cx="12" cy="12" r="1" fill="currentColor" stroke="none" />
              <circle cx="18" cy="12" r="1" fill="currentColor" stroke="none" />
            </svg>
          </button>
          <div v-show="menuOpen" class="start-menu" role="menu" aria-label="新建或导入项目">
            <button class="secondary-button" type="button" role="menuitem" :disabled="busy || !available" @click="startCreate">
              新建项目
            </button>
            <button class="secondary-button start-import" type="button" role="menuitem" :disabled="busy || !available" @click="startImport">
              导入文件夹
            </button>
            <p class="start-menu-note">导入已有仓库只补一个 project.yaml，不移动任何文件。</p>
          </div>
        </div>
      </div>
    </header>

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
      <p v-if="error" class="inline-error" role="alert">{{ error }}</p>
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
