<script setup lang="ts">
import { computed, ref, watch } from "vue";
import type { ExperimentEnvironment } from "../lib/projectRun";
import { environmentLabel, environmentReason } from "../lib/experimentEnvironment";

const props = defineProps<{
  view: ExperimentEnvironment | null;
  candidate: ExperimentEnvironment | null;
  phase: "idle" | "checking" | "checked";
  dirty: boolean;
  error: string | null;
  check(): Promise<void>;
  configure(path: string): Promise<void>;
  markDraft(path: string): void;
  pick(): Promise<string | null>;
}>();

const path = ref("");
const shown = computed(() => props.candidate ?? props.view);
const label = computed(() => props.phase === "checking" ? "检查中" : environmentLabel(shown.value));
const reason = computed(() => props.phase === "checking" ? "正在检查 Python 与依赖…" : environmentReason(shown.value));

watch(
  () => props.view?.interpreter?.path ?? "",
  (value) => { path.value = value; },
  { immediate: true },
);

function input(value: string) {
  path.value = value;
  props.markDraft(value);
}
</script>

<template>
  <section class="exp-environment" aria-labelledby="exp-environment-title">
    <div class="exp-environment-head">
      <h2 id="exp-environment-title">运行环境</h2>
      <span class="exp-environment-chip" :class="{ 'is-ready': shown?.state === 'ready' || shown?.state === 'not_applicable' }">{{ label }}</span>
    </div>
    <p class="exp-environment-reason" :id="'exp-environment-reason'">{{ error ?? reason }}</p>
    <template v-if="shown?.state !== 'not_applicable'">
    <label class="exp-environment-path">
      <span>Python 解释器路径</span>
      <input
        :value="path"
        type="text"
        aria-label="Python 解释器路径"
        aria-describedby="exp-environment-reason"
        :title="path"
        spellcheck="false"
        @input="input(($event.target as HTMLInputElement).value)"
      />
    </label>
    <div class="exp-environment-actions" aria-describedby="exp-environment-reason">
      <button class="secondary-button is-small" type="button" :disabled="phase === 'checking'" @click="pick().then((value) => value && input(value))">选择解释器…</button>
      <button class="secondary-button is-small" type="button" :disabled="phase === 'checking' || !path.trim()" @click="configure(path.trim())">验证并保存</button>
      <button class="secondary-button is-small" type="button" :disabled="phase === 'checking'" @click="check()">重新检查</button>
      <button v-if="view?.interpreter" class="text-button" type="button" :disabled="phase === 'checking'" @click="configure('')">清除配置</button>
    </div>
    </template>
    <p v-if="view?.interpreter" class="exp-environment-meta">
      来源：{{ view.interpreter.source === "environment" ? "HERON_PYTHON" : "设置" }}<template v-if="view.interpreter.version"> · Python {{ view.interpreter.version }}</template>
    </p>
  </section>
</template>

<style scoped>
.exp-environment { margin: 0 0 12px; padding: 10px 12px; border: 1px solid var(--line); border-radius: 7px; background: var(--canvas); }
.exp-environment-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 4px; }
.exp-environment-head h2 { margin: 0; font-size: 12px; }
.exp-environment-chip { color: var(--muted); font: 9px var(--mono); }
.exp-environment-chip.is-ready { color: var(--accent); }
.exp-environment-reason { margin: 0 0 8px; color: var(--body); font-size: 11px; line-height: 1.45; overflow-wrap: anywhere; }
.exp-environment-path { display: grid; gap: 4px; margin-bottom: 7px; color: var(--muted); font-size: 10px; }
.exp-environment-path input { width: 100%; min-width: 0; box-sizing: border-box; padding: 5px 7px; border: 1px solid var(--line); border-radius: 4px; background: var(--canvas); color: var(--ink); font: 10px var(--mono); text-overflow: ellipsis; }
.exp-environment-actions { display: flex; flex-wrap: wrap; gap: 6px; }
.exp-environment-meta { margin: 6px 0 0; color: var(--faint); font: 9px var(--mono); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
