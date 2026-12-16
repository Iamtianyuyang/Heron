<script setup lang="ts">
import { computed, inject, nextTick, ref } from "vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { errorMessage } from "../lib/errors";
import type { WorktreePreview } from "../lib/types";

const props = defineProps<{ external?: boolean }>();
const workspace = inject(WorkspaceKey, null);
const bridge = inject(BridgeKey, null);
const enabled = computed(() => !!bridge?.previewCheckout && !!bridge.createCheckout &&
  !!workspace?.createCheckout && !workspace.state.project);
const preview = ref<WorktreePreview>();
const choice = ref("");
const other = ref("");
const name = ref("");
const error = ref("");
const pending = ref(false);
const first = ref<HTMLSelectElement>();
const working = computed(() => pending.value || !!workspace?.state.busy);
const expanded = computed(() => !!preview.value || !!error.value);
const nameOk = computed(() => /^[\p{L}\p{N}_-]+$/u.test(name.value) &&
  new TextEncoder().encode(name.value).length <= 60 &&
  !/^(?:con|prn|aux|nul|com[0-9]|lpt[0-9])$/i.test(name.value));
const commit = computed(() => (choice.value || other.value.trim()).toLowerCase());
const valid = computed(() => nameOk.value && /^[0-9a-f]{40}$/.test(commit.value));

async function choose() {
  if (!enabled.value || !bridge?.previewCheckout || working.value) return;
  pending.value = true;
  error.value = "";
  try {
    const selected = await bridge.previewCheckout();
    if (!selected) return;
    preview.value = selected;
    choice.value = selected.head;
    other.value = "";
    name.value = "study-" + selected.head.slice(0, 8);
  } catch (cause) {
    error.value = errorMessage(cause);
  } finally {
    pending.value = false;
    await nextTick();
    first.value?.focus();
  }
}
function dismiss() {
  if (working.value) return;
  preview.value = undefined;
  error.value = "";
}
async function create() {
  if (!valid.value || !preview.value || !enabled.value || working.value || !workspace?.createCheckout) return;
  pending.value = true;
  error.value = "";
  try {
    await workspace.createCheckout(preview.value.id, name.value, commit.value);
  } catch (cause) {
    error.value = errorMessage(cause);
  } finally {
    pending.value = false;
  }
}
defineExpose({ choose, dismiss, enabled, working, expanded });
</script>
<template>
  <div v-if="enabled && (!props.external || expanded)" class="worktree">
    <button v-if="!external && !preview" type="button" :disabled="working" @click="choose">从 Git 提交开始</button>
    <p v-if="error" role="alert">{{ error }}</p>
    <form v-if="preview" class="checkout" @submit.prevent="create" @keydown.esc.stop="!$event.isComposing && dismiss()">
      <header>
        <strong>独立工作树</strong>
        <button type="button" :disabled="working" @click="choose">更换仓库</button>
      </header>
      <p class="source"><bdi>{{ preview.root }}</bdi></p>
      <p class="git-status">
        <bdi>{{ preview.branch || "独立提交" }} · {{ preview.head.slice(0, 10) }}</bdi>
        <span v-if="preview.changed">有未提交修改</span>
        <span v-if="preview.untracked">有未跟踪文件</span>
        <span v-if="!preview.changed && !preview.untracked">工作区干净</span>
      </p>
      <label>起始提交
        <select v-model="choice" ref="first" :disabled="working">
          <option v-for="[sha, subject] in preview.recent" :value="sha" :key="sha">
            {{ sha.slice(0, 10) }} · {{ subject }}
          </option>
          <option value="">输入其他本地提交的完整 SHA</option>
        </select>
      </label>
      <label v-if="!choice">完整 SHA
        <input v-model="other" maxlength="40" placeholder="40 位十六进制" :disabled="working" spellcheck="false" />
      </label>
      <label>新目录名称
        <input v-model.trim="name" maxlength="60" :disabled="working" :aria-invalid="!nameOk" spellcheck="false" />
      </label>
      <p v-if="!nameOk">用字母、汉字、数字、短横线或下划线，最多 60 字节。请避开系统保留名。</p>
      <p v-else>在主仓库新增分支 <bdi class="branch">heron-{{ name }}</bdi>。只带入选定提交里的文件。保存将写入新目录。</p>
      <footer>
        <button type="button" :disabled="working" @click="dismiss">取消</button>
        <button class="proceed" type="submit" :disabled="working || !valid">选择位置并核对</button>
      </footer>
    </form>
  </div>
</template>
<style scoped>
.worktree {min-width:0;max-width:100%;overflow-wrap:anywhere;container-type:inline-size;}
.checkout {display:grid;gap:var(--space-3);padding:var(--space-4);margin-bottom:var(--space-3);border:1px solid var(--rail-rule);border-radius:var(--radius-sheet);background:var(--pair-panel);color:var(--ink);font-size:var(--type-ui);line-height:var(--line-ui);}
header,footer,.git-status {display:flex;align-items:center;gap:var(--space-2);flex-wrap:wrap;}
header {justify-content:space-between;}
footer {justify-content:flex-end;}
p {margin:0;color:var(--muted);font-size:var(--type-meta);line-height:var(--line-ui);}
p[role=alert] {color:var(--danger);}
.source {margin-bottom:calc(-1 * var(--space-2));}
.git-status bdi,.branch {font-family:var(--mono);color:var(--accent-strong);}
label {display:grid;gap:var(--space-1);min-width:0;}
button,select,input {color:inherit;font:inherit;padding:var(--space-1) var(--space-2);min-height:var(--control-default);box-sizing:border-box;border-radius:var(--radius-control);}
select,input {min-width:0;width:100%;background:var(--surface);border:1px solid var(--rail-rule);text-overflow:ellipsis;}
button {border:0;cursor:pointer;background:var(--rail-surface);color:var(--accent-strong);}
button:enabled:hover {background:var(--rail-hover);}
button:disabled {opacity:.5;cursor:default;}
button.proceed {background:var(--accent-soft);font-weight:600;}
@container (min-width: 520px) {
  .checkout {grid-template-columns:minmax(0,1fr) minmax(0,1fr);}
  header,footer,p,label {grid-column:1/-1;}
  label {grid-template-columns:7em minmax(0,1fr);align-items:center;}
}
</style>
