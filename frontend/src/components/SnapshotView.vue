<script setup lang="ts">
import { computed, inject, ref, shallowRef } from "vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { errorMessage } from "../lib/errors";
import { editableText } from "../lib/projectText";
import { compareFiles, prepareRollback, snapshotPair } from "../lib/projectSnapshot";
import { inheritPaperCopies } from "../lib/libraryCopies";
import { writeGroup } from "../lib/revisionGroup";
import type { ProjectSnapshot } from "../lib/types";
import DiffViewer from "./DiffViewer.vue";

const props=defineProps<{
  base:ProjectSnapshot;
  hasDraft:(path:string)=>boolean;
  reload:()=>Promise<void>;
  seedCopy?:(root:string)=>Promise<void>;
}>();
const emit=defineEmits<{run:[action:()=>Promise<void>];notice:[text:string]}>();
const bridge=inject(BridgeKey)!;
const workspace=inject(WorkspaceKey)!;
const project=workspace.state.project!;
const root=project.root;
const disk=shallowRef<ProjectSnapshot>();
const rows=computed(()=>disk.value?compareFiles(project,props.base,disk.value):[]);
const chosen=ref<string[]>([]);
const shown=ref(50);
const mode=ref<"restore"|"fork"|"">("");
const confirm=ref(false);
const local=ref(true);
const include=ref(true);
const name=ref("");
const target=ref("");
const shareCards=ref(true);
const contextWarning=ref("");
const pair=shallowRef<{path:string;before:string;after:string}>();
function check() {
  if (workspace.state.project?.root!==root) throw new Error("已切换项目，请重新打开快照。");
}
async function inspect(){
  check();
  if (!bridge.captureProjectSnapshot) return;
  disk.value=undefined;
  pair.value=undefined;
  confirm.value=false;
  shown.value=50;
  const latest=await bridge.captureProjectSnapshot(root,true);
  check();
  disk.value=latest;
  chosen.value=rows.value.filter(r=>r.eligible&&!props.hasDraft(r.path)).map(r=>r.path);
  mode.value="restore";
}
async function compare(path:string){
  check();
  if (!disk.value) return;
  pair.value=undefined;
  pair.value={...await snapshotPair(bridge,project,props.base,disk.value,path),path};
}
async function restore(){
  check();
  if(!disk.value||!confirm.value||!chosen.value.length) return;
  confirm.value=false;
  const edits=await prepareRollback(bridge,project,props.base,disk.value,chosen.value,props.hasDraft);
  const recorded=await writeGroup(bridge,root,edits,path=>workspace.state.project?.root===root&&!props.hasDraft(path));
  mode.value="";
  pair.value=undefined;
  disk.value=undefined;
  check();
  const active=workspace.state.selectedPath;
  if (active && edits.some(row=>row.path===active) && !props.hasDraft(active))
    await workspace.reloadCode(active,{throwOnError:true});
  emit("notice","已回退 "+edits.length+" 份源码，当前卡片和笔记已保留。请复核相关连线。"+(recorded?"":"本次记录状态待核对。"));
  await props.reload();
}
async function create(){
  check();
  if (!name.value.trim() || !bridge.forkProjectSnapshot) return;
  target.value="";
  contextWarning.value="";
  const path=await bridge.forkProjectSnapshot(root,props.base.id,name.value.trim(),local.value);
  if (!path) return;
  target.value=path;
  if(shareCards.value){
    try{await inheritPaperCopies(root,path,props.base);}
    catch(e){contextWarning.value="已创建副本，论文库关联需手动检查。"+errorMessage(e);}
  }
  if (props.seedCopy && include.value) {
    try {await props.seedCopy(path);}
    catch(e) {contextWarning.value="副本已创建，未能带入本机记录。"+errorMessage(e);}
  }
  emit("notice","已从快照另建独立项目，原项目保持不变。");
}
async function open(){
  check();
  if (!target.value) return;
  if (workspace.state.tree?.entries.some(e=>e.kind==="file"&&props.hasDraft(e.path)))
    throw new Error("请先处理当前项目的源码草稿，再打开研究副本。");
  await workspace.openRecent(target.value);
  if (workspace.state.project?.root!==target.value)
    throw new Error("可从「打开项目文件夹」选择 "+target.value+"。"+(workspace.state.error??""));
}
</script>

