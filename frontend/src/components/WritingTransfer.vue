<script setup lang="ts">
import {computed,inject,ref,shallowRef,watch} from "vue";
import {BridgeKey} from "../lib/bridge";
import {WorkspaceKey} from "../composables/useWorkspace";
import type {TheoryLinksView} from "../lib/types";
import type {Reference} from "../lib/writing";
import {adoptArchive,describeArchive,prepareTransfer,publishTransfer,readArchive,type Transfer} from "../lib/researchTransfer";

const props=defineProps<{root:string;view:TheoryLinksView;hasDraft:(path:string)=>boolean;
  doc:string;saved:string|null;pending:boolean}>();
const emit=defineEmits<{run:[action:()=>Promise<void>];notice:[message:string];adopt:[sources:Reference[]];json:[]}>();
const bridge=inject(BridgeKey)!;
const workspace=inject(WorkspaceKey)!;
const plan=shallowRef<Transfer>();
const record=shallowRef<{checksum:string;changed:boolean;summary:ReturnType<typeof describeArchive>}>();
const name=ref("");
const local=ref(false);
const done=ref("");
const files=computed(()=>plan.value?Object.keys(plan.value.inventory.files):[]);
const fileCount=computed(()=>files.value.length);
const count=(n:ReturnType<typeof describeArchive>)=>n.history+" 条修改 · "+n.tasks+" 份研究记录 · "+n.goals+" 个目标";
watch(()=>[props.doc,props.saved,props.pending],()=>{plan.value=undefined;done.value="";});

async function preview(){
  done.value="";
  plan.value=undefined;
  record.value=undefined;
  if(props.pending)throw new Error("请先保存文稿，确保研究包包含这次修改。");
  const fresh=await prepareTransfer(bridge,props.root,props.view,props.hasDraft,props.doc,props.saved);
  name.value||="Heron-"+fresh.inventory.id.slice(0,10);
  plan.value=fresh;
}
async function publish(){
  if(!plan.value||props.pending)return;
  try{
    const path=await publishTransfer(bridge,props.root,plan.value,name.value,local.value,props.hasDraft);
    if(!path){emit("notice","已取消导出。");return;}
    plan.value=undefined;
    done.value=path;
    emit("notice","研究包已保存。可以直接打开新目录。");
  }catch(e){plan.value=undefined;throw e;}
}
async function open(){
  if(!done.value||workspace.state.project?.root!==props.root)return;
  if(props.pending||workspace.state.tree?.entries.some(e=>e.kind==="file"&&props.hasDraft(e.path)))
    throw new Error("请先保存项目中的草稿。");
  const path=done.value;
  await workspace.openRecent(path);
  if(workspace.state.project?.root!==path)throw new Error("可用「打开项目文件夹」选择 "+path+"。");
}
async function inspect(){
  plan.value=undefined;
  record.value=undefined;
  done.value="";
  const current=await readArchive(bridge,props.root);
  if(!current){emit("notice","这个项目没有随附研究记录。");return;}
  record.value={checksum:current.checksum,changed:current.changed,summary:describeArchive(current.file)};
}
async function adopt(){
  if(!record.value)return;
  const sources=await adoptArchive(bridge,props.root,record.value.checksum);
  record.value=undefined;
  emit("adopt",sources);
  emit("notice","已加入 "+sources.length+" 份只读材料。可从左栏引用。");
}
</script>
<template>
  <details class="writing-transfer">
    <summary>导出研究包</summary>
    <div class="transfer-body">
      <p>整份项目可离线打开。包含磁盘上的论文、源码、卡片、文稿、图片，以及本机研究记录和旧版源码。请先检查私密内容。</p>
      <div class="study-row">
        <button :disabled="pending" @click="emit('run',preview)">预览完整项目</button>
        <button @click="emit('run',inspect)">校验随附记录</button>
        <details><summary>仅导出关联材料</summary>
          <p>包含当前文稿、已关联的原文与源码、图片和研究历史。</p>
          <button @click="emit('json')">确认导出 JSON</button>
        </details>
      </div>
      <p v-if="pending">完整导出前请先保存当前文稿。</p>
      <template v-if="plan">
        <strong>{{fileCount}} 个文件 · {{(plan.inventory.bytes/1048576).toFixed(1)}} MiB</strong>
        <p>{{count(plan.summary)}} · 放在 .heron-archive/records.json</p>
        <p v-if="plan.inheritedChanges">原研究包的文件有过修改，旧记录仅供参考。</p>
        <details><summary>核对文件清单</summary>
          <ul class="transfer-list"><li v-for="f in files" :key="f">{{f}}</li></ul>
        </details>
        <p>不含隐藏目录、Git 历史、构建缓存、外部资料库、权限和本机快照数据库。验证材料仅保留路径。</p>
        <div class="study-row">
          <input v-model="name" maxlength="80" aria-label="导出目录名称">
          <label><input v-model="local" type="checkbox">保存在本机研究副本目录</label>
          <button class="primary-button" :disabled="!name.trim()" @click="emit('run',publish)">
            {{local?'确认导出到本机':'选择位置并导出'}}
          </button>
        </div>
      </template>
      <template v-if="done">
        <p class="transfer-result">{{done}}</p>
        <button @click="emit('run',open)">打开导出的项目</button>
      </template>
      <template v-if="record">
        <strong>{{count(record.summary)}}</strong>
        <p>{{record.changed?'项目文件与导出时不同，请复核原文和源码。':'项目文件与清单一致。'}}校验只检查文件是否变化。归档只供查阅，不会覆盖现有研究记录。</p>
        <button @click="emit('run',adopt)">加入只读记录</button>
      </template>
    </div>
  </details>
</template>
<style scoped>
.writing-transfer[open] { flex:1 1 100%; min-width:0; }
.writing-transfer summary { color:var(--muted); cursor:pointer; padding:var(--space-1) 0; }
.writing-transfer summary:hover { color:var(--accent-strong); }
.transfer-body { background:var(--shell); padding:var(--space-3); margin-top:var(--space-2); border-radius:var(--radius-group); }
.transfer-list { margin-block:var(--space-1); padding-inline-start:var(--space-5); max-height:24vh; overflow:auto; font:var(--type-meta)/1.65 var(--mono); }
.transfer-body details { margin-bottom:var(--space-2); }
.transfer-body .study-row > details { margin:0; }
.transfer-result { user-select:text; overflow-wrap:anywhere; }
</style>
