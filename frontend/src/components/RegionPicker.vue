<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";

export interface PickerRegion {
  id: string;
  label: string;
  path: string;
}

const props = defineProps<{ regions: PickerRegion[] }>();
const emit = defineEmits<{ close: []; select: [id: string] }>();
const query = ref("");
const input = ref<HTMLInputElement | null>(null);
const activeIndex = ref(0);

const filtered = computed(() => {
  const needle = query.value.trim().toLocaleLowerCase();
  if (!needle) {
    return props.regions;
  }
  return props.regions.filter(
    (region) =>
      region.label.toLocaleLowerCase().includes(needle) ||
      region.path.toLocaleLowerCase().includes(needle),
  );
});

watch(query, () => {
  activeIndex.value = 0;
});

watch(filtered, (rows) => {
  activeIndex.value = Math.min(activeIndex.value, Math.max(0, rows.length - 1));
});

function onInputKeydown(event: KeyboardEvent) {
  // A Chinese IME uses Enter to commit its candidate list; it must not pick a row.
  if (event.isComposing || event.keyCode === 229) {
    return;
  }
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    event.preventDefault();
    const step = event.key === "ArrowDown" ? 1 : -1;
    const count = filtered.value.length;
    if (!count) return;
    activeIndex.value = Math.min(Math.max(activeIndex.value + step, 0), count - 1);
    return;
  }
  if (event.key === "Enter") {
    event.preventDefault();
    const row = filtered.value[activeIndex.value];
    if (row) emit("select", row.id);
  }
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    event.preventDefault();
    emit("close");
  }
}

onMounted(() => {
  window.addEventListener("keydown", onKeydown);
  input.value?.focus();
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKeydown);
});
</script>

<template>
  <Teleport to="body">
    <div class="region-pick-backdrop" @mousedown.self="emit('close')">
      <section
        class="region-pick"
        role="dialog"
        aria-modal="true"
        aria-labelledby="region-pick-title"
      >
        <header class="region-pick-header">
          <h2 id="region-pick-title">关联到原理区域</h2>
          <span class="region-pick-count">{{ regions.length }} 个区域</span>
          <button
            class="region-pick-close"
            type="button"
            aria-label="关闭区域选择"
            @click="emit('close')"
          >
            ×
          </button>
        </header>
        <div class="region-pick-body">
          <input
            ref="input"
            v-model="query"
            class="region-pick-input"
            type="search"
            placeholder="筛选区域名称或文档"
            aria-label="筛选原理区域"
            @keydown="onInputKeydown"
          />
          <p v-if="!filtered.length" class="region-pick-empty">
            {{ regions.length ? "没有匹配的区域。" : "还没有原理区域；先在论文中建立区域。" }}
          </p>
          <ul v-else class="region-pick-list">
            <li v-for="(region, index) in filtered" :key="region.id">
              <button
                class="region-pick-row"
                :class="{ 'is-active': index === activeIndex }"
                type="button"
                :title="`${region.path} · ${region.label}`"
                @mousemove="activeIndex = index"
                @click="emit('select', region.id)"
              >
                <span class="region-pick-label">{{ region.label }}</span>
                <span class="region-pick-path">{{ region.path }}</span>
              </button>
            </li>
          </ul>
        </div>
        <footer class="region-pick-footer">
          选择后会用当前代码选区建立关联；Esc 取消。
        </footer>
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.region-pick-backdrop {
  position: fixed;
  inset: 0;
  z-index: 58;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgb(20 32 38 / 45%);
}

.region-pick {
  display: flex;
  flex-direction: column;
  width: min(92vw, 560px);
  max-height: 80vh;
  border: 1px solid var(--line-strong);
  border-radius: 10px;
  background: var(--canvas);
  box-shadow: 0 18px 48px rgb(20 32 38 / 24%);
}

.region-pick-header {
  display: flex;
  align-items: baseline;
  gap: 10px;
  padding: 12px 14px 8px;
  border-bottom: 1px solid var(--line);
}

.region-pick-header h2 {
  flex: 1;
  margin: 0;
  color: var(--muted);
  font-size: var(--type-meta);
  font-weight: 600;
  letter-spacing: 0.02em;
}

.region-pick-count {
  color: var(--muted);
  font-size: var(--type-meta);
}

.region-pick-close {
  flex: none;
  width: 24px;
  height: 24px;
  border: none;
  border-radius: 4px;
  background: none;
  color: var(--muted);
  cursor: pointer;
  font-size: var(--type-prose);
  line-height: 1;
}

.region-pick-close:hover,
.region-pick-close:focus-visible {
  background: var(--shell);
}

.region-pick-body {
  display: flex;
  flex: 1;
  min-height: 0;
  flex-direction: column;
  gap: 8px;
  padding: 10px 14px;
}

.region-pick-input {
  padding: 5px 8px;
  border: 1px solid var(--line);
  border-radius: 5px;
  background: var(--shell);
  color: var(--body);
  font-size: var(--type-meta);
}

.region-pick-empty {
  margin: 14px 2px;
  color: var(--muted);
  font-size: var(--type-meta);
  text-align: center;
}

.region-pick-list {
  flex: 1;
  margin: 0;
  padding: 0;
  overflow-y: auto;
  list-style: none;
}

.region-pick-row {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
  width: 100%;
  padding: 7px 8px;
  border: none;
  border-radius: 5px;
  background: none;
  cursor: pointer;
  text-align: left;
}

.region-pick-row:hover,
.region-pick-row.is-active,
.region-pick-row:focus-visible {
  background: var(--accent-soft);
}

.region-pick-label {
  overflow: hidden;
  font-size: var(--type-ui);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.region-pick-path {
  flex: none;
  color: var(--muted);
  font-size: var(--type-meta);
}

.region-pick-footer {
  padding: 8px 14px 10px;
  border-top: 1px solid var(--line);
  color: var(--muted);
  font-size: var(--type-meta);
}
</style>
