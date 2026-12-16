<script setup lang="ts">
import {computed,inject,ref,shallowRef,watch} from "vue";
import {BridgeKey} from "../lib/bridge";
import {locations} from "../lib/knowledgeLibrary";
import {localResearch} from "../lib/researchStore";
import type {Paper} from "../lib/paperLibrary";
import type {OriginalPaper} from "../lib/types";
import {itemURL,libraryName,parseItem,readZotero,validGroup,type Packet,type Pair,type Row} from "../lib/zotero";
import ZoteroExchange from "./ZoteroExchange.vue";

const props=defineProps<{busy:boolean;library:Paper[];initial?:string;save:(p:Paper)=>Promise<void>;
  reference:(file:OriginalPaper)=>Promise<Paper>;pin:(paper:Paper,row:Row)=>Promise<void>}>();
const emit=defineEmits<{run:[fn:()=>Promise<void>];notice:[text:string];open:[paper:Paper]}>();
const api=inject(BridgeKey)!;
const directory=locations().active;
const shared=ref(false),number=ref(""),query=ref(""),paperId=ref(props.initial??"");
const group=computed(()=>shared.value?number.value.trim():"");
const enabled=computed(()=>validGroup(group.value)&&(!shared.value||!!group.value));
const here=computed(()=>props.library.find(p=>p.id===paperId.value));
const item=shallowRef<Row>(),packet=shallowRef<Packet>(),attachments=shallowRef<Packet>();
const server=ref(""),start=ref(0),fileStart=ref(0);
const selectedFile=ref("");
const known=shallowRef<Pair>();
const linkKey=(id:string)=>["zotero-link",directory,id];
const address=computed(()=>item.value?itemURL(group.value,item.value.key):"");
const matched=computed(()=>props.library.filter(p=>address.value&&p.zotero===address.value));
const bound=computed(()=>{
  const v=known.value;
  return v&&here.value?.zotero===address.value&&v.group===group.value&&v.server===server.value&&v.key===item.value?.key?v:undefined;
});
const check=()=>{if(directory!==locations().active)throw new Error("知识库已切换，请重新打开。");};
function reset(){
  item.value=packet.value=attachments.value=undefined;
  start.value=fileStart.value=0;server.value=selectedFile.value="";
  emit("notice","");
}
watch([shared,number,query],reset,{flush:"sync"});
let seq=0;
watch(paperId,async id=>{
  const current=++seq;
  known.value=undefined;
  if(!id)return;
  try{
    const value=await localResearch.get<Pair>("study",linkKey(id));
    if(current===seq)known.value=value;
  }catch{emit("notice","无法读取文献关系，请重新打开。");}
},{immediate:true});
function run(fn:()=>Promise<void>){emit("run",fn);}
async function search(offset=0,expected?:string){
  check();
  if(!enabled.value||!query.value.trim())return;
  const link=parseItem(query.value);
  if(link&&link.group!==group.value)throw new Error("链接属于"+libraryName(link.group)+"，请先明确选择该文库。");
  const pinned=expected??(offset?server.value:"");
  reset();
  const target={group:group.value,server:pinned};
  const data=await readZotero(api,link?{...target,action:"item",key:link.key}:
    {...target,action:"search",query:query.value.trim(),start:offset});
  check();
  server.value=data.server;packet.value=data;start.value=offset;
  if(link&&data.rows[0])select(data.rows[0]);
}
function select(value:Row){
  item.value=value;
  attachments.value=undefined;fileStart.value=0;selectedFile.value="";
  if(!here.value&&matched.value.length===1)paperId.value=matched.value[0].id;
  emit("notice","");
}
async function reopen(){
  const pair=known.value;
  if(!pair)return;
  const url=itemURL(pair.group,pair.key);
  if(here.value?.zotero!==url)throw new Error("本机文献标识有变化，请重新选择。");
  shared.value=!!pair.group;number.value=pair.group;query.value=url;
  await search(0,pair.server);
}
async function loadFiles(offset=0){
  check();
  if(!item.value)return;
  attachments.value=await readZotero(api,{group:group.value,server:server.value,action:"attachments",key:item.value.key,start:offset});
  fileStart.value=offset;
}
async function openTarget(key:string,pdf=false){
  if(!api.openZoteroItem||!enabled.value)throw new Error("需要本机 Zotero。");
  await api.openZoteroItem(group.value,key,pdf);
}
async function bind(paper:Paper,attachment?:string){
  check();
  const current=item.value;if(!current)return;
  const link:Pair={server:server.value,group:group.value,key:current.key};
  const key=linkKey(paper.id);
  const previous=await localResearch.get<Pair>("study",key);
  if(attachment)link.attachment=attachment;
  else if(previous?.server===link.server&&previous.group===link.group&&previous.key===link.key&&previous.attachment)
    link.attachment=previous.attachment;
  if(paper.zotero!==address.value)await props.save({...paper,zotero:address.value});
  check();
  if(!await localResearch.putIfCurrent("study",key,previous,link))throw new Error("另一个窗口已更新关系，请重新核对。");
  paperId.value=paper.id;
  ++seq;
  known.value=link;
  selectedFile.value="";
  emit("notice","已在本机记录文献关系。笔记、卡片和标签不会自动发出。");
}
async function reference(attachment:Row){
  if(!item.value||!api.selectZoteroPdf||attachment.parent!==item.value.key)throw new Error("请重新选择原附件。");
  check();
  const chosen=await api.selectZoteroPdf(group.value,server.value,attachment.key,item.value.key);
  if(!chosen)return;
  check();
  const paper=await props.reference(chosen);
  if(paper.zotero&&paper.zotero!==address.value){
    paperId.value=paper.id;
    selectedFile.value=attachment.key;
    emit("notice","此 PDF 已有其他文献标识，请核对后再切换关联。");
    return;
  }
  await bind(paper,attachment.key);
}
function refresh(row:Row){
  if(row.key===item.value?.key)item.value=row;
}
</script>

