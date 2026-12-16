import {canShare} from "./cardSharing";
import {materials,lookup} from "./knowledgeAccess";
import type {Paper} from "./paperLibrary";
import type {Bridge} from "./types";

export function selectKnowledge(library:Paper[],root:string,query:string,include:string[]=[]) {
  const words=query.toLowerCase().trim().split(/\s+/).filter(Boolean);
  const selected=new Set(include);
  return library.flatMap(p=>p.cards.filter(c=>!c.muted && canShare(p,c.id,root)).flatMap(c=>{
    const id=p.id+"/"+c.id;
    const haystack=[c.label,c.summary,c.theory.start.text,p.title,p.category,p.tags].join(" ").toLowerCase();
    if(!selected.has(id) && (!words.length || !words.every(word=>haystack.includes(word)))) return [];
    return [{id,title:p.title,card:c.label,text:c.summary}];
  }));
}

export function selectRelated(library:Paper[],root:string,query:string,include:string[]=[]){
  const result=lookup(materials(library,root,"manual"),{text:query,method:"related"});
  const keys=[...new Set([...include,...result.map(r=>{
    const [paper,card]=JSON.parse(r.id);
    return paper+"/"+card;
  })])];
  const rows=new Map(selectKnowledge(library,root,"",keys).map(r=>[r.id,r]));
  return keys.flatMap(k=>rows.get(k)??[]);
}

export interface LocalModel {name:string;digest:string}
export function semanticPool(library:Paper[],root:string){
  // Cards that require individual consent stay out of automatic processing.
  const include=library.flatMap(p=>p.cards.filter(c=>p.scope?.[c.id]?.includes(root)).map(c=>p.id+"/"+c.id));
  return selectKnowledge(library,root,"",include).filter(row=>row.card.trim() || row.text.trim());
}
export async function rankKnowledge(bridge:Bridge, model:LocalModel, query:string, pool:ReturnType<typeof semanticPool>){
  if(!bridge.lookupResearch || !query.trim() || !pool.length || pool.length>160)
    throw new Error("请选择 1 到 160 张已授权卡片的范围。");
  const scores:number[]=[];
  for(let offset=0;offset<pool.length;offset+=16){
    const batch=pool.slice(offset,offset+16);
    const input=[query,...batch.map(r=>[r.card,r.text].join("\n"))];
    const data=JSON.parse(await bridge.lookupResearch("rank:"+JSON.stringify({model:model.name,digest:model.digest,input}),0));
    if(!Array.isArray(data)||data.length!==batch.length||!data.every(Number.isFinite))throw new Error("本机语义检索结果不完整。");
    scores.push(...data);
  }
  return pool.map((row,i)=>({...row,score:scores[i]})).sort((a,b)=>b.score-a.score);
}

// Only the two fields shown in the confirmation are included. No file paths,
// project names, library identifiers or unrelated hits cross this boundary.
export function shareKnowledge(library:Paper[],root:string,selection:string[]) {
  const rows=selectKnowledge(library,root,"",selection);
  if (!rows.length || rows.length!==selection.length || rows.length>8) throw new Error("请重新核对所选卡片和共享范围。");
  return JSON.stringify(rows.map(({card,text})=>({card,text})),null,2);
}
