<script setup lang="ts">
import type { ExperimentMetric } from "../lib/projectRun";

defineProps<{ metrics: ExperimentMetric[] }>();

function wideValue(value: string): boolean {
  const text = value.trimStart();
  return value.length > 64 || text.startsWith("{") || text.startsWith("[");
}
</script>

<template>
  <dl class="exp-metrics">
    <div
      v-for="metric in metrics"
      :key="metric.name"
      class="exp-metric"
      :class="{ 'is-wide': wideValue(metric.value) }"
    >
      <dt>{{ metric.name }}</dt>
      <dd>{{ metric.value }}</dd>
    </div>
  </dl>
</template>

<style scoped>
.exp-metrics {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 326px), 1fr));
  gap: 0 24px;
  margin: 0;
}

.exp-metric {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, auto);
  gap: 4px 12px;
  min-width: 0;
  padding: 7px 0;
  border-bottom: 1px solid var(--line);
  font-size: var(--type-meta);
  line-height: 1.55;
  font-variant-numeric: tabular-nums;
  user-select: text;
}

.exp-metric dt,
.exp-metric dd {
  min-width: 0;
  font-family: var(--mono);
  overflow-wrap: anywhere;
}

.exp-metric dt { color: var(--muted); }
.exp-metric dd { margin: 0; color: var(--ink); }
.exp-metric.is-wide { grid-column: 1 / -1; grid-template-columns: minmax(0, 1fr); }
</style>
