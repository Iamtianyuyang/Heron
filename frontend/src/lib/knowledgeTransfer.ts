import {localResearch} from "./researchStore";
import type {Bridge,LibraryIndex} from "./types";
import {activateLocation,decodeIndex,DirectoryLibrary,locations,originalBytes,type Catalog} from "./knowledgeLibrary";
import type {Paper} from "./paperLibrary";
import type {PaperNote} from "./paperNotebook";
import type {EditionEvent} from "./editionLinks";

async function material(){
  const papers=await localResearch.list<Paper>("library");
  const notes:Record<string,PaperNote>={};
  for(const p of papers){
    const row=await localResearch.get<PaperNote>("writing",["paper-note",p.id]);
    if(row)notes[p.id]=row;
  }
  const changes=await localResearch.list<EditionEvent>("study",IDBKeyRange.bound(["edition-history"],["edition-history",[]]));
  return {papers,notes,changes};
}
// A new directory is a separate sharing boundary. Keep private cards private.
// A project-specific whitelist must not travel with the copy (including paths).
export function copyPaper(paper:Paper):Paper{
  if(!paper.scope)return paper;
  return {...paper,scope:Object.fromEntries(Object.keys(paper.scope).map(key=>[key,[]]))};
}

export function knowledgeCounts(lib:Pick<Catalog,"papers"|"notes">){
  return {
    cards:lib.papers.reduce((n,p)=>n+p.cards.length,0),
    papers:lib.papers.length,
    notes:Object.keys(lib.notes).length,
    originals:lib.papers.filter(p=>p.original).length,
  };
}

export async function libraryCopyPlan(){
  const active=locations().active;
  const source=await material();
  if(active!==locations().active)throw new Error("论文库已切换，请重新预览。");
  return {active,source};
}

// Make the index visible only after every original has been checked. A failed
// copy may leave staged, content-addressed PDFs in the explicitly chosen new
// directory, never a partially published catalog or a changed source.
export async function transferLibrary(bridge:Bridge,target:LibraryIndex,
  plan:Awaited<ReturnType<typeof libraryCopyPlan>>,progress:(completed:number,total:number)=>void){
  const store=new DirectoryLibrary(bridge,target.id);
  const next=await decodeIndex(target);
  const guard=()=>{if(plan.active!==locations().active||plan.active===target.id)
    throw new Error("论文库已切换，请重新预览。");};
  guard();
  if(next.papers.length||Object.keys(next.notes).length||next.changes.length)
    throw new Error("只可复制到新建的空库。");
  const {papers}=plan.source;
  progress(0,papers.length);
  for(const [i,paper] of papers.entries()){
    guard();
    if(paper.original)await originalBytes(bridge,paper.original,paper.id);
    else{
      const bytes=await localResearch.get<ArrayBuffer>("pdf",paper.id);
      if(!bytes)throw new Error("找不到原文 "+paper.title);
      await store.stage(paper.id,bytes);
    }
    progress(i+1,papers.length);
  }
  if(JSON.stringify(await material())!==JSON.stringify(plan.source))throw new Error("原库有新修改，保留原库，请重新预览。");
  guard();
  const catalog={...next,...plan.source,papers:plan.source.papers.map(copyPaper)};
  if(!await store.publish(target.version,catalog))throw new Error("目标库已经被修改，请另选空库。");
  const saved=await store.load();
  if(JSON.stringify(saved.catalog)!==JSON.stringify(catalog))throw new Error("新库校验失败，未切换。");
  guard();
  activateLocation(saved.record,plan.active);
  return saved.catalog;
}

