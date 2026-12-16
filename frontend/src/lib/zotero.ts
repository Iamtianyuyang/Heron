import type {Bridge} from "./types";
import {visibleText,captureQuote,captureRegionAnchors,resolveQuoteLoose} from "./theoryAnchors";
import {digest} from "./researchBytes";

export type Child="attachments"|"notes"|"annotations";
export type Field="tags"|"note"|"annotation";
export type Action="search"|"item"|Child;
export type Mode="strict"|"manual"|"sync";
export type Scope={group:string;server:string};
export type Target=Scope&{key:string};
export type Request=Scope&{action:Action;key?:string;start?:number;query?:string};
export type Row={key:string;version:number;parent?:string;kind:string;title?:string;authors?:string;
  tags?:string[];text?:string;protected?:boolean;quote?:string;page?:string};
export type Packet={server:string;revision?:number;more?:boolean;rows:Row[]};
export type Grant={mode:Mode;fields:Field[]};
export type Pair=Target&{attachment?:string};
export type Snapshot={local:string;remote:string;version:number;time:string};
export type Change=Target&{action:Field|"newNote";parent:string;attachment:string;version:number;revision:number;before:string;text:string};

export const fields:Record<Field,string>={note:"子笔记",annotation:"批注评论",tags:"标签"};
export const modes:Record<Mode,string>={strict:"只读",manual:"每次确认",sync:"按类型双向核对"};
export const defaultGrant=():Grant=>({mode:"manual",fields:[]});
const validKey=(key:unknown)=>typeof key==="string"&&/^[A-Z0-9]{8}$/.test(key);
const validId=(id:unknown)=>typeof id==="string"&&/^[A-Za-z0-9_-]{1,96}$/.test(id);
const bad=()=>new Error("文库、目标条目或版本不符，请重新查找。");
const hash=(value:string)=>digest(new TextEncoder().encode(value).buffer);
export const validGroup=(group:string)=>group===""||/^[1-9]\d{0,14}$/.test(group);
export const libraryName=(group:string)=>group?"群组 "+group:"个人文库";
export const itemURL=(group:string,key:string)=>{
  if(!validGroup(group)||!validKey(key))throw bad();
  return "zotero://select/"+(group?"groups/"+group:"library")+"/items/"+key;
};
// Annotation quotations must be unique after whitespace folding. A printed
// page label alone never identifies an exact passage or the paper edition.
export function annotationSelection(container:HTMLElement,quote:string){
 const needle=quote.replace(/\s+/g,"");
 if(!needle||quote.length>12000)return;
 const text=visibleText(container).replace(/\s+/g,"");
 const first=text.indexOf(needle);
 if(first<0||first!==text.lastIndexOf(needle))return;
 const hit=resolveQuoteLoose(container,quote);
 if(!hit)return;
 const current=captureQuote(container,hit.range),ends=captureRegionAnchors(container,hit.range);
 if(!current||!ends)return;
 return {anchor:{quote:current,...ends},range:hit.range};
}
export function parseItem(input:string){
  const match=/^zotero:\/\/select\/(?:library|groups\/([1-9]\d{0,14}))\/items\/([A-Z0-9]{8})$/.exec(input.trim());
  if(match)return {group:match[1]??"",key:match[2]};
  if(/^zotero:/i.test(input.trim()))throw new Error("请使用 Zotero 条目的选择链接。");
}
export function checkGrant(value?:Grant):Grant{
  if(!value)return defaultGrant();
  if(!Object.hasOwn(modes,value.mode)||!Array.isArray(value.fields)||
    value.fields.some(k=>!Object.hasOwn(fields,k)))throw new Error("本机文库授权记录无效。");
  return value;
}
export function canWrite(scope:Scope,policy:Grant,field:Field){
  return validGroup(scope.group)&&validId(scope.server)&&
    (policy.mode==="manual"||policy.mode==="sync"&&policy.fields.includes(field));
}
export function permitted(policy:Grant,kind:Field){
  return policy.mode!=="sync"||policy.fields.includes(kind);
}
export function verifyResponse(request:Request,p:Packet){
  if(!p||!(p.server===""||validId(p.server))||request.server&&p.server!==request.server||
    !Array.isArray(p.rows)||p.rows.length>20||!Number.isSafeInteger(p.revision??0)||
    new Set(p.rows.map(row=>row.key)).size!==p.rows.length)throw bad();
  if(request.action==="item"&&(p.rows.length!==1||p.rows[0].key!==request.key))throw bad();
  for(const row of p.rows){
    if(!validKey(row.key)||!Number.isSafeInteger(row.version)||row.version<0||
      [row.kind,row.text,row.title,row.page,row.quote,row.authors].some(v=>v!==undefined&&typeof v!=="string")||
      row.tags!==undefined&&(!Array.isArray(row.tags)||row.tags.some(t=>typeof t!=="string")))throw bad();
    if(request.action==="search"||request.action==="item"){
      if(!row.title||row.parent||["note","annotation","attachment"].includes(row.kind))throw bad();
    }else if(row.parent!==request.key||row.kind!==request.action.slice(0,-1))throw bad();
  }
  return p;
}
export async function readZotero(api:Pick<Bridge,"zoteroRead">,request:Request){
  if(!api.zoteroRead)throw new Error("请在桌面应用中打开。");
  if(!validGroup(request.group)||request.server&&!validId(request.server)||
     (request.action!=="search"&&!validKey(request.key)))throw bad();
  return verifyResponse(request,JSON.parse(await api.zoteroRead(JSON.stringify(request))));
}
export function changeFor(target:Pair,field:Field,rule:Grant,item:Row,row:Row|undefined,
  revision:number,value:string):Change{
  if(!canWrite(target,rule,field)||item.key!==target.key||!validKey(target.key))throw bad();
  const text=value.replace(/\r\n?/g,"\n");
  if(!text.trim()||text.includes("\0")||new TextEncoder().encode(text).length>48000)
    throw new Error("请选择非空内容，最多 48,000 字节。");
  const current=row??item;
  if(current.version<=0)throw bad();
  const change:Change={group:target.group,server:target.server,parent:item.key,key:current.key,
    attachment:target.attachment??"",version:current.version,action:field,revision,text,before:""};
  if(field==="tags"){
    if(row)throw bad();
    change.before=(item.tags??[]).join("\n");
    change.text=mergeTags(item.tags??[],text.split("\n")).join("\n");
    if(change.text===change.before)throw new Error("目标已包含这些标签。");
  }else if(row){
    if(row.protected)throw new Error("这条笔记包含富文本，请新建子笔记以保留排版。");
    if(!validKey(row.key)||row.kind!==field||row.parent!==(field==="annotation"?target.attachment:item.key)||!row.parent)throw bad();
    change.before=row.text??"";
    if(change.before===text)throw new Error("两边内容已一致。");
  }else{
    if(field!=="note"||!Number.isSafeInteger(revision)||revision<=0)throw bad();
    change.action="newNote";
  }
  return change;
}
export function validateReceipt(raw:string,change:Change){
  const response=JSON.parse(raw);
  if(!validKey(response?.saved)||response.server!==change.server||
     (change.action!=="newNote"&&change.key!==response.saved))throw bad();
  return response.saved as string;
}
export const localTags=(text:string)=>mergeTags([],text.split(/[,，;\n；]/));
export const mergeTags=(before:string[],more:string[])=>Array.from(new Set([...before,...more.map(t=>t.trim()).filter(Boolean)]));
export const snapshot=async(local:string,remote:string,version:number):Promise<Snapshot>=>({
  local:await hash(local),remote:await hash(remote),version,time:new Date().toISOString()
});
export async function direction(base:Snapshot|undefined,local:string,remote:string){
  if(local===remote)return "两边一致";
  if(!base)return "首次核对";
  const here=base.local!==await hash(local),there=base.remote!==await hash(remote);
  return here&&there?"两边都有变化，需手动选择":here?"Heron 已变化":there?"Zotero 已变化":"保留各自版本";
}
