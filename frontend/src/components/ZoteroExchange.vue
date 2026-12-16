<script setup lang="ts">
import {computed,inject,onMounted,ref,shallowRef,watch} from "vue";
import {BridgeKey} from "../lib/bridge";
import type {Paper} from "../lib/paperLibrary";
import type {PaperNote} from "../lib/paperNotebook";
import {localResearch} from "../lib/researchStore";
import {locations} from "../lib/knowledgeLibrary";
import {canWrite,changeFor,checkGrant,defaultGrant,direction,fields,itemURL,libraryName,localTags,mergeTags,
 modes,permitted,readZotero,snapshot,validateReceipt,
 type Change,type Field,type Grant,type Packet,type Pair,type Row,type Snapshot} from "../lib/zotero";

const props=defineProps<{paper:Paper;target:Pair;item:Row;attachments:Row[];location:string;pin:(row:Row)=>Promise<void>;save:(paper:Paper)=>Promise<void>}>();
const emit=defineEmits<{run:[fn:()=>Promise<void>];notice:[text:string];refresh:[row:Row];loadFiles:[]}>();
const api=inject(BridgeKey)!;
const {server,group,key}=props.target;
const scope={server,group};
const policyKey=["zotero-consent",props.location,server,group];
const noteKey=["paper-note",props.paper.id];
const grant=ref<Grant>(defaultGrant()),ready=ref(false);
const candidate=ref<Grant>(defaultGrant());
let saved:Grant|undefined;
const field=ref<Field>("note");
const file=ref(props.target.attachment??"");
const cards=computed(()=>props.paper.cards.filter(r=>!r.muted&&r.review==="confirmed"));
const packet=shallowRef<Packet>(),offset=ref(0),pick=ref(""),origin=ref("");
const sourceId=computed(()=>field.value==="tags"?"tags":origin.value);
const canLoad=computed(()=>ready.value&&permitted(grant.value,field.value)&&(field.value!=="annotation"||!!file.value));
const allow=computed(()=>canWrite(scope,grant.value,field.value));
const changed=computed(()=>JSON.stringify(grant.value)!==JSON.stringify(candidate.value));
const details=ref<HTMLDetailsElement>();
const isNew=computed(()=>field.value==="note"&&pick.value==="new");
const destination=computed(()=>packet.value?.rows.find(r=>r.key===pick.value));
type Review={left:string;right:string;row?:Row;note?:PaperNote;message:string;time?:string;scope:string};
const review=shallowRef<Review>();
const decision=shallowRef<{action:"send"|"receive";text:string;change?:Change}>();
const take=ref<"append"|"replace">("append");
const changeBox=ref<HTMLElement>(),reviewBox=ref<HTMLElement>();
const problem=()=>new Error("两边内容、文库授权或关联已变，请刷新后再核对。");
const identity=(entry:string)=>["zotero-check",props.location,server,group,key,props.paper.id,field.value,
  field.value==="annotation"?file.value:"",entry,sourceId.value];