<template>
  <div class="zotero-desk" :inert="busy || undefined">
    <aside>
      <h3>本机文库</h3>
      <form @submit.prevent="run(()=>search())">
        <select aria-label="选择 Zotero 文库" v-model="shared">
          <option :value="false">个人文库</option>
          <option :value="true">群组文库</option>
        </select>
        <input v-if="shared" v-model="number" aria-label="Zotero 群组编号" maxlength="15" placeholder="群组编号" inputmode="numeric">
        <input v-model="query" aria-label="Zotero 题名或条目链接" maxlength="150" placeholder="题名、作者或 Zotero 条目链接" type="search">
        <button class="primary-button" :disabled="!enabled||!query.trim()">查找文献</button>
      </form>
      <small>仅查询选中的本机文库。共享与个人文库分别设置。</small>
      <button v-if="known&&!bound" class="open-linked" @click="run(reopen)">读取已关联条目 · {{libraryName(known.group)}} · {{known.key}}</button>
      <template v-if="packet">
        <p v-if="!packet.rows.length">这页没有匹配的文献。</p>
        <button v-for="row in packet.rows" :key="row.key" class="zotero-result" :aria-pressed="item?.key===row.key" @click="select(row)">
          <b>{{row.title}}</b><small>{{row.authors||row.kind}} · {{row.key}}</small>
        </button>
        <div class="controls" v-if="start||packet.more">
          <button :disabled="start===0" @click="run(()=>search(start-20))">上一页</button>
          <span>第 {{start/20+1}} 页</span>
          <button :disabled="!packet.more" @click="run(()=>search(start+20))">下一页</button>
        </div>
      </template>
    </aside>
    <main>
      <div v-if="!item" class="intro">
        <h2>在 Heron 中读 Zotero 论文</h2>
        <p>在左侧查找文献，选择 PDF 附件，或与库中已有论文关联。引用的原始文件仍留在 Zotero。</p>
        <p>未开启本机接口时，可返回论文库，在论文「信息」中导入 Zotero JSON。</p>
        <p v-if="here">当前论文 · {{here.title}}</p>
      </div>
      <template v-else>
        <small>{{libraryName(group)}} · {{item.key}} · {{server?'版本 '+item.version:'只读接口'}}</small>
        <h2>{{item.title}}</h2>
        <p>{{item.authors}}</p>
        <div class="controls">
          <button @click="run(()=>openTarget(item!.key))">在 Zotero 中打开条目 ↗</button>
          <button @click="run(()=>loadFiles())">查看 PDF 附件</button>
          <button v-for="p in matched" :key="p.id" @click="emit('open',p)" :title="p.title">在 Heron 中打开{{matched.length>1?' · '+p.name:''}} ↗</button>
        </div>
        <section v-if="attachments">
          <div class="file" v-for="f in attachments.rows" :key="f.key">
            <strong>{{f.title||f.key}}</strong>
            <button @click="run(()=>openTarget(f.key,true))">打开附件 ↗</button>
            <button @click="run(()=>reference(f))">引用这份 PDF</button>
          </div>
          <div v-if="attachments.more||fileStart" class="controls">
            <button v-if="fileStart" @click="run(()=>loadFiles(fileStart-20))">上一批附件</button>
            <button v-if="attachments.more" @click="run(()=>loadFiles(fileStart+20))">更多附件</button>
          </div>
          <p v-if="!attachments.rows.length">未找到 PDF 附件。</p>
        </section>
        <section>
          <label>Heron 论文
            <select aria-label="Heron 论文" v-model="paperId" @change="selectedFile=''">
              <option value="">选择库中已有论文</option>
              <option v-for="p in library" :key="p.id" :value="p.id">{{p.title}} · {{p.id.slice(0,8)}}</option>
            </select>
          </label>
          <p v-if="here&&!bound">{{here.zotero?'原标识 '+here.zotero+'，改为 ':''}}{{address}}</p>
          <button v-if="here&&(!bound||selectedFile)" @click="run(()=>bind(here!,selectedFile))">确认关联本机论文</button>
        </section>
        <ZoteroExchange v-if="bound&&here" :key="JSON.stringify([bound,here.id])"
          :paper="here" :target="bound" :item="item" :save="save" :location="directory" :attachments="attachments?.rows??[]"
          @run="run" @notice="emit('notice',$event)" @refresh="refresh" :pin="row=>pin(here!,row)" @load-files="run(()=>loadFiles())"/>
      </template>
    </main>
  </div>
