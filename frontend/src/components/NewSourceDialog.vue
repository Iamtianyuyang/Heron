<script setup lang="ts">
import { computed, inject, onMounted, ref } from "vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import { NavigationKey } from "../composables/useNavigation";
import { BridgeKey } from "../lib/bridge";
import { newSourcePath, destinations } from "../lib/newSource";
import { revision, writeRevision } from "../lib/researchHistory";
import { errorMessage } from "../lib/errors";

const emit = defineEmits<{ close:[] }>();
const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const bridge = inject(BridgeKey)!;
const state = workspace.state;
const project = state.project!;
const choices = computed(() => destinations(state.tree?.entries ?? [],project.codeRoots,state.selectedPath));
const directory = ref(choices.value[0]);
const name = ref("main.py");
const busy = ref(false);
const dialog = ref<HTMLDialogElement>();
const field = ref<HTMLInputElement>();
const error = ref("");
const created = ref("");

onMounted(() => {
  dialog.value?.showModal();
  field.value?.select();
});

function cancel() {
  if (!busy.value) emit("close");
}

async function create() {
  if (busy.value || created.value) return;
  busy.value = true;
  error.value = "";
  try {
    if (state.project?.root !== project.root) throw new Error("项目已切换，请重新选择。");
    const path = newSourcePath(directory.value,name.value,state.tree?.entries ?? [],project.codeRoots);
    const row = revision(project,path,"","",state.theoryPath ?? "",1,"create");
    const recorded = await writeRevision(bridge,project.root,row);
    created.value=path;
    await workspace.refresh({throwOnError:true,sourceAdded:true});
    if (state.project?.root !== project.root) throw new Error("项目已切换。");
    navigation.openCode(path,1);
    if (!recorded) throw new Error("本机历史未能确认这次新建。");
    emit("close");
  } catch (cause) {
    error.value = (created.value ? created.value + " 已创建。" : "") + errorMessage(cause);
  } finally {
    busy.value=false;
  }
}
</script>

<template>
  <dialog ref="dialog" aria-labelledby="file-title" class="new-source" @cancel.prevent="cancel">
    <form @submit.prevent="create">
      <h2 id="file-title">新建源码文件</h2>
      <label>目录
        <select v-model="directory" :disabled="busy || !!created">
          <option v-for="choice in choices" :key="choice" :value="choice">{{ choice || '项目根目录' }}</option>
        </select>
      </label>
      <label>文件名
        <input ref="field" v-model="name" spellcheck="false" autocomplete="off" required maxlength="128"
          :disabled="busy || !!created" @input="error=''">
      </label>
      <p v-if="error" role="alert">{{ error }}</p>
      <small v-else>{{ project.name }} / {{ directory ? directory + ' / ' : '' }}{{ name.trim() }}</small>
      <footer>
        <button type="button" class="secondary-button" :disabled="busy" @click="cancel">{{ created?'关闭':'取消' }}</button>
        <button v-if="!created" class="primary-button" :disabled="busy || !name.trim() || state.treeLoading">创建并打开</button>
      </footer>
    </form>
  </dialog>
</template>

<style scoped>
.new-source { width:min(388px,92vw); padding:var(--space-5); border:1px solid var(--line);
  border-radius:var(--radius-sheet); color:var(--ink); background:var(--surface); box-shadow:var(--shadow-popover); }
.new-source::backdrop { background:rgb(15 24 40 / 26%); }
h2 { font-size:var(--type-section); margin:0; }
form { display:grid; gap:var(--space-3); }
label { display:grid; gap:var(--space-1); min-width:0; }
input, select { min-width:0; width:100%; border-radius:var(--radius-control); padding:var(--space-2);
  font:inherit; color:inherit; background:var(--surface); border:1px solid var(--line-strong); }
p, small { font-size:var(--type-meta); line-height:var(--line-ui); color:var(--muted); overflow-wrap:anywhere; margin:0; }
p { color:var(--danger); }
footer { display:flex; justify-content:flex-end; gap:var(--space-2); }
</style>
