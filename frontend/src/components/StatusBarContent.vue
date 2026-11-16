<script setup lang="ts">
import { computed } from "vue";
import { getOutputStore, runStatusLabel } from "../composables/useOutput";
import { languageLabel } from "../lib/files";
import type { ProjectInfo } from "../lib/types";

const props = withDefaults(
  defineProps<{
    project: ProjectInfo;
    activePath: string | null;
    activeLine: number;
    showLine?: boolean;
  }>(),
  { showLine: true },
);

const output = computed(() =>
  getOutputStore(props.project.root, props.project.name),
);
const run = computed(() => output.value.state.run);
const tone = computed(() => output.value.statusTone.value);
const gitKnown = computed(() =>
  Boolean(props.project.branch || props.project.revision),
);
const gitTitle = computed(() => {
  if (!gitKnown.value) {
    return "项目根目录不是独立 Git 仓库，或无法读取仓库状态。";
  }
  const branch = props.project.branch ?? "detached";
  const revision = props.project.revision ?? "未知提交";
  return `${branch} · ${revision}${props.project.dirty ? " · 有未提交修改" : ""}`;
});
const runTitle = computed(() => {
  const active = run.value;
  if (!active) {
    return output.value.state.executor.detail || "尚未检测到执行状态。";
  }
  const parts = [
    runStatusLabel(active.status),
    `运行 ${active.id}`,
    active.projectName || props.project.name,
  ];
  if (active.exitCode !== null) {
    parts.push(`退出码 ${active.exitCode}`);
  }
  if (active.error) {
    parts.push(active.error);
  }
  return parts.join(" · ");
});
const executionText = computed(() =>
  run.value
    ? output.value.executionLabel.value
    : "执行 未检测",
);
const language = computed(() =>
  props.activePath ? languageLabel(props.activePath) : null,
);
</script>

<template>
  <footer class="status-bar status-content" aria-label="状态栏">
    <span class="status-git" :title="gitTitle">
      <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <circle cx="7.5" cy="6" r="1.75" />
        <circle cx="16.5" cy="6" r="1.75" />
        <circle cx="7.5" cy="18" r="1.75" />
        <path d="M7.5 7.75v8.5M16.5 7.75v1.5c0 2-1.5 3-4 3h-5" />
      </svg>
      <template v-if="gitKnown">
        {{ project.branch ?? "detached" }}
        <span v-if="project.revision" class="status-revision">
          · {{ project.revision }}
        </span>
        <span
          v-if="project.dirty"
          class="status-dirty"
          aria-label="有未提交修改"
        />
      </template>
      <template v-else>Git 未检测</template>
    </span>
    <span class="status-mode" title="当前版本以只读方式打开项目文件">只读</span>
    <span class="status-project" :title="project.root">{{ project.name }}</span>
    <span class="status-spacer" />
    <span v-if="language" class="status-language" :title="activePath ?? undefined">
      {{ language }}
    </span>
    <span v-if="language" class="status-encoding">UTF-8</span>
    <span v-if="language && showLine && activeLine > 0" class="status-line">
      行 {{ activeLine }}
    </span>
    <span class="status-run" :class="`is-${tone}`" :title="runTitle">
      <span class="status-run-dot" aria-hidden="true" />
      {{ executionText }}
    </span>
  </footer>
</template>

<style scoped>
.status-content {
  gap: 12px;
}

.status-git {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
  color: var(--body);
}

.status-revision {
  color: var(--muted);
}

.status-dirty {
  width: 5px;
  height: 5px;
  flex: none;
  border-radius: 50%;
  background: var(--accent);
}

.status-mode {
  padding: 0 5px;
  border: 1px solid var(--line);
  border-radius: 3px;
  color: var(--muted);
  line-height: 15px;
}

.status-project {
  max-width: 200px;
  overflow: hidden;
  color: var(--body);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.status-language,
.status-encoding,
.status-line {
  color: var(--muted);
}

.status-run {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: var(--muted);
  white-space: nowrap;
}

.status-run-dot {
  width: 5px;
  height: 5px;
  flex: none;
  border-radius: 50%;
  background: var(--faint);
}

.status-run.is-active,
.status-run.is-ok {
  color: var(--accent);
}

.status-run.is-active .status-run-dot,
.status-run.is-ok .status-run-dot {
  background: var(--accent);
}

.status-run.is-error {
  color: var(--danger);
}

.status-run.is-error .status-run-dot {
  background: var(--danger);
}

.status-run.is-warn {
  color: var(--ink);
}

.status-run.is-warn .status-run-dot {
  background: var(--muted);
}

@media (max-width: 1050px) {
  .status-content {
    gap: 9px;
  }

  .status-project {
    max-width: 150px;
  }

  .status-encoding {
    display: none;
  }
}
</style>
