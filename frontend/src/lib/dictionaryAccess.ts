import type {Bridge,TheoryRegion} from "./types";
import type {Definition} from "./matchTable";
import type {Query} from "./mcpChannel";
import type {Choice} from "./knowledgeAccess";
import {localResearch} from "./researchStore";
import {digest,pdfBytes} from "./researchBytes";

const stale=()=>new Error("释义或原文已变化，请重新核对。");
const bytes=(text:string)=>new TextEncoder().encode(text).buffer;
export function exactTerms(terms:Definition[],region:TheoryRegion,needle:string){
  const rows:Choice[]=[];
  if(!needle||region.muted||region.review!=="confirmed")return rows;
  const path=region.theory.path;
  const seen=new Set<string>();
  for(const t of terms){
    if(!t.id||t.paper!==path||!t.ids.includes(region.id)||t.ignored?.includes(region.id)||
       !t.symbol.trim()||!t.meaning.trim()||(needle!==t.symbol&&needle!==t.variable))continue;
    if(seen.has(t.id))throw new Error("释义标识重复，请先核对词典。");
    seen.add(t.id);
    const title=t.symbol+(t.variable?" ↔ "+t.variable:"")+(t.dimensions?" · "+t.dimensions:"");
    if(title.length>1024||t.meaning.length>8192)throw new Error("释义过长，请先在本机整理再分享。");
    rows.push({id:t.id,paper:path,title,text:t.meaning,source:region.label+" · "+path,related:[]});
  }
  return rows;
}

// Use an explicit saved region, never a path supplied by a client. The
// desktop re-reads its project registry, exact document and local dictionary
// for each preview and once more before the user releases a selection.
export async function dictionaryPreview(api:Pick<Bridge,"getOpenProject"|"loadTheoryLinks"|"readProjectBinaryFile"|"readProjectFile">,
  root:string,q:Query,read=async(paper:string)=>localResearch.get<Definition[]>("study",["terms",root,paper])){
  if(!q.regionId||!root||q.method!=="keyword"||(await api.getOpenProject())?.root!==root)throw stale();
  const saved=await api.loadTheoryLinks?.();
  const matches=saved?.file.regions.filter(r=>r.id===q.regionId);
  if(!saved?.exists||!saved.hash||matches?.length!==1||matches[0].muted||matches[0].review!=="confirmed")
    throw new Error("请求未对应当前项目的已确认区域。");
  const region=matches[0],paper=region.theory.path;
  if(!paper||paper.split("/").some(s=>!s||s.startsWith(".")||/[\\:\0]/.test(s)))throw stale();
  let hash:string;
  if(/\.pdf$/i.test(paper)){
    const data=await api.readProjectBinaryFile?.(paper);
    if(!data||data.path!==paper)throw stale();
    hash=await digest(pdfBytes(data.base64));
    if(region.theory.area&&region.theory.area.digest!==hash)throw stale();
  }else{
    const data=await api.readProjectFile(paper);
    if(data.path!==paper)throw stale();
    hash=await digest(bytes(data.content));
  }
  const rows=exactTerms((await read(paper))??[],region,q.text);
  const version=await digest(bytes(JSON.stringify([root,q.id,q.regionId,q.text,saved.hash,hash,rows])));
  if((await api.getOpenProject())?.root!==root)throw stale();
  return {location:root,label:region.label+" · "+paper,rows,version,dictionary:true};
}