<template>
  <div class="snapshot-view">
    <div class="study-row">
      <strong>项目快照</strong>
      <span :title="base.id">{{ base.id.slice(0,10) }} · {{ Object.keys(base.files).length }} 个文件 · {{ (base.bytes/1048576).toFixed(2) }} MiB</span>
      <small v-if="base.revision">{{ base.branch }} · {{ base.revision }}{{ base.dirty?' · 有本地修改':'' }}</small>
      <button type="button" :aria-pressed="mode==='restore'" @click="emit('run',inspect)">核对项目变化</button>
      <button type="button" :aria-pressed="mode==='fork'" @click="mode='fork';confirm=false">从快照另建项目</button>
    </div>
    <template v-if="mode==='restore' && disk">
      <p v-if="!rows.length">磁盘上的项目文件与快照一致。</p>
      <template v-else>
        <p>共 {{ rows.length }} 项变化。仅勾选两边都有的源码。论文、笔记、卡片、新增和移走的文件保持现状。</p>
        <div class="snapshot-files">
          <div v-for="row in rows.slice(0,shown)" :key="row.path" class="snapshot-file">
            <label>
              <input v-if="row.eligible" v-model="chosen" type="checkbox" :value="row.path" :disabled="hasDraft(row.path)" @change="confirm=false">
              <span>{{ row.path }}</span>
            </label>
            <small>{{ hasDraft(row.path)?'有草稿':row.kind }}</small>
            <button v-if="row.kind==='已变化'&&editableText(row.path)" type="button" :aria-pressed="pair?.path===row.path"
              @click="emit('run',()=>compare(row.path))">看差异</button>
          </div>
          <button v-if="shown<rows.length" @click="shown+=50">再显示 50 项</button>
        </div>
        <template v-if="pair">
          <small>{{ pair.path }}　左侧为当前磁盘，右侧为快照</small>
          <DiffViewer :key="pair.path" class="snapshot-diff" side-by-side :path="pair.path" :original="pair.before" :modified="pair.after" focus-change/>
        </template>
        <div v-if="!confirm" class="study-row">
          <button :disabled="!chosen.length" @click="confirm=true">回退所选 {{ chosen.length }} 份源码…</button>
          <button @click="chosen=[]">清空选择</button>
        </div>
        <template v-else>
          <p>将以下文件覆盖为快照内容。回退前会保存当前版本。若文件再次变化，整组停止。</p>
          <blockquote>{{ chosen.join('、') }}</blockquote>
          <button class="primary-button" @click="emit('run',restore)">确认回退所选源码</button>
          <button @click="confirm=false">取消</button>
        </template>
      </template>
    </template>
    <form v-else-if="mode==='fork'" @submit.prevent="emit('run',create)">
      <p>还原当时的论文、源码、关联、卡片和项目文档。跳过隐藏文件、Git 历史和构建目录。不会带入 Agent 授权。</p>
      <div class="study-row">
        <label class="study-field">新项目目录名<input v-model="name" maxlength="80" required placeholder="例如，反向采样第二版"></label>
        <label><input v-model="local" type="checkbox">放在本机研究副本目录</label>
        <label><input v-model="shareCards" type="checkbox">保留可共享卡片的更新提示</label>
        <label v-if="seedCopy"><input v-model="include" type="checkbox">带入此条研究记录</label>
        <button type="submit" class="primary-button" :disabled="!name.trim()">{{ local?'创建研究副本':'选择位置并创建副本' }}</button>
      </div>
      <div v-if="target" class="study-row">
        <span class="snapshot-target">{{target}}</span>
        <button type="button" @click="emit('run',open)">打开研究副本</button>
      </div>
      <p v-if="contextWarning" role="alert">{{contextWarning}}</p>
    </form>
  </div>
</template>

<style scoped>
.snapshot-view { margin-block:var(--space-3); border-block:1px solid var(--line); padding:var(--space-3) 0; }
.snapshot-files { max-height:220px; overflow:auto; margin-bottom:var(--space-3); }
.snapshot-file { display:grid; grid-template-columns:minmax(0,1fr) auto 80px; align-items:center; gap:var(--space-2); min-height:var(--control-default); }
.snapshot-file label { display:flex; align-items:center; gap:var(--space-2); }
.snapshot-file > small { font-size:var(--type-meta); }
.snapshot-diff { height:clamp(220px,34vh,440px); margin-block:var(--space-2); }
.snapshot-target { flex:1; user-select:all; }
</style>
