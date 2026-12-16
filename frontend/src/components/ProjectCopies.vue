<script setup lang="ts">
import { computed, inject, ref } from "vue";
import { BridgeKey } from "../lib/bridge";
import { WorkspaceKey } from "../composables/useWorkspace";
import { errorMessage } from "../lib/errors";
import { inheritPaperCopies } from "../lib/libraryCopies";
import { roles,recordSource } from "../lib/sourceScope";
import type { Revision } from "../lib/researchHistory";
import GitWorktree from "./GitWorktree.vue";

const props=defineProps<{row?:Revision; standalone?:boolean; sourceOnly?:boolean}>();
const emit=defineEmits<{run:[action:()=>Promise<void>]}>();
const bridge=inject(BridgeKey)!;
const workspace=inject(WorkspaceKey)!;
const root=workspace.state.project?.root??null;
const mode=ref(props.sourceOnly ? "extra" : "project");
const name=ref("");
const role=ref<string>("参考实现");
const result=ref("");
const shareCards=ref(true);
const summary=computed(()=>props.sourceOnly?"从本机复制源码文件夹":props.standalone?"先复制源码，再导入":"项目副本与多份源码");
const execute=async()=>{
  if (!bridge.researchCopy || !name.value.trim()) return;
  result.value="";
  try {
    const extra=mode.value==="extra";
    const snapshot=mode.value==="snapshot";
    if (snapshot && props.row?.status!=="saved") throw new Error("请选择已保存的文件版本。");
    if ((workspace.state.project?.root??null)!==root) throw new Error("项目已变化，请重新打开。");
    const path=await bridge.researchCopy(root,name.value.trim(),extra,snapshot?[props.row!.path,props.row!.after]:null);
    if (!path) return;
    result.value=extra?"已添加源码到 "+path:"已创建独立副本 "+path+"。"+(props.standalone?"请用「导入本地源码目录」选择该副本。":"用「打开项目文件夹」选取该目录。");
    if(!extra&&root&&!props.standalone&&shareCards.value){
      try {await inheritPaperCopies(root,path);}
      catch(e){result.value+=" 论文库关联需手动检查。"+errorMessage(e);}
    }
    if (extra && root && workspace.state.project?.root===root) {
      await workspace.refresh({throwOnError:true,sourceAdded:true});
      try { await recordSource(root,{path:"code/"+name.value.trim(),role:role.value,imported:new Date().toISOString()}); }
      catch { result.value+="，角色记录未保存。"; }
    }
    name.value="";
  } catch(e) {result.value=errorMessage(e);}
};
</script>
<template>
  <details v-if="bridge.researchCopy" class="copy-project">
    <summary>{{ summary }}</summary>
    <form @submit.prevent="emit('run',execute)">
      <label v-if="!standalone && !sourceOnly" class="study-field">操作<select v-model="mode" @change="result=''">
        <option value="project">复制已保存的项目</option>
        <option value="snapshot" :disabled="row?.status!=='saved'">从所选版本另建项目</option>
        <option value="extra">添加另一份源码</option>
      </select></label>
      <label class="study-field">新目录名称<input required maxlength="80" v-model="name" placeholder="例如 ddpm-reference"></label>
      <label v-if="mode==='extra'" class="study-field">仓库角色<select v-model="role"><option v-for="r in roles" :key="r">{{ r }}</option></select></label>
      <p v-if="standalone">先选择源目录，再选择新副本的上级目录。不会修改源目录。</p>
      <p v-else-if="mode==='extra'">选择本地源码文件夹，将其复制到当前项目的 code/{{ name.trim() || '新目录' }}。</p>
      <p v-else>将论文、源码、卡片和文档复制到新目录。保留项目原名。未保存的草稿、本机历史和授权不会带入。</p>
      <label v-if="!standalone&&mode!=='extra'"><input v-model="shareCards" type="checkbox">沿用允许共享的论文库卡片设置</label>
      <p v-if="mode==='snapshot' && row">仅将 {{ row.path }} 恢复至 {{ new Date(row.date).toLocaleString() }}。保留最新笔记，请复核关联。</p>
      <p>跳过点号开头的文件、Git 历史、虚拟环境、依赖与常见构建目录。遇链接停止。单文件上限 64 MiB，总计 256 MiB。</p>
      <button :disabled="!name.trim() || (mode==='snapshot' && row?.status!=='saved')">{{mode==='extra'?'选择源码目录并复制':'选择位置并创建副本'}}</button>
      <p v-if="result" role="status">{{ result }}</p>
    </form>
  </details>
  <GitWorktree v-if="standalone" />
</template>
<style scoped>
.copy-project {margin-block:var(--space-3);overflow-wrap:anywhere;}
summary {cursor:pointer;color:var(--accent-strong);padding-block:var(--space-2);}
label {display:grid;gap:var(--space-1);}
input,select {max-width:100%;min-width:0;box-sizing:border-box;font:inherit;color:inherit;}
p {font-size:var(--type-meta);line-height:var(--line-ui);color:var(--muted);}
button {background:var(--accent-soft);border:0;border-radius:var(--radius-control);font:inherit;min-height:var(--control-default);color:var(--accent-strong);cursor:pointer;}
button:disabled {opacity:.5;}
</style>
