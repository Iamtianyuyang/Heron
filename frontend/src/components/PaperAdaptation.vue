<script setup lang="ts">
import { computed,inject,onMounted,ref,shallowRef,watch } from "vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { newSourcePath } from "../lib/newSource";
import { revision,writeRevision } from "../lib/researchHistory";
import { localResearch } from "../lib/researchStore";
import { saveTheoryRegistry } from "../lib/theoryRegistrySave";
import { adaptationKey,attachAdaptation,findPrior,replaceImplementation,type Adaptation,type PriorImplementation } from "../lib/paperAdaptation";
import { newWireRecord,saveWireRecord } from "../lib/wireReview";
import { basename,extensionOf } from "../lib/files";
import { errorMessage } from "../lib/errors";
import DiffViewer from "./DiffViewer.vue";
import SourceExcerpt from "./SourceExcerpt.vue";

const props=defineProps<{prior:PriorImplementation;hasDraft:(path:string)=>boolean}>();
const emit=defineEmits<{close:[];open:[path:string,line:number,link?:string];notice:[message:string]}>();
const workspace=inject(WorkspaceKey)!;
const bridge=inject(BridgeKey)!;
const {state}=workspace;
const project=state.project!;
const root=project.root;
const prior=props.prior;
const index=ref(0);
const link=computed(()=>prior.links[index.value]);
const code=computed(()=>link.value.code);
const folder=computed(()=>code.value.path.split("/").slice(0,-1).join("/"));
const key=computed(()=>adaptationKey(root,prior,link.value));
const modal=ref<HTMLDialogElement>();
const saved=shallowRef<Adaptation>();
const text=ref("");
const filename=ref("");
const working=ref(false);
const ready=ref(false);
const opened=ref(false);
const failure=ref("");
const dirty=computed(()=>text.value!==(saved.value?.text??code.value.snippet));
const changed=computed(()=>text.value!==code.value.snippet);
const ask=ref(false);
const created=computed(()=>saved.value?.created);
const context=shallowRef<{body:string;first:number;focus:[number,number]}>();
const columns=ref(false);
const creating=ref(false);
function usable(){
  if(state.project?.root!==root||state.theoryPath!==prior.current.theory.path)
    throw new Error("项目或论文已切换，请重新打开。");
}
async function perform(action:()=>Promise<void>){
  if(working.value)return;
  working.value=true;
  failure.value="";
  try{usable();await action();}
  catch(e){failure.value=errorMessage(e);}
  finally{working.value=false;}
}
async function load(){
  ready.value=false;
  saved.value=undefined;
  const row=await localResearch.get<Adaptation>("study",key.value);
  if(row&&row.base!==code.value.snippet)throw new Error("原实现已更新，请先核对旧草稿。");
  saved.value=row;
  text.value=row?.text??code.value.snippet;
  context.value=undefined;
  try{
    guarded(code.value.path);
    const source=(await bridge.readProjectFile(code.value.path)).content;
    const {start,end}=replaceImplementation(source,link.value,code.value.snippet);
    if(!props.hasDraft(code.value.path)){
      const first=Math.max(1,start-7);
      context.value={first,body:source.split(/\r?\n/).slice(first-1,end+24).join("\n"),focus:[start,end]};
    }
  } catch { /* Only show the saved excerpt if the current source doesn't match it. */ }
  filename.value=basename(code.value.path).replace(/(\.[^.]+)$/,"_v2$1");
  ready.value=true;
}
onMounted(()=>void perform(load));
watch(index,()=>void perform(load));
function edit(){
  columns.value=window.innerWidth>=850;
  ask.value=creating.value=false;
  failure.value="";
  opened.value=true;
  modal.value?.showModal();
}
function cancel(){
  if(working.value)return;
  if(dirty.value){ask.value=true;return;}
  opened.value=false;
  modal.value?.close();
}
async function save(copy?:Adaptation["created"]){
  const next:Adaptation={base:code.value.snippet,text:text.value,updated:new Date().toISOString(),created:copy};
  if(!await localResearch.putIfCurrent("study",key.value,saved.value,next))
    throw new Error("这份草稿已在其他窗口更改。请复制保留当前文字后重新打开。");
  saved.value=next;
  ask.value=false;
}
function saveDraft(){
  if(!created.value&&ready.value)void perform(()=>save());
}
function guarded(path:string){
  if(props.hasDraft(path))throw new Error("请先保存或处理文件中的草稿。");
}
async function create(){
  if(!ready.value||created.value||!changed.value)return;
  const path=newSourcePath(folder.value,filename.value,state.tree?.entries??[],project.codeRoots);
  if(extensionOf(path)!==extensionOf(code.value.path))throw new Error("请保留原文件的扩展名。");
  guarded(code.value.path);
  const original=(await bridge.readProjectFile(code.value.path)).content;
  const result=replaceImplementation(original,link.value,text.value);
  const row=revision(project,path,"",result.source,prior.current.theory.path,result.start,"create");
  await save();
  usable();
  guarded(code.value.path);
  const ok=await writeRevision(bridge,root,row);
  creating.value=false;
  try{
    await save({path,start:result.start,end:result.end});
    if(state.project?.root===root)await workspace.refresh({throwOnError:true,sourceAdded:true});
  }catch(e){
    throw new Error("已新建 "+path+"，未建立连线。"+errorMessage(e));
  }
  if(!ok)failure.value="文件已新建，请复核本机操作历史。";
}
async function connect(){
  const copy=created.value;
  if(!copy||!saved.value||dirty.value||!bridge.loadTheoryLinks)return;
  guarded(code.value.path);
  guarded(copy.path);
  const [view,original,current]=await Promise.all([bridge.loadTheoryLinks(),
    bridge.readProjectFile(code.value.path),bridge.readProjectFile(copy.path)]);
  const check=await findPrior(root,view,prior.current,prior.digest);
  if(!check?.links.some(l=>l.id===link.value.id))throw new Error("旧实现不再可用，请重新核对。");
  const target=await attachAdaptation(view,prior,link.value,copy,text.value,original.content,current.content);
  usable();
  guarded(code.value.path);
  guarded(copy.path);
  if(!await saveTheoryRegistry(target.file,root,view))throw new Error("副本已保留，关联未能写入。请重新核对。");
  const record=saveWireRecord({...newWireRecord(),intent:"待适配",detail:"由 "+prior.oldEdition+" 参考建立"},false);
  try {await localResearch.putIfCurrent("study",["implementation",root,target.link.id],undefined,record);}
  catch {emit("notice","连线已建立，复核状态未保存。");}
  emit("open",copy.path,copy.start,target.link.id);
}
</script>