</template>
<style scoped>
.zotero-desk{display:grid;flex:1;min-height:0;grid-template-columns:clamp(232px,27%,330px) minmax(0,1fr);font-size:var(--type-ui);}
aside,main{overflow:auto;padding:var(--space-5);min-width:0;overflow-wrap:anywhere;}
aside{background:var(--shell);border-right:1px solid var(--line);}
h2,h3,p{margin:0 0 var(--space-3);line-height:var(--line-ui);}
h2{font-size:var(--type-section);letter-spacing:0;}
h3{font-size:var(--type-ui);}
small,p{display:block;color:var(--muted);line-height:1.6;}
small{margin-block:var(--space-2);}
form,label{display:grid;gap:var(--space-2);}
.controls,.file{display:flex;flex-wrap:wrap;align-items:center;gap:var(--space-2);}
.file strong{flex:1;}
section{border-top:1px solid var(--line);margin-top:var(--space-4);padding-top:var(--space-4);}
.intro{max-width:52ch;margin:10vh auto;}
.open-linked,.zotero-result{display:block;text-align:left;width:100%;margin-block:var(--space-2);}
.zotero-result b,.zotero-result small{display:block;white-space:normal;overflow-wrap:anywhere;margin:0;}
.zotero-result{padding:var(--space-3);}
.zotero-desk :deep(:is(button,input,select)){border-radius:var(--radius-control);color:var(--ink);font:inherit;max-width:100%;
  min-width:0;min-height:var(--control-default);padding:var(--space-1) var(--space-2);}
.zotero-desk :deep(:is(input,select)){background:var(--surface);border:1px solid var(--line-strong);}
.zotero-desk :deep(button){background:var(--surface);border:1px solid var(--line);cursor:pointer;}
.zotero-desk :deep(button:hover:enabled),.zotero-desk :deep(button[aria-pressed=true]){background:var(--accent-soft);color:var(--accent-strong);}
.zotero-desk :deep(.primary-button){background:var(--accent);color:var(--on-accent,#fff);border:1px solid transparent;}
.zotero-desk :deep(button:disabled){opacity:.56;cursor:default;}
@media(max-width:800px){.zotero-desk{display:block;overflow:auto;}aside,main{overflow:visible;}aside{border-right:0;border-bottom:1px solid var(--line);}}
</style>
