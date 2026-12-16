import type {Paper} from "./paperLibrary";
import type {PaperNote} from "./paperNotebook";
import type {Bridge,LibraryIndex,TheoryRegion} from "./types";
import type {EditionEvent} from "./editionLinks";
import {digest,pdfBytes,toBase64} from "./researchBytes";

export interface Catalog {
  version:1;
  identity:string;
  papers:Paper[];
  notes:Record<string,PaperNote>;
  changes:EditionEvent[];
}
export type Location=Pick<LibraryIndex,"id"|"path">;
interface Choices {active:string;recent:Location[]}
const preference="heron.knowledge.directories.v1";
const token=/^[a-f0-9]{64}$/;
const id=(v:unknown):v is string=>typeof v==="string"&&token.test(v);
const strings=(...values:unknown[])=>values.every(v=>typeof v==="string");
const map=(v:unknown)=>v!==null&&typeof v==="object"&&!Array.isArray(v);
const invalid=()=>new Error("知识库索引不完整或版本不兼容。已保留原文件。");
const clean=<T>(v:T):T=>JSON.parse(JSON.stringify(v));
const meta=(p:Paper)=>JSON.stringify({...p,page:undefined});

function validCard(c:TheoryRegion,paper:Paper){
  if(!c||!c.id||!strings(c.id,c.label,c.summary,c.updatedAt,c.theory?.path)||
    !Array.isArray(c.theory.heading)||!c.theory.heading.every(v=>typeof v==="string"))return false;
  if(![c.theory.start,c.theory.end].every(q=>q&&strings(q.text,q.prefix,q.suffix,q.hash)&&Number.isSafeInteger(q.ordinal)))return false;
  const a=c.theory.area;
  return !a||(Number.isInteger(a.page)&&a.page>=1&&a.page<=paper.pages&&a.digest===paper.id&&
    [a.left,a.right,a.top,a.bottom].every(v=>Number.isInteger(v)&&v>=0&&v<=1_000_000)&&
    a.left<a.right&&a.top<a.bottom);
}
function validPaper(p:Paper){
  if(!p||!id(p.id)||!strings(p.name,p.title,p.authors,p.edition,p.category,p.tags,p.added)||
    !Number.isInteger(p.pages)||p.pages<1||!Number.isInteger(p.page)||p.page<1||p.page>p.pages||
    !Array.isArray(p.candidates)||p.candidates.some(c=>!c||!strings(c.url,c.evidence)||!Number.isSafeInteger(c.page))||
    !Array.isArray(p.cards)||!p.cards.every(card=>validCard(card,p))||new Set(p.cards.map(c=>c.id)).size!==p.cards.length||
    (p.original!==undefined&&!id(p.original)))return false;
  if(p.scope!==undefined&&(!map(p.scope)||Object.values(p.scope).some(g=>!Array.isArray(g)||g.some(x=>typeof x!=="string"))))return false;
  if(p.origins&&(!map(p.origins)||Object.values(p.origins).some(o=>!o||!id(o.paper)||!strings(o.card,o.version))))return false;
  if(p.missing&&(!Array.isArray(p.missing)||p.missing.some(g=>!g||!id(g.paper)||!strings(g.card,g.checked))))return false;
  return !p.repos||(Array.isArray(p.repos)&&p.repos.every(r=>r&&strings(r.url,r.branch,r.revision,r.role,r.reason)));
}
export function parseCatalog(text:string):Catalog{
  if(new TextEncoder().encode(text).length>16*1024*1024)throw invalid();
  let c:Catalog;
  try{c=JSON.parse(text);}catch{throw invalid();}
  if(!c||c.version!==1||!id(c.identity)||!Array.isArray(c.papers)||!Array.isArray(c.changes)||!map(c.notes)||
    c.papers.length>10000||!c.papers.every(validPaper))throw invalid();
  const ids=new Set(c.papers.map(p=>p.id));
  if(ids.size!==c.papers.length)throw invalid();
  for(const [key,note] of Object.entries(c.notes)){
    if(!ids.has(key)||!note||!strings(note.title,note.text)||!Array.isArray(note.terms)||
      note.terms.some(t=>!t||!strings(t.symbol,t.meaning,t.scope,t.variable,t.dimensions)||!Array.isArray(t.ids)))throw invalid();
  }
  if(c.changes.some(e=>!e||!strings(e.time,e.paper,e.card,e.action)))throw invalid();
  return c;
}

