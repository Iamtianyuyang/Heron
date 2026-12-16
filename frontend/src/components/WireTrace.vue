<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { canAnimate, illuminate, reduceMotion } from "../lib/deskMotion";
import type { PlannedPath } from "../lib/connectorGeometry";

// One foreground pass after an explicit pointer action. Do not infer an
// action from viewport changes, session restoration or ordinary scrolling.
const props = defineProps<{ lines: Pick<PlannedPath,"id"|"tone"|"d">[]; active?:string|null }>();
const trace = ref<SVGPathElement>();
const selected = ref<{ id: string; reverse: boolean }>();
const line = computed(() => {
  const request = selected.value;
  if (request && request.id === props.active) return props.lines.find(item => item.id === request.id);
});
let playback: ReturnType<typeof illuminate> | undefined;
let timer: number | undefined;
let media: MediaQueryList | undefined;
function cancel() {
  selected.value = undefined;
  playback?.cancel();
  playback = undefined;
  window.clearTimeout(timer);
  media?.removeEventListener?.("change", cancel);
  for (const event of ["keydown","pointerdown","wheel","resize","blur"])
    window.removeEventListener(event, cancel, true);
}
function show(id: string, start: "theory" | "code") {
  cancel();
  media = window.matchMedia?.(reduceMotion);
  if (!media || media.matches || document.hidden) return;
  selected.value = { id, reverse: start === "code" };
  // Layout may need to open a new file. Never replay an old gesture later.
  timer = window.setTimeout(cancel, 650);
  media.addEventListener?.("change", cancel);
  for (const event of ["keydown","pointerdown","wheel","resize","blur"])
    window.addEventListener(event, cancel, { capture:true, passive:true });
}
watch([selected, line, trace], ([action, visible, path]) => {
  if (!action || playback) {
    if (playback && !visible) cancel();
    return;
  }
  if (!path || !visible) return;
  if (!canAnimate(path)) return cancel();
  const running = playback = illuminate(path, action.reverse);
  void running.finished.then(() => { if (playback === running) cancel(); });
}, { flush:"post" });
onBeforeUnmount(cancel);
defineExpose({ show });
</script>
<template>
  <svg v-if="line" class="wire-trace" width="100%" height="100%" aria-hidden="true" focusable="false">
    <path ref="trace" :d="line.d" :stroke="'var(--region-'+line.tone+')'"
      pathLength="1" stroke-dasharray=".24 1.2" stroke-linecap="round" stroke-width="4" fill="none" opacity="0"/>
  </svg>
</template>
<style scoped>
.wire-trace { position:absolute; inset:0; z-index:4; pointer-events:none; }
@media (prefers-reduced-motion:reduce) { .wire-trace { display:none; } }
</style>

