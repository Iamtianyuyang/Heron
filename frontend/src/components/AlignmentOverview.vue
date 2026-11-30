<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { buildAlignmentOverview } from "../lib/alignmentOverview";
import { regionTone } from "../lib/regionColors";
import type { TheoryLinksFile } from "../lib/types";

const props = defineProps<{ file: TheoryLinksFile; paths: string[] }>();
const emit = defineEmits<{
  close: [];
  select: [payload: { path: string; regionId: string | null }];
}>();

const overview = computed(() =>
  buildAlignmentOverview(props.file, props.paths),
);
const hasContent = computed(
  () => overview.value.regions > 0 || overview.value.links > 0,
);
const closeButton = ref<HTMLButtonElement | null>(null);

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    event.preventDefault();
    emit("close");
  }
}

function pick(path: string, regionId: string | null) {
  emit("select", { path, regionId });
}

onMounted(() => {
  window.addEventListener("keydown", onKeydown);
  closeButton.value?.focus();
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKeydown);
});
</script>

<template>
  <Teleport to="body">
    <div class="overview-backdrop" @mousedown.self="emit('close')">
      <section
        class="overview-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="overview-title"
      >
        <header class="overview-header">
          <div>
            <h2 id="overview-title">对齐总览</h2>
            <p class="overview-totals">
              {{ overview.docs.length }} 个文档 · {{ overview.regions }} 个区域 ·
              {{ overview.links }} 条关联
              <template v-if="overview.unbound">
                · {{ overview.unbound }} 个未绑定
              </template>
              <template v-if="overview.loose">
                · {{ overview.loose }} 条未归入区域
              </template>
            </p>
          </div>
          <button
            ref="closeButton"
            class="overview-close"
            type="button"
            aria-label="关闭对齐总览"
            @click="emit('close')"
          >
            ×
          </button>
        </header>
        <div class="overview-body">
          <p v-if="!hasContent" class="overview-empty">
            还没有分区和关联。先在理论文档中建立区域，再用 AI
            分区或全部找实现。
          </p>
          <div
            v-for="doc in overview.docs"
            :key="doc.path"
            class="overview-doc"
          >
            <button
              class="overview-doc-head"
              type="button"
              :title="`打开 ${doc.path}`"
              @click="pick(doc.path, null)"
            >
              <span class="overview-doc-path">{{ doc.path }}</span>
              <span class="overview-doc-count">
                {{ doc.regions.length }} 个区域 · {{ doc.links }} 条关联
                <template v-if="doc.loose">· {{ doc.loose }} 条脱离区域</template>
              </span>
            </button>
            <p v-if="!doc.regions.length" class="overview-doc-empty">
              尚无区域
            </p>
            <ul v-else class="overview-regions">
              <li v-for="region in doc.regions" :key="region.id">
                <button
                  class="overview-region"
                  type="button"
                  :aria-label="`打开区域：${region.label}`"
                  @click="pick(doc.path, region.id)"
                >
                  <span
                    class="doc-region-tone"
                    :class="`tone-${regionTone(region.id, region.color)}`"
                  />
                  <span class="overview-region-label">{{ region.label }}</span>
                  <span
                    class="overview-region-count"
                    :class="{ 'is-unbound': region.links === 0 }"
                  >
                    {{
                      region.links === 0 ? "未绑定" : `${region.links} 条关联`
                    }}
                    <template v-if="region.evidence">
                      · {{ region.evidence }} 个证据
                    </template>
                  </span>
                </button>
              </li>
            </ul>
          </div>
        </div>
        <footer class="overview-footer">
          点击区域打开对应文档并定位到该段原文。
        </footer>
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.overview-backdrop {
  position: fixed;
  inset: 0;
  z-index: 58;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgb(20 32 38 / 45%);
}

.overview-dialog {
  display: flex;
  flex-direction: column;
  width: min(92vw, 720px);
  max-height: 86vh;
  border: 1px solid var(--line-strong);
  border-radius: 10px;
  background: var(--canvas);
  box-shadow: 0 18px 48px rgb(20 32 38 / 24%);
}

.overview-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 14px 16px 10px;
  border-bottom: 1px solid var(--line);
}

.overview-header h2 {
  margin: 0;
  font-size: 14px;
  font-weight: 600;
}

.overview-totals {
  margin: 4px 0 0;
  color: var(--muted);
  font-size: 12px;
}

.overview-close {
  flex: none;
  width: 24px;
  height: 24px;
  border: none;
  border-radius: 4px;
  background: none;
  color: var(--muted);
  cursor: pointer;
  font-size: 16px;
  line-height: 1;
}

.overview-close:hover,
.overview-close:focus-visible {
  background: var(--shell);
  color: var(--ink, inherit);
}

.overview-body {
  flex: 1;
  min-height: 0;
  padding: 8px 10px;
  overflow-y: auto;
}

.overview-empty {
  margin: 20px 8px;
  color: var(--muted);
  font-size: 12px;
  text-align: center;
}

.overview-doc + .overview-doc {
  margin-top: 6px;
  border-top: 1px solid var(--line);
}

.overview-doc-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
  width: 100%;
  padding: 8px 6px;
  border: none;
  border-radius: 6px;
  background: none;
  cursor: pointer;
  text-align: left;
}

.overview-doc-head:hover,
.overview-doc-head:focus-visible {
  background: var(--shell);
}

.overview-doc-path {
  overflow: hidden;
  color: inherit;
  font-size: 13px;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.overview-doc-count {
  flex: none;
  color: var(--muted);
  font-size: 11px;
}

.overview-doc-empty {
  margin: 0;
  padding: 0 6px 8px 22px;
  color: var(--muted);
  font-size: 12px;
}

.overview-regions {
  margin: 0 0 6px;
  padding: 0;
  list-style: none;
}

.overview-region {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 5px 6px 5px 22px;
  border: none;
  border-radius: 6px;
  background: none;
  cursor: pointer;
  text-align: left;
}

.overview-region:hover,
.overview-region:focus-visible {
  background: var(--shell);
}

.overview-region-label {
  flex: 1;
  overflow: hidden;
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.overview-region-count {
  flex: none;
  color: var(--muted);
  font-size: 11px;
}

.overview-region-count.is-unbound {
  color: var(--warn, #b26a00);
}

.overview-footer {
  padding: 8px 16px 10px;
  border-top: 1px solid var(--line);
  color: var(--muted);
  font-size: 11px;
}
</style>
