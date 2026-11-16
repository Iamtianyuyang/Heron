<script setup lang="ts">
import { languageLabel } from "../lib/files";
import type { ProjectInfo } from "../lib/types";

defineProps<{
  project: ProjectInfo;
  activePath: string | null;
  activeLine: number;
}>();
</script>

<template>
  <footer class="status-bar">
    <span class="status-git" :title="project.dirty ? '有未提交修改' : '工作树干净'">
      <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <circle cx="7.5" cy="6" r="1.75" />
        <circle cx="16.5" cy="6" r="1.75" />
        <circle cx="7.5" cy="18" r="1.75" />
        <path d="M7.5 7.75v8.5M16.5 7.75v1.5c0 2-1.5 3-4 3h-5" />
      </svg>
      <template v-if="project.branch || project.revision">
        {{ project.branch ?? "detached" }}
        <span v-if="project.revision"> · {{ project.revision }}</span>
        <span v-if="project.dirty" class="dirty-dot" aria-label="有未提交修改" />
      </template>
      <template v-else>未初始化项目仓库</template>
    </span>
    <span class="status-note">只读 · 项目文件编辑尚未接入</span>
    <span class="status-spacer" />
    <template v-if="activePath">
      <span>{{ languageLabel(activePath) }}</span>
      <span>UTF-8</span>
      <span>行 {{ activeLine }}</span>
    </template>
    <span>本地项目</span>
  </footer>
</template>