const fingerprint=()=>JSON.stringify([props.target,field.value,sourceId.value,pick.value,file.value,grant.value]);
function run(fn:()=>Promise<void>){emit("run",fn);}
function clearReview(){
 review.value=decision.value=undefined;
 take.value="append";
}
function reset(){
 packet.value=undefined;
 offset.value=0;
 pick.value="";
 clearReview();
}
watch([pick,origin],clearReview,{flush:"sync"});
watch(take,()=>decision.value=undefined);
watch([field,file],reset,{flush:"sync"});
watch(candidate,clearReview,{deep:true});
watch(review,value=>{if(value)reviewBox.value?.scrollIntoView({block:"nearest"});},{flush:"post"});
watch(decision,value=>{if(value)changeBox.value?.scrollIntoView({block:"nearest"});},{flush:"post"});
onMounted(async()=>{
 try{
   saved=await localResearch.get<Grant>("study",policyKey);
   grant.value=checkGrant(saved);
   candidate.value={...grant.value,fields:[...grant.value.fields]};
   ready.value=true;
 }catch{emit("notice","无法核对文库授权。未进行任何同步。");}
});
async function verify(){
 if(locations().active!==props.location)throw problem();
 const policy=await localResearch.get<Grant>("study",policyKey);
 const link=await localResearch.get<Pair>("study",["zotero-link",props.location,props.paper.id]);
 const disk=await localResearch.get<Paper>("library",props.paper.id);
 if(JSON.stringify(checkGrant(policy))!==JSON.stringify(grant.value)||!ready.value||changed.value||
   JSON.stringify(link)!==JSON.stringify(props.target)||disk?.zotero!==itemURL(group,key)||!disk||
   disk.tags!==props.paper.tags||JSON.stringify(disk.cards)!==JSON.stringify(props.paper.cards)||
   JSON.stringify(disk.scope)!==JSON.stringify(props.paper.scope)||locations().active!==props.location)throw problem();
}
async function applyPolicy(){
 if(locations().active!==props.location||!ready.value||!server)throw problem();
 const next:Grant={mode:candidate.value.mode,fields:candidate.value.mode==="sync"?[...candidate.value.fields]:[]};
 if(next.mode==="sync"&&!next.fields.length)throw new Error("请选择允许双向核对的类型。");
 if(!await localResearch.putIfCurrent("study",policyKey,saved,next))throw problem();
 grant.value=saved=next;
 candidate.value={...next,fields:[...next.fields]};
 reset();
 if(details.value)details.value.open=false;
 emit("notice","仅更新本机此文库的选择。不会后台同步。");
}
async function request(start:number){
 return readZotero(api,{...scope,action:field.value==="tags"?"item":field.value==="note"?"notes":"annotations",
   key:field.value==="annotation"?file.value:key,start});
}
async function load(start=0){
 reset();
 if(!canLoad.value)throw problem();
 await verify();
 const response=await request(start);
 if(field.value==="tags")emit("refresh",response.rows[0]);
 packet.value=response;
 offset.value=start;
 if(field.value==="tags")pick.value=key;
}
const format=(row:Row)=>field.value==="tags"?(row.tags??[]).join("\n"):row.text??"";
async function local(){
 const note=sourceId.value==="notebook"?await localResearch.get<PaperNote>("writing",noteKey):undefined;
 const left=field.value==="tags"?localTags(props.paper.tags).join("\n"):origin.value==="notebook"?
   note?.text??"":cards.value.find(c=>"card:"+c.id===origin.value)?.summary;
 if(left===undefined)throw problem();
 return {left,note};
}
async function pin(){
 const original=destination.value;
 if(!original?.quote||original.kind!=="annotation"||original.parent!==props.target.attachment||file.value!==original.parent)throw problem();
 await verify();
 const fresh=(await request(offset.value)).rows.find(r=>r.key===original.key);
 if(!fresh||JSON.stringify(fresh)!==JSON.stringify(original))throw problem();
 await props.pin(original);
}
async function compare(){
 if(!sourceId.value||!packet.value||!canLoad.value)throw problem();
 await verify();
 const row=destination.value;
 if(!isNew.value&&!row)throw problem();
 const {left,note}=await local();
 const right=row?format(row):"";
 const base=await localResearch.get<Snapshot>("study",identity(pick.value));
 const message=isNew.value?"将新建子笔记":await direction(base,left,right);
 review.value={left,note,right,row,message,time:base?.time,scope:fingerprint()};
 decision.value=undefined;
}
function receive(){
 const info=review.value;
 if(!info||!info.right.trim()||info.left===info.right)throw problem();
 let text=field.value==="tags"?mergeTags(localTags(props.paper.tags),info.row?.tags??[]).join(", "):
   take.value==="append"&&info.left?info.left+"\n\n"+info.right:info.right;
 if(text.length>(field.value==="tags"?256:origin.value==="notebook"?150000:1200))throw new Error("超过所选 Heron 字段的长度上限，请改用更长的笔记。");
 if(!text.trim())throw problem();
 decision.value={action:"receive",text};
}
function send(){
 const info=review.value;
 if(!info||!packet.value)throw problem();
 const change=changeFor({...props.target,attachment:file.value},field.value,grant.value,props.item,
   field.value==="tags"?undefined:info.row,packet.value.revision??0,info.left);
 decision.value={action:"send",text:change.text,change};
}
async function accept(){
 const plan=decision.value,info=review.value;
 if(!plan||!info||info.scope!==fingerprint()||!packet.value||!canLoad.value)throw problem();
 decision.value=undefined;
 await verify();
 const fresh=await request(offset.value);
 const row=fresh.rows.find(r=>r.key===pick.value);
 if(isNew.value?fresh.revision!==packet.value.revision:!row||JSON.stringify(row)!==JSON.stringify(info.row)){
   reset();throw problem();
 }
 const current=await local();
 if(current.left!==info.left||JSON.stringify(current.note)!==JSON.stringify(info.note))throw problem();
 await verify();
 let entry=pick.value,left=info.left,right=info.right;
 if(plan.action==="send"){
   const change=plan.change;
   if(!change||!api.zoteroChange||!allow.value)throw problem();
   reset();
   const receipt=await api.zoteroChange(JSON.stringify(change));
   if(receipt===null){emit("notice","已取消，未写入 Zotero。");return;}
   entry=validateReceipt(receipt,change);
   right=change.text;
 }else{
   if(field.value==="tags"){
     await props.save({...props.paper,tags:plan.text});
     left=localTags(plan.text).join("\n");
   }else if(origin.value==="notebook"){
     const next={...(info.note??{title:props.paper.title,terms:[]}),text:plan.text};
     if(!await localResearch.putIfCurrent("writing",noteKey,info.note,next))throw problem();
     left=plan.text;
   }else{
     const now=new Date().toISOString();
     const list=props.paper.cards.map(c=>"card:"+c.id===origin.value?{...c,summary:plan.text,updatedAt:now}:c);
     await props.save({...props.paper,cards:list});
     left=plan.text;
   }
   reset();
 }
 const message=plan.action==="send"?"Zotero 已确认写入 "+entry:"已保存到 Heron";
 try{
   const id=identity(entry);
   const previous=await localResearch.get<Snapshot>("study",id);
   const next=await snapshot(left,right,row?.version??0);
   if(!await localResearch.putIfCurrent("study",id,previous,next))throw problem();
   emit("notice",message+"。可重新读取两边核对。");
 }catch{emit("notice",message+"。核对记录未保存，请重新读取，避免重复写入。");}
}
</script>