<template>
  <section class="previous-code" aria-label="旧版实现参考">
    <header>
      <strong>{{prior.oldEdition}} 参考 · 待适配</strong>
      <button aria-label="关闭旧版参考" :disabled="working" @click="emit('close')">×</button>
    </header>
    <div class="match">
      <div><small>{{prior.oldEdition}}</small>{{prior.previous.theory.start.text}}</div>
      <div><small>{{prior.edition}}</small>{{prior.current.theory.start.text}}</div>
    </div>
    <div class="path">
      <select v-if="prior.links.length>1" v-model.number="index" :disabled="working" aria-label="旧版实现">
        <option v-for="(entry,n) in prior.links" :key="entry.id" :value="n">{{entry.code.path}} · L{{entry.code.start}}</option>
      </select>
      <span v-else>{{code.path}} · L{{context?.focus[0]??code.start}}–{{context?.focus[1]??code.end}}</span>
    </div>
    <SourceExcerpt :key="link.id" :first="context?.first??code.start" :text="context?.body??code.snippet" :focus="context?.focus" :path="code.path" label="旧版连线摘录"/>
    <p v-if="failure&&!modal?.open" role="alert">{{failure}}</p>
    <footer>
      <span>{{context?"高亮旧版连线 · 上下文只读":"仅旧版摘录 · 当前文件待核对"}}</span>
      <button :disabled="!ready||working" class="primary-button" @click="edit">{{created?"核对新文件":saved?"继续适配草稿":"新建适配草稿"}}</button>
    </footer>
    <dialog ref="modal" :class="{'short-draft':text.split('\n').length<12&&code.snippet.split('\n').length<12}" aria-label="适配新版实现" @cancel.prevent="cancel">
      <header>
        <strong>{{prior.current.label}}</strong>
        <span>{{created?"副本待关联":dirty?"未保存":saved?"已存到本机":"本机草稿"}}</span>
        <button :aria-pressed="columns" @click="columns=!columns">{{columns?"行内对比":"并排对比"}}</button>
        <button aria-label="关闭适配" :disabled="working" @click="cancel">×</button>
      </header>
      <div class="match">
        <div><small>{{prior.oldEdition}} · 只读</small>{{prior.previous.theory.start.text}}</div>
        <div><small>{{prior.edition}} · {{created?"已建副本":"可编辑"}}</small>{{prior.current.theory.start.text}}</div>
      </div>
      <DiffViewer v-if="ready && opened" :inert="working || undefined" :key="link.id" class="edit-draft" :original="code.snippet" :modified="text" :path="code.path"
        wrap :first-line="code.start" :side-by-side="columns" :editable-draft="!created" @draft="text=$event" @save="saveDraft"/>
      <p v-if="failure" role="alert">{{failure}}</p>
      <footer v-if="ask">
        <span>放弃这次未保存的改动？</span>
        <button @click="ask=false">继续编辑</button>
        <button @click="text=saved?.text??code.snippet;ask=false;cancel()">放弃改动</button>
      </footer>
      <footer v-else-if="created">
        <span>{{created.path}} · L{{created.start}}–{{created.end}}，尚未连线</span>
        <button :disabled="working" @click="emit('open',created.path,created.start)">查看文件</button>
        <button class="primary-button" :disabled="working" @click="perform(connect)">连到新版原文</button>
      </footer>
      <footer v-else-if="creating">
        <label>同目录新文件 <input v-model="filename" maxlength="128" :disabled="working"></label>
        <button :disabled="working" @click="creating=false">取消</button>
        <button class="primary-button" :disabled="working||!changed" @click="perform(create)">确认创建文件副本</button>
      </footer>
      <footer v-else>
        <span>仅替换副本中的这段实现，原文件保持不变。</span>
        <button :disabled="working" @click="saveDraft">保存本机草稿</button>
        <button class="primary-button" :disabled="working||!changed" @click="creating=true">另存为新文件…</button>
      </footer>
    </dialog>
  </section>
