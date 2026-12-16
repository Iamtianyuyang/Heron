<script setup lang="ts">
import { computed, inject, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { BridgeKey } from "../lib/bridge";
import { WorkspaceKey } from "../composables/useWorkspace";
import { changedRegion, displaySource, folderFrom } from "../lib/sourceFolders";
import { errorMessage } from "../lib/errors";
import type { SourceText } from "../lib/types";

const props = defineProps<{ path: string }>();
const { state, reloadCode } = inject(WorkspaceKey)!;
const bridge = inject(BridgeKey)!;
const root = state.project?.root;
const location = computed(() => displaySource(props.path,state.sourceFolders));
const source = computed(() => state.file?.path === props.path ? state.file : undefined);
const newer = shallowRef<SourceText>();
const checking = ref(false);
const error = ref("");
const panel = ref<HTMLDialogElement>();
const version = computed(() => source.value?.referenceVersion);
const diff = computed(() => {
  if (!source.value || newer.value?.content == null) return;
  return changedRegion(source.value.content,newer.value.content);
});
const caption = computed(() => error.value ? "引用异常" : newer.value ? "查看更新" : "外部 · 只读");
let timer: number | undefined;
let live = true;
let nextCheck = false;

async function check() {
  const file = folderFrom(props.path);
  const known = version.value;
  if (!file || !known || !root || state.fileLoading || !bridge.readSourceReference || document.hidden) return;
  if (checking.value) { nextCheck = true; return; }
  const current = () => live && root === state.project?.root && state.selectedPath === props.path && known === version.value;
  checking.value = true;
  try {
    const response = await bridge.readSourceReference(root,file.id,file.path,known);
    if (!current()) return;
    newer.value = response.content === null ? undefined : response;
    error.value = "";
  } catch (cause) {
    if (current()) {
      error.value = errorMessage(cause);
      newer.value = undefined;
    }
  } finally {
    checking.value = false;
    if (nextCheck && live) {
      nextCheck = false;
      void check();
    }
  }
}

function background() {
  // Preserve a visible comparison until the reader asks for a new check.
  if (!panel.value?.open && !newer.value) void check();
}
function open() {
  panel.value?.showModal();
  void check();
}
async function refresh() {
  if (!root || !newer.value || state.selectedPath !== props.path || root !== state.project?.root) return;
  panel.value?.close();
  await reloadCode(props.path);
}
watch(version, () => { newer.value = undefined; error.value = ""; });
onMounted(() => {
  timer = window.setInterval(background,5000);
  window.addEventListener("focus",background);
  document.addEventListener("visibilitychange",background);
});
onBeforeUnmount(() => {
  live = false;
  panel.value?.close();
  window.clearInterval(timer);
  window.removeEventListener("focus",background);
  document.removeEventListener("visibilitychange",background);
});
</script>

<template>
  <button type="button" class="doc-tool reference-status" :class="{'has-change':newer,'is-error':error}"
    aria-haspopup="dialog" :title="location+' · 检查外部文件是否有变化'" :disabled="!version" @click="open">
    <svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true">
      <path d="M7 3H2v11h11V9M7 9l7-7m-5 0h5v5"/>
    </svg>
    <span aria-live="polite">{{ caption }}</span>
  </button>
  <Teleport to="body">
    <dialog ref="panel" class="reference-review" aria-labelledby="ref-review-title" @keydown.stop>
      <header><h2 id="ref-review-title">外部源码 · 只读</h2>
        <button type="button" class="doc-tool" aria-label="关闭更新预览" @click="panel?.close()">关闭</button>
      </header>
      <p class="reference-name">{{ location }}</p>
      <p v-if="error" role="alert">{{ error }}</p>
      <p v-else-if="checking" role="status">正在核对文件…</p>
      <template v-else-if="diff">
        <p>从第 {{ diff.line }} 行开始发生变化。{{ diff.clipped ? '每侧只预览前 4,000 个字符。' : '' }}</p>
        <div class="reference-diff">
          <section><strong>当前打开的内容</strong><pre>{{ diff.before || '（空）' }}</pre></section>
          <section><strong>磁盘上的内容</strong><pre>{{ diff.after || '（空）' }}</pre></section>
        </div>
      </template>
      <p v-else-if="newer">文件换行方式已变化。</p>
      <p v-else>当前内容与原文件一致。</p>
      <p class="reference-boundary">此标签只读。重新读取不会覆盖原文件。保存在项目里的摘录和连线需要单独核对。</p>
      <footer>
        <button type="button" class="secondary-button" :disabled="checking" @click="check">检查更新</button>
        <button v-if="newer" type="button" class="primary-button" :disabled="checking" @click="refresh">读取最新文件</button>
      </footer>
    </dialog>
  </Teleport>
</template>

<style scoped>
.reference-status {display:flex;align-items:center;gap:var(--space-1);flex:none;white-space:nowrap;}
.reference-status svg {fill:none;stroke:currentColor;stroke-width:1.4;stroke-linecap:round;stroke-linejoin:round;}
.reference-status.has-change {color:var(--accent-strong);background:var(--accent-soft);}
.reference-status.is-error,.reference-review [role=alert] {color:var(--danger);}
.reference-review {
  width:min(740px,90vw); max-height:80vh; overflow:auto; box-sizing:border-box;
  padding:var(--space-6);border:1px solid var(--line);border-radius:var(--radius-sheet);
  background:var(--surface);color:var(--body);box-shadow:var(--shadow-popover);
  font:var(--type-ui)/var(--line-ui) var(--sans);
}
.reference-review::backdrop {background:color-mix(in srgb,var(--ink) 24%,transparent);}
header,footer {display:flex;gap:var(--space-2);align-items:center;justify-content:space-between;}
h2 {margin:0;font-size:var(--type-section);color:var(--ink);}
p {overflow-wrap:anywhere;}
.reference-name,pre {font:var(--type-meta)/var(--line-code) var(--mono);}
.reference-boundary {color:var(--muted);}
.reference-diff {display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:var(--space-3);}
.reference-diff section {padding:var(--space-3);border-radius:var(--radius-group);background:var(--canvas);}
.reference-diff section:last-child {background:var(--accent-soft);}
pre {margin:var(--space-2) 0 0;white-space:pre-wrap;overflow-wrap:anywhere;max-height:35vh;overflow:auto;}
footer {justify-content:flex-end;}
</style>
