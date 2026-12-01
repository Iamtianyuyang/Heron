<script setup lang="ts">
import { ref } from "vue";
import logo from "../../../assets/brand/icons/logo-128.png";
import type { RecentProject } from "../lib/types";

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

function submitCreate() {
  const name = projectName.value.trim();
  if (name) {
    emit("create", name);
  }
}
</script>

<template>
  <main class="start-screen">
    <section class="start-main">
      <div class="start-brand">
        <img :src="logo" alt="" />
        <span>Heron</span>
      </div>
      <h1>打开研究项目</h1>
      <p class="start-lead">源码、数学原理和实验证据，在工作区里并排展开。</p>
      <p class="start-body">
        Heron 读取一个本地项目文件夹，把算法模块、理论文档和实验脚本放在同一个可拖动的工作区里。
        项目文件留在本机，阅读不依赖云端。
      </p>
      <div class="start-actions">
        <button class="primary-button" type="button" :disabled="busy || !available" @click="emit('open')">
          打开项目
        </button>
        <button
          class="secondary-button"
          type="button"
          :disabled="busy || !available"
          @click="creating = !creating"
        >
          新建项目
        </button>
        <button
          class="secondary-button start-import"
          type="button"
          :disabled="busy || !available"
          @click="emit('import')"
        >
          导入文件夹
        </button>
      </div>
      <p class="start-import-hint">
        导入已有的代码仓库：在原地补一个 project.yaml 就能打开，不移动、不复制任何文件。
      </p>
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
      <p v-if="error" class="inline-error" role="alert">{{ error }}</p>
      <section class="recent-section" aria-labelledby="recent-title">
        <div class="section-head">
          <h2 id="recent-title">最近项目</h2>
          <span v-if="recent.length" class="section-count">{{ recent.length }}</span>
        </div>
        <p v-if="recentLoading" class="muted-line">正在读取最近项目…</p>
        <p v-else-if="recent.length === 0" class="muted-line">还没有最近项目。</p>
        <button
          v-for="item in recent"
          :key="item.root"
          class="recent-row"
          type="button"
          :disabled="busy || !item.available"
          @click="$emit('open-recent', item.root)"
        >
          <span class="recent-name">{{ item.name }}</span>
          <span class="recent-path" :title="item.root">{{ item.root }}</span>
          <span class="recent-state" :class="{ 'is-missing': !item.available }">
            {{ item.available ? "打开" : "不可用" }}
          </span>
        </button>
      </section>
      <p class="start-note">源码目前以只读方式打开；实验运行记录保存在应用数据目录；理论关联保存在项目的 theory/links.yaml。</p>
    </section>
    <aside class="start-map" aria-label="工作区区域">
      <p class="map-title">工作区</p>
      <ul>
        <li>
          <span class="map-name">算法模块</span>
          <span class="map-copy">code/ 下的实现单元，点击进入源码。</span>
        </li>
        <li>
          <span class="map-name">源码与数学原理</span>
          <span class="map-copy">代码与 theory/ 文档并排阅读。</span>
        </li>
        <li>
          <span class="map-name">科研实验</span>
          <span class="map-copy">experiments/ 中的脚本与实验说明。</span>
        </li>
      </ul>
      <p class="map-note">面板可拖动、调整大小；布局按项目保存在本机。</p>
    </aside>
  </main>
</template>