<template>
 <section class="z-exchange">
   <details ref="details" v-if="server">
     <summary>文库授权 · {{libraryName(group)}} · {{modes[grant.mode]}}</summary>
     <p>按文库和这台 Zotero 的数据库分别记录。双向核对会比较上次结果，所有写入仍需你预览确认。两边都不会自动删除。</p>
     <label>访问方式
       <select v-model="candidate.mode" aria-label="Zotero 访问方式">
         <option v-for="(name,id) of modes" :key="id" :value="id">{{name}}</option>
       </select>
     </label>
     <div class="line" v-if="candidate.mode==='sync'">
       <label v-for="(name,id) of fields" :key="id"><input type="checkbox" v-model="candidate.fields" :value="id">{{name}}</label>
     </div>
     <button :disabled="!ready||!changed" @click="run(applyPolicy)">保存此文库的授权</button>
   </details>
   <p v-else>此接口只读。写入需要支持本机授权的 Zotero 10 或以上版本。</p>
   <p v-if="changed">请先保存授权，或恢复当前选项。</p>
   <div class="line" v-else>
     <select v-model="field" aria-label="核对内容">
       <option v-for="(name,id) of fields" :key="id" :value="id">{{name}}</option>
     </select>
     <template v-if="field==='annotation'">
       <button v-if="!attachments.length&&!file" @click="emit('loadFiles')">选择附件</button>
       <select v-else v-model="file" aria-label="批注所在附件">
         <option value="">选择附件</option>
         <option v-for="f of attachments" :key="f.key" :value="f.key">{{f.title}} · {{f.key}}</option>
         <option v-if="target.attachment&&!attachments.some(a=>a.key===target.attachment)" :value="target.attachment">已关联 · {{target.attachment}}</option>
       </select>
     </template>
     <button @click="run(()=>load())" :disabled="!canLoad">读取{{fields[field]}}</button>
     <small v-if="!permitted(grant,field)">此类型未授权。</small>
   </div>
   <template v-if="packet&&!changed">
     <div v-if="field!=='tags'" class="items">
       <button v-for="r in packet.rows" :key="r.key" :aria-pressed="pick===r.key" @click="pick=r.key">
         <b>{{r.key}}{{r.page?' · 第 '+r.page+' 页':''}}</b> {{(r.quote||r.text||'未填写').slice(0,96)}}
       </button>
       <p v-if="!packet.rows.length">没有可读取的{{fields[field]}}。保留本机内容。</p>
       <div class="line">
         <button v-if="offset" @click="run(()=>load(offset-20))">上一批</button>
         <button v-if="packet.more" @click="run(()=>load(offset+20))">下一批</button>
         <button v-if="field==='note'&&allow" :aria-pressed="isNew" @click="pick='new'">新建 Zotero 子笔记</button>
       </div>
     </div>
     <div v-if="field==='annotation'&&destination?.quote&&file===target.attachment">
       <p>{{destination.quote}}</p>
       <button @click="run(pin)">回原文预览为卡片</button>
     </div>
     <div v-if="pick" class="line">
       <select v-if="field!=='tags'" v-model="origin" aria-label="Heron 对应内容">
         <option value="">选择 Heron 内容</option>
         <option value="notebook">论文笔记正文</option>
         <option v-for="c in cards" :key="c.id" :value="'card:'+c.id">卡片 · {{c.label}}</option>
       </select>
       <button :disabled="!sourceId" @click="run(compare)">查看两边差异</button>
     </div>
     <article v-if="review" ref="reviewBox" class="changes">
       <b>{{review.message}}</b><small v-if="review.time">上次核对 · {{new Date(review.time).toLocaleString()}}</small>
       <p v-if="destination?.quote">批注原文 · {{destination.quote}}</p>
       <div class="compare">
         <div><strong>Heron</strong><pre>{{review.left||'空'}}</pre></div>
         <div><strong>Zotero · {{pick==='new'?'新笔记':pick}}</strong><pre>{{review.right||'空'}}</pre></div>
       </div>
       <p v-if="destination?.protected">含有富文本，只读取文字。如要回写，请新建子笔记。</p>
       <div class="line" v-if="!decision">
         <select v-if="review.right&&review.left&&field!=='tags'" aria-label="接收方式" v-model="take">
           <option value="append">追加至 Heron</option><option value="replace">替换 Heron 正文</option>
         </select>
         <button v-if="review.right&&review.left!==review.right" @click="run(async()=>receive())">预览接收到 Heron</button>
         <button v-if="allow&&!destination?.protected&&review.left&&review.left!==review.right" @click="run(async()=>send())">预览写入 Zotero</button>
       </div>
       <section v-else ref="changeBox" class="decision">
         <strong>{{decision.action==='send'?libraryName(group)+' · '+key+' · '+(isNew?'新建子笔记':pick):'Heron · '+paper.title}}</strong>
         <pre>{{decision.text}}</pre>
         <p v-if="decision.action==='send'">只发送上方字段。请检查是否含私人信息。Zotero 可能同步到其他设备{{group?'，群组成员也可能看到':''}}。</p>
         <p v-else-if="origin.startsWith('card:')">已共享卡片会沿用现有共享范围，请核对文字。</p>
         <div class="line">
           <button class="primary-button" @click="run(accept)">{{decision.action==='send'?'确认写入 Zotero':'确认保存到 Heron'}}</button>
           <button @click="decision=undefined">取消本次核对</button>
         </div>
       </section>
     </article>
   </template>
 </section>
</template>

<style scoped>
.z-exchange{display:grid;min-width:0;gap:var(--space-3);}
details,article,.decision{display:grid;gap:var(--space-2);}
details{display:block;}
summary{cursor:pointer;font-weight:600;}
.line{display:flex;align-items:center;gap:var(--space-2);flex-wrap:wrap;margin-block:var(--space-2);}
label{display:inline-flex;align-items:center;gap:var(--space-1);margin-right:var(--space-2);}
p,small{color:var(--muted);font-size:var(--type-meta);line-height:1.6;}
.items{display:grid;gap:var(--space-1);}
.items button{overflow-wrap:anywhere;text-align:left;}
.compare{display:grid;gap:var(--space-2);grid-template-columns:repeat(2,minmax(0,1fr));}
pre{font:inherit;line-height:1.65;white-space:pre-wrap;overflow-wrap:anywhere;background:var(--shell);padding:var(--space-3);max-height:22vh;overflow:auto;margin:var(--space-1) 0;}
.decision{border-left:2px solid var(--accent);padding-left:var(--space-3);}
</style>
