<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import type { BlockFace } from "../composables/useBlockEditor";

const props = defineProps<{ face: BlockFace; busy: boolean }>();
const emit = defineEmits<{ rename: [title: string]; color: [tone: number] }>();
const swatches = ["蓝", "青绿", "紫", "琥珀", "玫瑰", "海蓝", "草绿", "橘"];
const editing = ref(false);
const label = ref("");
const field = ref<HTMLInputElement>();
const open = ref(false);
watch(() => props.face.id, () => { editing.value = open.value = false; });
async function start() {
  open.value = false;
  editing.value = true;
  label.value = props.face.label;
  await nextTick();
  field.value?.select();
}
function save() {
  if (!label.value.trim() || new TextEncoder().encode(label.value.trim()).length > 200) {
    field.value?.setCustomValidity("请输入块名，最长 200 字节");
    field.value?.reportValidity();
    return;
  }
  if (label.value.trim() !== props.face.label) emit("rename", label.value.trim());
  editing.value = false;
}
function blur(e: FocusEvent) {
  if (!(e.relatedTarget instanceof Node) || !(e.currentTarget as HTMLElement).contains(e.relatedTarget)) open.value = false;
}
</script>
<template>
  <div class="block-inspector" @focusout="blur" @keydown.esc.stop="editing = open = false">
    <form v-if="editing" @submit.prevent="save">
      <input ref="field" v-model="label" aria-label="块名" @input="field?.setCustomValidity('')" />
      <button type="submit" :disabled="busy">保存块名</button>
      <button type="button" @click="editing = false">取消</button>
    </form>
    <template v-else>
      <button type="button" class="paint" aria-label="块颜色" :aria-expanded="open" title="块颜色" @click="open = !open">
        <i :style="{ background: 'var(--region-' + face.tone + ')' }"></i>
      </button>
      <button v-if="face.side === 'theory'" type="button" @click="start">改名</button>
      <div v-if="open" class="paints" role="group" aria-label="选择块颜色">
        <button v-for="(name, tone) in swatches" :key="tone" type="button" :title="name"
          :aria-pressed="tone === face.tone" :aria-label="name" :disabled="busy" @click="open=false; emit('color', tone)">
          <i :style="{ background: 'var(--region-' + tone + ')' }">{{ tone === face.tone ? '✓' : '' }}</i>
        </button>
      </div>
    </template>
  </div>
</template>
<style scoped>
.block-inspector, form, .paints, button, i { display: flex; align-items: center; gap: var(--space-1); }
.block-inspector { position: relative; }
input, button {
  background: var(--surface);
  border: 1px solid var(--pair-rule);
  border-radius: 6px;
  color: var(--pair-ink);
  height: var(--control-dense);
  padding-inline: var(--space-2);
  font-size: var(--type-ui);
}
input { width: min(26vw, 320px); min-width: 60px; }
button { white-space: nowrap; cursor: pointer; }
button:hover { background: var(--accent-soft); }
i {
  border-radius: 50%;
  width: 15px;
  height: 15px;
  justify-content: center;
  font-style: normal;
  font-size: var(--type-meta);
  color: white;
}
.paints {
  position: absolute;
  top: calc(100% + var(--space-1));
  z-index: 30;
  right: 0;
  background: var(--surface);
  padding: var(--space-1);
  border-radius: 8px;
  border: 1px solid var(--pair-rule);
  box-shadow: 0 4px 12px rgb(42 55 80 / 10%);
}
.paints button, .paint { border: 0; padding: 0; width: var(--control-dense); justify-content: center; }
.paints i { width: 18px; height: 18px; }
</style>
