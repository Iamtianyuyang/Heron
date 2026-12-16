import {canShare} from "./cardSharing";
import type {Paper} from "./paperLibrary";
import type {Material,Method,Query} from "./mcpChannel";
import {digest} from "./researchBytes";

export interface Choice extends Material {
  id:string;
  paper:string;
  source:string;
  related:string[];
}

export type Scope="manual"|"directory";
const id=(paper:string,card:string)=>JSON.stringify([paper,card]);
const terms=(text:string)=>text.normalize("NFKC").trim().toLowerCase().split(/\s+/).filter(Boolean);
const match=(row:Choice,words:string[])=>{
  const value=(row.title+"\n"+row.text).normalize("NFKC").toLowerCase();
  return words.every(w=>value.includes(w));
};
export const methods:Record<Method,string>={keyword:"关键词",related:"关联",semantic:"语义"};

// Build the graph *after* filtering. Never use a closed card, a file path,
// a paper title or its private quote as an indirect search oracle.
export function materials(papers:Paper[],root:string,scope:Scope){
  const rows=new Map<string,Choice>();
  for(const paper of papers)for(const card of paper.cards){
    const explicit=Object.hasOwn(paper.scope??{},card.id)&&paper.scope?.[card.id]?.includes(root);
    if(!root||card.muted||!card.id||!canShare(paper,card.id,root)||
       scope==="directory"&&(!explicit||card.review!=="confirmed")||
       card.label.length>1024||card.summary.length>8192||!(card.label.trim()||card.summary.trim()))continue;
    const key=id(paper.id,card.id);
    if(rows.has(key))throw new Error("卡片标识重复，已停止共享。");
    rows.set(key,{id:key,paper:paper.id,title:card.label,text:card.summary,source:paper.title,related:[]});
  }
  function edge(a:string,b:string){
    const left=rows.get(a),right=rows.get(b);
    if(!left||!right||a===b)return;
    left.related.push(b);
    right.related.push(a);
  }
  for(const p of papers)for(const c of p.cards){
    const key=id(p.id,c.id);
    if(c.parentId)edge(key,id(p.id,c.parentId));
    const origin=p.origins?.[c.id];
    if(origin?.shared&&origin.checked)edge(key,id(origin.paper,origin.card));
  }
  return Array.from(rows.values());
}

export function lookup(rows:Choice[],request:Pick<Query,"text"|"method">){
  const words=terms(request.text);
  if(!words.length)return [];
  const direct=rows.filter(row=>match(row,words));
  if(request.method!=="related")return direct;
  const links=new Set(direct.flatMap(r=>r.related));
  const seen=new Set(direct.map(r=>r.id));
  return [...rows.filter(row=>links.has(row.id)&&!seen.has(row.id)),...direct];
}

export function selectedRows(rows:Choice[],keys:string[]){
  if(keys.length>8||new Set(keys).size!==keys.length)throw new Error("每次最多选择 8 张不同卡片。");
  const chosen=keys.map(id=>rows.find(r=>r.id===id));
  if(chosen.some(v=>!v))throw new Error("共享范围有变，请重新检索。");
  const payload=chosen.map(row=>({title:row!.title,text:row!.text}));
  if(new TextEncoder().encode(JSON.stringify(payload)).length>65536)throw new Error("本次分享超过 64 KiB，请减少所选卡片。");
  return payload;
}
export function materialVersion(rows:Choice[]){
  // A page turn is harmless. A new grant, change of meaning, edited title,
  // deleted source or changed relationship must be reviewed again.
  return digest(new TextEncoder().encode(JSON.stringify(rows)).buffer);
}

export interface DirectoryGrant {
  location:string;
  fingerprint:string;
  session:string;
  address:string;
  version:string;
  expires:number;
  count:number;
  label:string;
}
export function allowed(grant:DirectoryGrant,location:string,session:string,fingerprint:string,address:string,version:string,now=Date.now()){
  return !!location&&location===grant.location&&grant.session===session&&grant.fingerprint===fingerprint&&
    grant.address===address&&grant.version===version&&grant.count>0&&grant.expires>now;
}