let native:Bridge|undefined;
export function installKnowledgeStore(api:Bridge){native=api;}
export function locations():Choices{
  const raw=window.localStorage.getItem(preference);
  if(raw===null)return {active:"",recent:[]};
  let c:Choices;
  try{c=JSON.parse(raw);}catch{throw invalid();}
  if(!c||!Array.isArray(c.recent)||c.recent.length>20||c.recent.some(entry=>!entry||!id(entry.id)||typeof entry.path!=="string")||
    (c.active!==""&&!c.recent.some(e=>e.id===c.active)))throw invalid();
  return c;
}
// Explicit recovery only. Never silently substitute a working library for
// another or erase the unreadable pointer.
export function resetDamagedLocation(){
  const previous=window.localStorage.getItem(preference);
  if(previous===null)throw new Error("库位置已变化，请重新打开。");
  let broken=false;
  try{locations();}catch{broken=true;}
  if(!broken||window.localStorage.getItem(preference)!==previous)throw new Error("库位置已变化，请重新打开。");
  window.localStorage.setItem(preference+".backup."+crypto.randomUUID(),previous);
  window.localStorage.setItem(preference,JSON.stringify({active:"",recent:[]}));
  window.dispatchEvent(new Event("heron:library-updated"));
}
export function activateLocation(next:Location|null,expected:string){
  const old=locations();
  if(old.active!==expected)throw new Error("当前库已变化，请重新选择。");
  if(next&&(!id(next.id)||!next.path))throw invalid();
  const recent=next?[{id:next.id,path:next.path},...old.recent.filter(v=>v.id!==next.id)].slice(0,20):old.recent;
  window.localStorage.setItem(preference,JSON.stringify({active:next?.id??"",recent}));
  window.dispatchEvent(new Event("heron:library-updated"));
}
export async function decodeIndex(record:LibraryIndex){
  if(!id(record.id)||await digest(new TextEncoder().encode(record.content).buffer)!==record.version)throw invalid();
  return parseCatalog(record.content);
}
export async function originalBytes(bridge:Bridge,handle:string,expected:string){
  if(!bridge.readOriginalPdf||!id(handle)||!id(expected))throw new Error("当前环境无法读取原文引用。");
  const bytes=pdfBytes(await bridge.readOriginalPdf(handle,expected));
  if(await digest(bytes)!==expected)throw new Error("原文版本已改变，请重新定位同一版本。");
  return bytes;
}

export function directoryStore(){
  if(!native)return;
  const choice=locations().active;
  if(choice)return new DirectoryLibrary(native,choice);
}

export class DirectoryLibrary {
  constructor(private readonly api:Bridge,readonly key:string){}
  async load(){
    if(!this.api.readKnowledgeLibrary)throw new Error("当前环境无法使用目录知识库。");
    const record=await this.api.readKnowledgeLibrary(this.key);
    if(record.id!==this.key)throw invalid();
    return {record,catalog:await decodeIndex(record)};
  }
  async stage(hash:string,bytes:ArrayBuffer){
    if(!this.api.putKnowledgePdf||!id(hash)||await digest(bytes)!==hash)throw new Error("原文与副本不一致。");
    await this.api.putKnowledgePdf(this.key,hash,toBase64(bytes));
  }
  async bytes(hash:string){
    if(!this.api.readKnowledgePdf||!id(hash))throw invalid();
    const result=pdfBytes(await this.api.readKnowledgePdf(this.key,hash));
    if(await digest(result)!==hash)throw new Error("知识库原文版本不符。");
    return result;
  }
  async publish(version:string,catalog:Catalog){
    if(!this.api.writeKnowledgeLibrary)throw new Error("当前环境不能写入知识库。");
    const content=JSON.stringify(catalog,null,2);
    parseCatalog(content);
    return this.api.writeKnowledgeLibrary(this.key,version,content);
  }
  async add(paper:Paper,bytes:ArrayBuffer){
    const {record,catalog}=await this.load();
    if(catalog.papers.some(p=>p.id===paper.id))throw new Error("库中已有这篇论文，请重新查看。");
    if(!paper.original)await this.stage(paper.id,bytes);
    catalog.papers.push(paper);
    if(!await this.publish(record.version,catalog))throw new Error("论文库有其他修改，请重新打开。");
    return paper.id;
  }
  async read(table:"library"|"note"|"pdf",key:string):Promise<unknown>{
    if(!id(key))throw invalid();
    if(table==="pdf")return this.bytes(key);
    const {catalog}=await this.load();
    return table==="note"?catalog.notes[key]:catalog.papers.find(p=>p.id===key);
  }
  async update(table:"library"|"note",key:string,value:unknown,matches?:(row:unknown)=>boolean){
    if(!id(key))throw invalid();
    const {record,catalog}=await this.load();
    const index=catalog.papers.findIndex(p=>p.id===key);
    if(index<0)return false;
    const row=table==="note"?catalog.notes[key]:catalog.papers[index];
    if(matches&&!matches(row))return false;
    if(table==="note")catalog.notes[key]=clean(value) as PaperNote;
    else {
      const next=clean(value) as Paper;
      if(next.id!==key)throw invalid();
      catalog.papers[index]=next;
    }
    return this.publish(record.version,catalog);
  }
  async putEditions(expected:Paper[],updated:Paper[],events:unknown[]){
    const {record,catalog}=await this.load();
    const versions=new Map(expected.map(p=>[p.id,meta(p)]));
    if(!updated.length||updated.some(p=>!versions.has(p.id))||versions.size!==catalog.papers.length||
      catalog.papers.some(p=>versions.get(p.id)!==meta(p)))return false;
    const next=new Map(updated.map(p=>[p.id,p]));
    catalog.papers=catalog.papers.map(p=>next.get(p.id)??p);
    catalog.changes.push(...events as EditionEvent[]);
    return this.publish(record.version,catalog);
  }
}

export function noteKey(key:IDBValidKey){
  return Array.isArray(key)&&key.length===2&&key[0]==="paper-note"&&id(key[1])?key[1]:undefined;
}
export function directoryEntry(table:string,key:IDBValidKey){
  const paper=table==="writing"?noteKey(key):undefined;
  if(table!=="library"&&table!=="pdf"&&!paper)return;
  const dir=directoryStore();
  if(!dir)return;
  const kind=paper?"note":table==="pdf"?"pdf":"library";
  return {dir,kind,key:paper??String(key)} as const;
}