</template>

<style scoped>
.previous-code,dialog[open] {display:flex;flex-direction:column;min-width:0;min-height:0;background:var(--surface);color:var(--ink);font-size:var(--type-ui);}
.previous-code {flex:1;}
dialog {width:min(1350px,96vw);height:min(850px,92vh);padding:0;border:1px solid var(--line);border-radius:var(--radius-sheet);box-shadow:var(--shadow-popover);}
dialog.short-draft {height:clamp(380px,60vh,640px);max-height:92vh;}
dialog::backdrop {background:rgb(15 24 40 / 27%);}
header,footer,.path {display:flex;align-items:center;flex-wrap:wrap;gap:var(--space-2);padding:var(--space-2) var(--space-3);border-bottom:1px solid var(--line);}
strong,footer span {flex:1;min-width:0;overflow-wrap:anywhere;}
footer {border-top:1px solid var(--line);}
span,.path {color:var(--muted);font-size:var(--type-meta);overflow-wrap:anywhere;}
.edit-draft {min-height:0;flex:1;}
.match {display:grid;grid-template-columns:repeat(2,minmax(0,1fr));background:var(--shell);border-bottom:1px solid var(--line);}
.match div {padding:var(--space-3);max-height:17vh;overflow:auto;overflow-wrap:anywhere;}
.match div+div {border-left:1px solid var(--line);}
small {display:block;color:var(--accent-strong);margin-bottom:var(--space-1);font-size:var(--type-meta);}
p {margin:var(--space-2);color:var(--danger);overflow-wrap:anywhere;}
button,select,input {font:inherit;min-height:var(--control-default);max-width:100%;border-radius:var(--radius-control);}
button:not(.primary-button) {border:0;background:transparent;color:var(--body);cursor:pointer;padding-inline:var(--space-2);}
button:not(.primary-button):hover {background:var(--accent-soft);color:var(--accent-strong);}
select,input {border:1px solid var(--line-strong);padding-inline:var(--space-2);background:var(--surface);color:var(--ink);}
</style>

